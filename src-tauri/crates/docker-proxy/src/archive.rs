//! An image archive on its way to the engine. `rebuild` writes an uncompressed
//! tar from the entries read here, and `inspect` takes the image names from
//! that same tar, which is what the engine receives. Both reject ambiguous
//! paths, extended headers, links and legacy unnamed formats.
use crate::{Error, Result, deny, images::Tag, server::unique_json};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub type Targets = BTreeMap<Tag, Named>;
/// What an archive says of an image it names.
#[derive(Debug, Default, Eq, PartialEq)]
pub struct Named {
    /// The IDs the engine can give it.
    pub ids: BTreeSet<String>,
    /// The IDs whose content is all in the archive, by what the graph store
    /// takes for the content.
    pub layered: BTreeSet<String>,
    /// The same by what the containerd store takes for it.
    pub trees: BTreeMap<String, Tree>,
}
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Tree {
    /// The digests of all its parts in the archive, its own included.
    pub held: BTreeSet<String>,
    /// The manifests it names that the archive leaves out, as `docker save` does
    /// with the platforms that were never pulled.
    pub missing: BTreeSet<String>,
}

const BAD: Error = Error::Denied("invalid image archive");
pub const METADATA_KEY: &str = "the image archive's metadata has a key that is not plain ASCII";
pub const FOLDER_SIZE: &str = "the image archive has a folder with a size";
pub const MAX_METADATA: usize = 1024 * 1024;
pub const MANIFEST: &str = "manifest.json";
pub const INDEX: &str = "index.json";
const MAX_NAMES: usize = 32;
/// How much JSON one archive can have read to prove its images whole. The rest
/// is loaded all the same, without the proof.
const MAX_PROOF: usize = 16 * 1024 * 1024;
const MANIFEST_TYPES: [&str; 2] = ["application/vnd.oci.image.manifest.v1+json", "application/vnd.docker.distribution.manifest.v2+json"];
const INDEX_TYPES: [&str; 2] = ["application/vnd.oci.image.index.v1+json", "application/vnd.docker.distribution.manifest.list.v2+json"];
/// The configs and layers of images, build attestations and signatures. The
/// proof goes by the type a descriptor gives, as the containerd store does.
const PART_TYPES: [&str; 13] = [
    "application/vnd.oci.image.config.v1+json",
    "application/vnd.docker.container.image.v1+json",
    "application/vnd.oci.empty.v1+json",
    "application/vnd.oci.image.layer.v1.tar",
    "application/vnd.oci.image.layer.v1.tar+gzip",
    "application/vnd.oci.image.layer.v1.tar+zstd",
    "application/vnd.docker.image.rootfs.diff.tar",
    "application/vnd.docker.image.rootfs.diff.tar.gzip",
    "application/vnd.docker.image.rootfs.diff.tar.zstd",
    "application/vnd.in-toto+json",
    "application/vnd.dev.cosign.simplesigning.v1+json",
    "application/vnd.dev.cosign.artifact.sig.v1+json",
    "application/vnd.dev.sigstore.bundle.v0.3+json",
];
/// The annotations by which an entry says what image it is of.
const SUBJECTS: [&str; 2] = ["io.containerd.manifest.subject", "vnd.docker.reference.digest"];

/// The value at `key`, from an object whose keys are ASCII and spell it one
/// way only. Every key the engine knows here is ASCII.
fn member<'a>(object: &'a Value, key: &str) -> Result<&'a Value> {
    let map = object.as_object().ok_or(BAD)?;
    if map.keys().any(|k| !k.is_ascii()) {
        return deny(METADATA_KEY);
    }
    if map.keys().any(|k| k != key && k.eq_ignore_ascii_case(key)) {
        return Err(BAD);
    }
    Ok(&object[key])
}
/// The one name the engine gives an image of the index: the first of these
/// that is not empty. `null` is an empty name to it, and any other type is
/// refused.
fn index_name(annotations: &Value) -> Result<Option<&Value>> {
    let map = annotations.as_object().ok_or(BAD)?;
    let mut name = None;
    for key in ["io.containerd.image.name", "org.opencontainers.image.ref.name"] {
        match map.get(key) {
            None | Some(Value::Null) => {}
            Some(Value::String(s)) if s.is_empty() => {}
            Some(value @ Value::String(_)) => name = name.or(Some(value)),
            Some(_) => return Err(BAD),
        }
    }
    Ok(name)
}

