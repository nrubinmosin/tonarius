//! The archive of a `docker save`. The engine is asked for each image alone and
//! by ID, so a tag that moves after the check brings no other image in. By ID the
//! engine writes no names: the ones the images were asked by are put in here, and
//! nothing else of the engine's own naming goes out.
use crate::{
    Error, Result,
    archive::{INDEX, MANIFEST, MAX_METADATA, header},
    images::{Export, Tag},
    wire::{Chunks, Response},
};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;

const NAME: &str = "io.containerd.image.name";
const TAG: &str = "org.opencontainers.image.ref.name";
/// Set on a signature or attestation that is not in the image's own tree.
const SUBJECT: &str = "io.containerd.manifest.subject";
/// Longer than any text the engine ends a failed archive with.
const HELD: usize = 1024 * 1024;

/// The engine can take minutes to answer, and stops when the client leaves.
pub fn open(engine: &Path, id: &str, client: &UnixStream) -> Result<Response> {
    let response = Response::open_for(client, engine, "GET", &format!("/images/get?names={id}"))?;
    match response.status {
        200 => Ok(response),
        404 => Err(Error::Missing),
        _ => Err(Error::Engine),
    }
}

/// Sends the images as one archive. On a failure the body stays unfinished.
pub fn stream(engine: &Path, first: Response, images: &[Export], mut client: &UnixStream) -> Result<()> {
    client.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/x-tar\r\nTransfer-Encoding: chunked\r\n\r\n")?;
    let mut out = Archive::new(Held { out: Chunks(client), kept: Vec::new() });
    let mut first = Some(first);
    for image in images {
        let response = first.take().map_or_else(|| open(engine, &image.id, client), Ok)?;
        response.download(client, |body| out.add(body, image))??;
    }
    out.finish()?.release()?.finish()?;
    Ok(())
}

/// Holds the last bytes back until as many more have come. An engine that fails
/// at a file it has begun puts the text of the error where the file goes on, and
/// the text can even fill it up. The text is the last thing it sends, so it is
/// still in here when the archive turns out to be broken, and is dropped with it.
struct Held<W> {
    out: W,
    kept: Vec<u8>,
}
impl<W: Write> Write for Held<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.kept.extend_from_slice(data);
        if self.kept.len() >= 2 * HELD {
            let old = self.kept.len() - HELD;
            self.out.write_all(&self.kept[..old])?;
            self.kept.drain(..old);
        }
        Ok(data.len())
    }
    /// Only `release` lets the rest go.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
impl<W: Write> Held<W> {
    fn release(mut self) -> io::Result<W> {
        self.out.write_all(&self.kept)?;
        Ok(self.out)
    }
}

/// Counts the zeros at the end of what was read.
struct Zeros<R> {
    input: R,
    run: usize,
}
impl<R: Read> Read for Zeros<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.input.read(buf)?;
        let zeros = buf[..n].iter().rev().take_while(|b| **b == 0).count();
        self.run = if zeros == n { self.run.saturating_add(n) } else { zeros };
        Ok(n)
    }
}

struct Archive<W: Write> {
    tar: W,
    /// The entries written. A blob's path is its digest, so images share one.
    seen: BTreeSet<String>,
    index: Vec<Value>,
    manifest: Vec<Value>,
}

fn blob(path: &str) -> bool {
    path.strip_prefix("blobs/").and_then(|rest| rest.split_once('/')).is_some_and(|(kind, hash)| {
        !kind.is_empty()
            && kind.bytes().all(|b| b.is_ascii_alphanumeric())
            && hash.len() >= 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
    })
}
/// Whether this blob or manifest may go out with the image.
fn passes(image: &Export, digest: &str) -> bool {
    image.held.as_ref().is_none_or(|held| held.contains(digest))
}
/// The same for the path of a blob.
fn blob_passes(image: &Export, path: &str) -> bool {
    passes(image, &path.trim_start_matches("blobs/").replacen('/', ":", 1))
}
fn metadata(entry: &mut impl Read) -> Result<Value> {
    serde_json::from_reader(entry).map_err(|_| Error::Engine)
}

impl<W: Write> Archive<W> {
    fn new(tar: W) -> Self {
        Self { tar, seen: BTreeSet::new(), index: Vec::new(), manifest: Vec::new() }
    }

    fn entry(&mut self, path: &str, size: Option<u64>, body: &mut impl Read) -> Result<()> {
        self.tar.write_all(header(path, size)?.as_bytes())?;
        let size = size.unwrap_or_default();
        if io::copy(body, &mut self.tar)? != size {
            return Err(Error::Engine);
        }
        self.tar.write_all(&[0; 512][..(size.next_multiple_of(512) - size) as usize])?;
        Ok(())
    }