fn list(value: &Value) -> Result<&[Value]> {
    if value.is_null() { Ok(&[]) } else { value.as_array().map(Vec::as_slice).ok_or(BAD) }
}
fn media_type(descriptor: &Value) -> Result<&str> {
    member(descriptor, "mediaType")?.as_str().ok_or(BAD)
}
fn digest_of(descriptor: &Value) -> Result<String> {
    Ok(member(descriptor, "digest")?.as_str().ok_or(BAD)?.to_owned())
}
fn blob_path(digest: &str) -> String {
    format!("blobs/{}", digest.replacen(':', "/", 1))
}

/// The files of an archive, to tell whether it brings an image whole. A part
/// counts by the digest of its bytes, never by its name.
struct Contents<'a> {
    files: BTreeMap<String, &'a [u8]>,
    /// The digests of the files looked at. No file is hashed twice.
    digests: BTreeMap<String, String>,
    left: usize,
    /// By digest, the entries that say they are of it.
    subjects: BTreeMap<String, Vec<String>>,
}
impl<'a> Contents<'a> {
    fn digest(&mut self, path: &str) -> Option<&str> {
        let body = self.files.get(path)?;
        Some(self.digests.entry(path.to_owned()).or_insert_with(|| format!("sha256:{:x}", Sha256::digest(body))))
    }
    fn blob(&mut self, descriptor: &Value) -> Result<&'a [u8]> {
        let digest = member(descriptor, "digest")?.as_str().ok_or(BAD)?;
        let path = blob_path(digest);
        if self.digest(&path) != Some(digest) {
            return Err(BAD);
        }
        Ok(self.files[&path])
    }
    fn json(&mut self, data: &[u8]) -> Result<Value> {
        self.left = self.left.checked_sub(data.len()).ok_or(BAD)?;
        unique_json(data)
    }
    /// The ID of a `manifest.json` row whose layer files are the very ones its
    /// config lists. The graph store takes a layer it has by that list alone.
    fn layered(&mut self, row: &Value) -> Result<String> {
        let path = member(row, "Config")?.as_str().ok_or(BAD)?;
        let id = self.digest(path).ok_or(BAD)?.to_owned();
        let config = self.json(self.files[path])?;
        let expected = list(member(member(&config, "rootfs")?, "diff_ids")?)?;
        let layers = list(member(row, "Layers")?)?;
        if expected.len() != layers.len() {
            return Err(BAD);
        }
        for (layer, expected) in layers.iter().zip(expected) {
            if self.digest(layer.as_str().ok_or(BAD)?) != Some(expected.as_str().ok_or(BAD)?) {
                return Err(BAD);
            }
        }
        Ok(id)
    }
    /// The document of a manifest or an index. Its own type, where it gives one,
    /// is the descriptor's: the engine goes by either.
    fn document(&mut self, descriptor: &Value) -> Result<Value> {
        let data = self.blob(descriptor)?;
        let document = self.json(data)?;
        let own = member(&document, "mediaType")?;
        if own.is_null() || own.as_str() == Some(media_type(descriptor)?) { Ok(document) } else { Err(BAD) }
    }
    /// An image manifest with its config and layers.
    fn manifest(&mut self, descriptor: &Value, tree: &mut Tree) -> Result<()> {
        let manifest = self.document(descriptor)?;
        // A file that is a manifest and an index at once is whole as neither.
        if !member(&manifest, "manifests")?.is_null() {
            return Err(BAD);
        }
        let layers = list(member(&manifest, "layers")?)?;
        for part in std::iter::once(member(&manifest, "config")?).chain(layers) {
            if !PART_TYPES.contains(&media_type(part)?) {
                return Err(BAD);
            }
            self.blob(part)?;
            tree.held.insert(digest_of(part)?);
        }
        tree.held.insert(digest_of(descriptor)?);
        Ok(())
    }
    /// The image of an `index.json` entry, one manifest or an index of them, by
    /// the walk of the containerd store.
    fn tree(&mut self, descriptor: &Value) -> Result<Tree> {
        let mut tree = Tree::default();
        self.subject(descriptor)?;
        if MANIFEST_TYPES.contains(&media_type(descriptor)?) {
            self.manifest(descriptor, &mut tree)?;
            return Ok(tree);
        }
        if !INDEX_TYPES.contains(&media_type(descriptor)?) {
            return Err(BAD);
        }
        let top = self.document(descriptor)?;
        if !member(&top, "config")?.is_null() || !member(&top, "layers")?.is_null() {
            return Err(BAD);
        }
        for child in list(member(&top, "manifests")?)? {
            if !MANIFEST_TYPES.contains(&media_type(child)?) {
                return Err(BAD);
            }
            self.subject(child)?;
            let id = digest_of(child)?;
            if self.files.contains_key(&blob_path(&id)) {
                self.manifest(child, &mut tree)?;
            } else {
                tree.missing.insert(id);
            }
        }
        if tree.held.is_empty() {
            return Err(BAD);
        }
        tree.held.insert(digest_of(descriptor)?);
        Ok(tree)
    }
    fn subject(&mut self, descriptor: &Value) -> Result<()> {
        let annotations = member(descriptor, "annotations")?;
        for key in SUBJECTS {
            if let Some(subject) = annotations[key].as_str() {
                self.subjects.entry(subject.to_owned()).or_default().push(digest_of(descriptor)?);
            }
        }
        Ok(())
    }
}