    fn add(&mut self, body: impl Read, image: &Export) -> Result<()> {
        let mut source = tar::Archive::new(Zeros { input: body, run: 0 });
        let (mut index, mut manifest) = (Value::Null, Value::Null);
        for entry in source.entries()? {
            let mut entry = entry?;
            let kind = entry.header().entry_type();
            let path = String::from_utf8(entry.path_bytes().into_owned()).map_err(|_| Error::Engine)?;
            let size = entry.size();
            if kind.is_dir() && matches!(path.trim_end_matches('/').split('/').collect::<Vec<_>>()[..], ["blobs"] | ["blobs", _]) {
                if self.seen.insert(path.clone()) {
                    self.entry(&path, None, &mut io::empty())?;
                }
                continue;
            }
            match path.as_str() {
                _ if !kind.is_file() => return Err(Error::Engine),
                INDEX if size <= MAX_METADATA as u64 => index = metadata(&mut entry)?,
                MANIFEST if size <= MAX_METADATA as u64 => manifest = metadata(&mut entry)?,
                // The tags once more, in a form no load here takes.
                "repositories" => (),
                path if blob(path) && !blob_passes(image, path) => (),
                path if path == "oci-layout" || blob(path) => {
                    if self.seen.insert(path.to_owned()) {
                        self.entry(path, Some(size), &mut entry)?;
                    }
                }
                _ => return Err(Error::Engine),
            }
        }
        // The engine adds the text of a late error behind the archive. An archive
        // without its two empty blocks at the end broke off, even where that is
        // between two files.
        let mut rest = source.into_inner();
        let mut block = [0; 4096];
        loop {
            match rest.read(&mut block)? {
                0 => break,
                n if block[..n].iter().any(|b| *b != 0) => return Err(Error::Engine),
                _ => (),
            }
        }
        if rest.run < 1024 {
            return Err(Error::Engine);
        }
        self.name(index, manifest, image)
    }

    /// Takes over what the engine wrote about one image, under our names.
    fn name(&mut self, mut index: Value, mut manifest: Value, image: &Export) -> Result<()> {
        let mut own = Vec::new();
        for mut entry in index.get_mut("manifests").and_then(Value::as_array_mut).ok_or(Error::Engine)?.drain(..) {
            let annotations = entry.as_object_mut().ok_or(Error::Engine)?.remove("annotations").unwrap_or_default();
            if annotations[SUBJECT].is_null() {
                own.push(entry);
                continue;
            }
            if !passes(image, entry["digest"].as_str().ok_or(Error::Engine)?) {
                continue;
            }
            entry["annotations"] = json!({SUBJECT: annotations[SUBJECT]});
            if !self.index.contains(&entry) {
                self.index.push(entry);
            }
        }
        let mut none = Vec::new();
        let rows = if manifest.is_null() { &mut none } else { manifest.as_array_mut().ok_or(Error::Engine)? };
        let [own] = own.as_slice() else { return Err(Error::Engine) };
        // The containerd store's ID is the descriptor's digest, the graph
        // store's that of the config.
        let config = format!("blobs/{}", image.id.replace(':', "/"));
        if rows.len() > 1 || (own["digest"] != image.id && rows.first().is_none_or(|row| row["Config"] != config)) {
            return Err(Error::Engine);
        }
        if image.names.is_empty() {
            self.index.push(own.clone());
        }
        for name in &image.names {
            let mut entry = own.clone();
            entry["annotations"] = json!({NAME: name.0, TAG: name.split().1});
            self.index.push(entry);
        }
        for mut row in rows.drain(..) {
            // The row is of the variant for this PC, which has to be one of them.
            let mut files = std::iter::once(&row["Config"]).chain(row["Layers"].as_array().into_iter().flatten());
            if !files.all(|path| path.as_str().is_some_and(|path| blob_passes(image, path))) {
                continue;
            }
            let names = image.names.iter().map(Tag::familiar).collect::<Vec<_>>();
            let tags = if names.is_empty() { Value::Null } else { json!(names) };
            row.as_object_mut().ok_or(Error::Engine)?.insert("RepoTags".into(), tags);
            self.manifest.push(row);
        }
        Ok(())
    }

    fn finish(mut self) -> Result<W> {
        let index = json!({"schemaVersion":2, "mediaType":"application/vnd.oci.image.index.v1+json", "manifests":self.index}).to_string();
        let manifest = Value::from(std::mem::take(&mut self.manifest)).to_string();
        for (path, data) in [(INDEX, index), (MANIFEST, manifest)] {
            self.entry(path, Some(data.len() as u64), &mut data.as_bytes())?;
        }
        self.tar.write_all(&[0; 1024])?;
        Ok(self.tar)
    }
}