/// What the containerd store takes for each image `index.json` names, by that
/// store's own walk through every entry. All of them are proven, or none is.
fn trees(index: &Value, contents: &mut Contents) -> Result<BTreeMap<String, Tree>> {
    let mut trees = BTreeMap::new();
    let mut nameless = BTreeSet::new();
    for entry in list(member(index, "manifests")?)? {
        let annotations = member(entry, "annotations")?;
        let named = !annotations.is_null() && index_name(annotations)?.is_some();
        let tree = contents.tree(entry)?;
        if named {
            trees.insert(digest_of(entry)?, tree);
            if trees.len() > MAX_NAMES {
                return Err(BAD);
            }
        } else if tree.missing.is_empty() {
            nameless.extend(tree.held);
        } else {
            return Err(BAD);
        }
    }
    let mut whole = nameless.clone();
    whole.extend(trees.values().flat_map(|tree| tree.held.iter().cloned()));
    for tree in trees.values_mut() {
        tree.held.extend(nameless.iter().cloned());
        // Images of one archive can share a manifest. What is of it counts for
        // each of them, and is missing only if the archive does not hold it.
        let mut seen = tree.held.iter().collect::<BTreeSet<_>>();
        let mut next = seen.iter().copied().collect::<Vec<_>>();
        let mut missing = Vec::new();
        while let Some(digest) = next.pop() {
            for of in contents.subjects.get(digest).into_iter().flatten() {
                if seen.insert(of) {
                    next.push(of);
                    missing.extend((!whole.contains(of)).then_some(of));
                }
            }
        }
        tree.missing.extend(missing.into_iter().cloned());
    }
    Ok(trees)
}

fn names(data: &[u8], index: bool, contents: &mut Contents, tags: &mut Targets) -> Result<()> {
    let v: Value = unique_json(data)?;
    let entries = if index { member(&v, "manifests")? } else { &v };
    let trees = if index { trees(&v, contents).unwrap_or_default() } else { BTreeMap::new() };
    let mut add = |value: &Value, source: &Value, whole: &dyn Fn(&mut Named)| -> Result<()> {
        let named = tags.entry(Tag::parse(value.as_str().ok_or(BAD)?)?).or_default();
        if let Some(raw) = source.as_str() {
            let hex = raw.trim_start_matches("blobs/sha256/").trim_start_matches("sha256:").trim_end_matches(".json");
            if hex.len() == 64 && hex.bytes().all(|c| c.is_ascii_hexdigit()) {
                named.ids.insert(format!("sha256:{hex}"));
            }
        }
        whole(named);
        if tags.len() > MAX_NAMES {
            return deny("too many image names");
        }
        Ok(())
    };
    for entry in entries.as_array().ok_or(BAD)? {
        if index {
            let annotations = member(entry, "annotations")?;
            if !annotations.is_null()
                && let Some(name) = index_name(annotations)?
            {
                let digest = member(entry, "digest")?;
                let tree = digest.as_str().and_then(|id| trees.get_key_value(id));
                add(name, digest, &|named| named.trees.extend(tree.map(|(id, tree)| (id.clone(), tree.clone()))))?
            }
        } else {
            let names = member(entry, "RepoTags")?;
            if !names.is_null() {
                let names = names.as_array().ok_or(BAD)?;
                let id = if names.is_empty() { None } else { contents.layered(entry).ok() };
                for name in names {
                    add(name, member(entry, "Config")?, &|named| named.layered.extend(id.clone()))?
                }
            }
        }
    }
    Ok(())
}

/// Calls `each` with the path of every entry and its bytes, `None` for a
/// folder.
fn entries<'a>(data: &'a [u8], mut each: impl FnMut(&str, Option<&'a [u8]>) -> Result<()>) -> Result<()> {
    let mut archive = tar::Archive::new(data);
    let mut seen = BTreeSet::new();
    for entry in archive.entries().map_err(|_| BAD)?.raw(true) {
        let entry = entry.map_err(|_| BAD)?;
        let ty = entry.header().entry_type();
        let path = entry.path_bytes();
        let path = std::str::from_utf8(&path).map_err(|_| BAD)?;
        let path = if ty.is_dir() { path.trim_end_matches('/') } else { path };
        if ty.is_dir() && entry.size() != 0 {
            return deny(FOLDER_SIZE);
        }
        if seen.len() >= 8192
            || (!ty.is_file() && !ty.is_dir())
            || path == "repositories"
            || path.contains('\\')
            || path.split('/').any(|p| matches!(p, "" | "." | ".."))
            || !seen.insert(path.to_owned())
        {
            return Err(BAD);
        }
        let start = usize::try_from(entry.raw_file_position()).map_err(|_| BAD)?;
        let size = usize::try_from(entry.size()).map_err(|_| BAD)?;
        let body = start.checked_add(size).and_then(|end| data.get(start..end)).ok_or(BAD)?;
        each(path, ty.is_file().then_some(body))?;
    }
    if !seen.contains(MANIFEST) || archive.into_inner().iter().any(|b| *b != 0) {
        return Err(BAD);
    }
    Ok(())
}

pub fn inspect(data: &[u8]) -> Result<Targets> {
    let mut metadata = Vec::new();
    let mut contents = Contents { files: BTreeMap::new(), digests: BTreeMap::new(), left: MAX_PROOF, subjects: BTreeMap::new() };
    entries(data, |path, body| {
        if matches!(path, MANIFEST | INDEX) {
            metadata.push((body.filter(|json| json.len() <= MAX_METADATA).ok_or(BAD)?, path == INDEX));
        }
        contents.files.extend(body.map(|body| (path.to_owned(), body)));
        Ok(())
    })?;
    let mut tags = Targets::new();
    for (json, index) in metadata {
        names(json, index, &mut contents, &mut tags)?;
    }
    Ok(tags)
}

/// A header with only the name and the size, `None` for a folder.
pub fn header(path: &str, size: Option<u64>) -> Result<tar::Header> {
    let mut header = tar::Header::new_ustar();
    header.set_path(path).map_err(|_| BAD)?;
    let (kind, mode) = if size.is_some() { (tar::EntryType::Regular, 0o644) } else { (tar::EntryType::Directory, 0o755) };
    header.set_entry_type(kind);
    header.set_mode(mode);
    header.set_uid(0);
    header.set_gid(0);
    header.set_mtime(0);
    header.set_size(size.unwrap_or_default());
    header.set_cksum();
    Ok(header)
}

/// The same entries under headers made here: name, size and type as read, all
/// else fixed. `manifest.json` goes first, so every upload starts with the same
/// bytes.
pub fn rebuild(data: &[u8]) -> Result<Vec<u8>> {
    let mut files = Vec::new();
    entries(data, |path, body| {
        files.push((path.to_owned(), body));
        Ok(())
    })?;
    files.sort_by_key(|(path, _)| path != MANIFEST);
    let mut tar = tar::Builder::new(Vec::with_capacity(data.len() + 1024));
    for (path, body) in files {
        let header = header(&path, body.map(|body| body.len() as u64))?;
        tar.append(&header, body.unwrap_or_default()).map_err(|_| BAD)?;
    }
    tar.into_inner().map_err(|_| BAD)
}
#[cfg(test)]
pub fn fixture(files: &[(&str, &str)]) -> Vec<u8> {
    let mut tar = tar::Builder::new(Vec::new());
    for (name, data) in files {
        let mut header = tar::Header::new_ustar();
        header.set_size(data.len() as u64);
        header.set_cksum();
        tar.append_data(&mut header, name, data.as_bytes()).unwrap();
    }
    tar.into_inner().unwrap()
}
#[test]
fn metadata_names_are_combined_and_unambiguous() {
    let docker = ("manifest.json", r#"[{"RepoTags":["one","two:tag"]}]"#);
    let oci = (
        "index.json",
        r#"{"manifests":[
            {"annotations":{"org.opencontainers.image.ref.name":"latest","io.containerd.image.name":"other/four"}},
            {"annotations":{"org.opencontainers.image.ref.name":"three"}}]}"#,
    );
    let tags = inspect(&fixture(&[docker, oci])).unwrap();
    assert_eq!(tags.len(), 4);
    for name in ["one", "two:tag", "three", "other/four"] {
        assert!(tags.contains_key(&Tag::parse(name).unwrap()))
    }
    for data in [
        fixture(&[docker, docker]),
        fixture(&[oci]),
        fixture(&[oci, ("repositories", "{}")]),
        fixture(&[docker, ("repositories", "{}")]),
        fixture(&[("manifest.json", r#"[{"repotags":[]}]"#)]),
        fixture(&[("manifest.json", r#"[{"RepoTags":[],"RepoTags":["foreign"]}]"#)]),
        [fixture(&[docker]), fixture(&[oci])].concat(),
        vec![0; 1024],
    ] {
        assert!(inspect(&data).is_err())
    }
}

#[test]
fn an_index_entry_has_the_one_name_the_engine_gives_it() {
    let found = |annotations: &str| {
        let index = format!(r#"{{"manifests":[{{"annotations":{{{annotations}}}}}]}}"#);
        inspect(&fixture(&[("manifest.json", "[]"), ("index.json", &index)])).map(|tags| tags.into_keys().collect::<Vec<_>>())
    };
    let is = |name: &str| vec![Tag::parse(name).unwrap()];
    let (first, second) = (r#""io.containerd.image.name":"#, r#""org.opencontainers.image.ref.name":"#);
    assert_eq!(found(&format!(r#"{first}"app:one",{second}"one""#)).unwrap(), is("app:one"));
    // The second is no name of the image then, so it need not be a valid one.
    assert_eq!(found(&format!(r#"{first}"app:one",{second}"Not A Name""#)).unwrap(), is("app:one"));
    for none in ["", r#""io.containerd.image.name":null,"#, r#""io.containerd.image.name":"","#] {
        assert_eq!(found(&format!(r#"{none}{second}"app:two""#)).unwrap(), is("app:two"));
        assert!(found(&format!(r#"{none}{second}null"#)).unwrap().is_empty());
        assert!(found(&format!(r#"{none}{second}"Not A Name""#)).is_err());
    }
    for bad in [r#""Not A Name""#, "1", "[]", "{}", "false"] {
        assert!(found(&format!(r#"{first}{bad},{second}"app:two""#)).is_err(), "{bad}");
    }
    assert!(found(&format!(r#"{first}"app:one",{second}1"#)).is_err());
}

#[test]
fn metadata_keys_are_ascii() {
    for (manifest, index) in [
        ("[{\"caf\u{e9}\":1}]", "{\"manifests\":[]}"),
        (r#"[{"caf\u00e9":1}]"#, "{\"manifests\":[]}"),
        ("[]", "{\"manifests\":[],\"caf\u{e9}\":1}"),
        ("[]", "{\"manifests\":[{\"caf\u{e9}\":1}]}"),
    ] {
        let refused = inspect(&fixture(&[("manifest.json", manifest), ("index.json", index)]));
        assert!(matches!(refused, Err(Error::Denied(METADATA_KEY))), "{manifest} {index}");
    }
    // An annotation is named freely.
    let index = "{\"manifests\":[{\"annotations\":{\"org.example.caf\u{e9}\":\"x\"}}]}";
    assert!(inspect(&fixture(&[("manifest.json", "[]"), ("index.json", index)])).unwrap().is_empty());
}

#[test]
fn a_rebuilt_archive_keeps_entries_and_nothing_of_their_headers() {
    let long = format!("blobs/{}/{}", "d".repeat(90), "f".repeat(90));
    let manifest = r#"[{"RepoTags":["one"]}]"#;
    let mut source = tar::Builder::new(Vec::new());
    let mut add = |path: &str, ty: tar::EntryType, body: &str| {
        let mut header = tar::Header::new_ustar();
        header.set_path(path).unwrap();
        header.set_entry_type(ty);
        header.set_mode(0o4777);
        header.set_uid(1000);
        header.set_mtime(1_700_000_000);
        header.set_username("someone").unwrap();
        header.set_size(body.len() as u64);
        header.set_cksum();
        source.append(&header, body.as_bytes()).unwrap();
    };
    add("a-blob", tar::EntryType::Regular, "first");
    add("blobs/", tar::EntryType::Directory, "");
    add(&long, tar::EntryType::Regular, &"x".repeat(1500));
    add("manifest.json", tar::EntryType::Regular, manifest);
    let source = source.into_inner().unwrap();
    let rebuilt = rebuild(&source).unwrap();
    assert!(rebuilt.starts_with(b"manifest.json\0"));
    let mut found = Vec::new();
    entries(&rebuilt, |path, body| {
        found.push((path.to_owned(), body.map(<[u8]>::to_vec)));
        Ok(())
    })
    .unwrap();
    assert_eq!(
        found,
        [
            ("manifest.json".to_owned(), Some(manifest.into())),
            ("a-blob".to_owned(), Some(b"first".to_vec())),
            ("blobs".to_owned(), None),
            (long, Some(vec![b'x'; 1500])),
        ]
    );
    assert_eq!(inspect(&rebuilt).unwrap(), inspect(&source).unwrap());
    for entry in tar::Archive::new(&rebuilt[..]).entries().unwrap() {
        let entry = entry.unwrap();
        let header = entry.header();
        assert_eq!((header.uid().unwrap(), header.mtime().unwrap(), header.username_bytes()), (0, 0, Some(&b""[..])));
        assert_eq!(header.mode().unwrap() & 0o7022, 0);
    }
    assert_eq!(rebuild(&rebuilt).unwrap(), rebuilt);
}

#[test]
fn a_folder_with_a_size_is_refused() {
    let mut header = tar::Header::new_ustar();
    header.set_path("folder/").unwrap();
    header.set_entry_type(tar::EntryType::Directory);
    header.set_size(512);
    header.set_cksum();
    let mut tar = tar::Builder::new(fixture(&[("manifest.json", "[]")])[..1024].to_vec());
    tar.append(&header, &[0; 512][..]).unwrap();
    let data = tar.into_inner().unwrap();
    assert!(matches!(inspect(&data), Err(Error::Denied(FOLDER_SIZE))));
    assert!(matches!(rebuild(&data), Err(Error::Denied(FOLDER_SIZE))));
}
