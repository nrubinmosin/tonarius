//! Which images a load makes the environment's own, on an engine that keeps
//! tags the way each image store does.
use super::*;
use crate::archive::{fixture, inspect};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const MANIFEST: &str = "application/vnd.oci.image.manifest.v1+json";
const INDEX: &str = "application/vnd.oci.image.index.v1+json";
const CONFIG: &str = "application/vnd.oci.image.config.v1+json";
const LAYER: &str = "application/vnd.oci.image.layer.v1.tar";

fn hash(data: &str) -> String {
    format!("sha256:{:x}", Sha256::digest(data))
}
fn blob(data: &str) -> (String, String) {
    (format!("blobs/{}", hash(data).replace(':', "/")), data.to_owned())
}
fn part(kind: &str, data: &str) -> Value {
    json!({"mediaType":kind,"digest":hash(data)})
}
/// An image of one layer, with the files that make it whole.
struct Image {
    layer: String,
    config: String,
    manifest: String,
}
fn image(seed: &str) -> Image {
    let layer = format!("layer {seed}");
    let config = json!({"os":"linux","rootfs":{"type":"layers","diff_ids":[hash(&layer)]}}).to_string();
    let manifest = json!({"mediaType":MANIFEST,"config":part(CONFIG, &config),"layers":[part(LAYER, &layer)]}).to_string();
    Image { layer, config, manifest }
}
impl Image {
    /// The ID the store gives it.
    fn id(&self, containerd: bool) -> String {
        hash(if containerd { &self.manifest } else { &self.config })
    }
    fn files(&self) -> Vec<(String, String)> {
        vec![blob(&self.layer), blob(&self.config), blob(&self.manifest)]
    }
    fn named<'a>(&'a self, name: &'a str) -> (&'a str, &'a Image, &'a str) {
        (name, self, &self.manifest)
    }
}
/// An archive as `docker save` writes it: each name with its image and the text
/// of what `index.json` points at.
fn archive(images: &[(&str, &Image, &str)], files: Vec<(String, String)>) -> Vec<u8> {
    let index = images.iter().map(|(name, _, top)| {
        let kind = if top.contains("manifests") { INDEX } else { MANIFEST };
        json!({"mediaType":kind,"digest":hash(top),"annotations":{"io.containerd.image.name":format!("docker.io/library/{name}")}})
    });
    let index = json!({"manifests":index.collect::<Vec<_>>()}).to_string();
    let rows =
        images.iter().map(|(name, image, _)| json!({"Config":blob(&image.config).0,"RepoTags":[name],"Layers":[blob(&image.layer).0]}));
    let rows = Value::from(rows.collect::<Vec<_>>()).to_string();
    let mut all = BTreeMap::from([("index.json".to_owned(), index), ("manifest.json".to_owned(), rows)]);
    all.extend(files);
    fixture(&all.iter().map(|(path, data)| (path.as_str(), data.as_str())).collect::<Vec<_>>())
}

#[derive(Default)]
struct Store {
    containerd: bool,
    /// Image IDs by tag, the tag as the engine prints it.
    tags: BTreeMap<String, String>,
    untagged: Vec<String>,
    /// What the next load leaves behind, and what it says.
    loads: Vec<(String, String)>,
    says: Value,
    /// Names with a digest that pin an image, as the graph store lists them.
    pins: Vec<String>,
    /// What the engine writes for a save.
    saves: Vec<u8>,
    /// The answer to a question about an index's variants.
    variants: Value,
    /// Requests that begin like this fail.
    broken: Option<&'static str>,
    log: Vec<String>,
}
impl Store {
    fn answer(&mut self, request: &str) -> (u16, Value) {
        self.log.push(request.to_owned());
        if self.broken.is_some_and(|start| request.starts_with(start)) {
            return (500, json!({}));
        }
        let short = |name: &str| name.replace("docker.io/library/", "");
        let (method, target) = request.split_once(' ').unwrap();
        if target.starts_with("/v1.48/") {
            return (200, json!({"Manifests":self.variants}));
        }
        let target = target.strip_prefix("/v1.45").unwrap();
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        if path == "/info" {
            let kind = if self.containerd { json!([["driver-type", "io.containerd.snapshotter.v1"]]) } else { json!([["Backing", "x"]]) };
            return (200, json!({"Driver":"overlay","DriverStatus":kind}));
        }
        if path == "/images/load" {
            self.tags.extend(std::mem::take(&mut self.loads));
            return (200, self.says.clone());
        }
        let name = short(path.strip_prefix("/images/").unwrap());
        if method == "DELETE" {
            return self.tags.remove(&name).map_or((404, json!({})), |_| (200, json!([])));
        }
        if let Some(id) = name.strip_suffix("/tag") {
            let to = query.replace("%2F", "/").replace("&tag=", ":").replace("repo=", "");
            self.tags.insert(short(&to), id.to_owned());
            return (201, json!({}));
        }
        let name = name.strip_suffix("/json").unwrap();
        let id = self.tags.get(name).cloned().unwrap_or_else(|| name.to_owned());
        let names = self.tags.iter().filter(|(_, other)| **other == id).map(|(name, _)| name).collect::<Vec<_>>();
        if names.is_empty() && !self.untagged.contains(&id) {
            return (404, json!({}));
        }
        (200, json!({"Id":id,"RepoTags":names,"RepoDigests":self.pins}))
    }
}
struct Bench {
    root: tempfile::TempDir,
    proxy: Proxy,
    store: Arc<Mutex<Store>>,
}
fn bench(containerd: bool) -> Bench {
    let root = tempfile::tempdir().unwrap();
    let store = Arc::new(Mutex::new(Store { containerd, says: json!({"stream":"Loaded"}), ..Default::default() }));
    let listener = UnixListener::bind(root.path().join("engine")).unwrap();
    let served = store.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut reader = BufReader::new(stream.unwrap());
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") {
                if reader.read_line(&mut head).unwrap() == 0 {
                    return;
                }
            }
            let size = head.lines().find_map(|s| s.strip_prefix("Content-Length: ")).unwrap().parse().unwrap();
            reader.read_exact(&mut vec![0; size]).unwrap();
            let request = head.lines().next().unwrap().trim_end_matches(" HTTP/1.1");
            if request.starts_with("GET /v1.45/images/get?") {
                let _ = super::super::wire::reply(reader.get_mut(), 200, &served.lock().unwrap().saves);
                continue;
            }
            let (code, reply) = served.lock().unwrap().answer(request);
            let _ = super::super::wire::reply(reader.get_mut(), code, format!("{reply}\n").as_bytes());
        }
    });
    Bench { proxy: proxy(root.path()), root, store }
}
impl Bench {
    /// Loads `data`, which leaves these tags on the engine.
    fn load(&self, data: &[u8], leaves: &[(&str, String)]) -> String {
        self.store.lock().unwrap().loads = leaves.iter().map(|(name, id)| ((*name).to_owned(), id.clone())).collect();
        run(&self.proxy, "POST", "/images/load?quiet=1", data)
    }
    /// The tags with a receipt, as the next start of the proxy reads them.
    fn owned(&self) -> Vec<String> {
        let Ok(data) = std::fs::read(self.root.path().join("images.json")) else { return Vec::new() };
        let state: Value = serde_json::from_slice(&data).unwrap();
        state["tags"].as_object().unwrap().keys().map(|name| name.replace("docker.io/library/", "")).collect()
    }
    /// The paths in what a save of `name` sends, and its `index.json` and
    /// `manifest.json`.
    fn save(&self, name: &str, engine: &[(String, String)]) -> (Vec<String>, String) {
        self.store.lock().unwrap().saves = fixture(&engine.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect::<Vec<_>>());
        let saved = super::save::archive(&run(&self.proxy, "GET", &format!("/images/get?names={name}"), &[])).unwrap();
        let files = super::save::files(&saved);
        let (metadata, blobs) = files.into_iter().partition::<Vec<_>, _>(|(path, _)| path.ends_with(".json"));
        (blobs.into_iter().map(|(path, _)| path).collect(), metadata.into_iter().map(|(_, data)| data).collect())
    }
    fn code(&self, method: &str, path: &str) -> String {
        run(&self.proxy, method, path, &[]).split(' ').nth(1).unwrap().to_owned()
    }
}

#[test]
fn a_loaded_image_is_the_environments_own_and_comes_back_after_a_removal() {
    for containerd in [false, true] {
        let b = bench(containerd);
        let app = image("app");
        let data = archive(&[app.named("app:1")], app.files());
        for _ in 0..2 {
            assert!(b.load(&data, &[("app:1", app.id(containerd))]).contains("Loaded"));
            assert_eq!(b.owned(), ["app:1"], "containerd: {containerd}");
            // Once more over itself.
            b.load(&data, &[("app:1", app.id(containerd))]);
            assert_eq!(b.code("POST", "/images/app:1/tag?repo=app&tag=2"), "201");
            assert_eq!(b.code("DELETE", "/images/app:2"), "200");
            assert_eq!(b.code("DELETE", "/images/app:1"), "200");
            assert!(b.owned().is_empty() && b.store.lock().unwrap().tags.is_empty());
        }
    }
}

/// The one rule: what This PC or another environment had stays theirs, and no
/// answer tells such an image from one that is not there.
#[test]
fn an_image_that_was_there_before_gets_no_receipt_and_is_not_told_from_a_missing_one() {
    for containerd in [false, true] {
        for untagged in [false, true] {
            let b = bench(containerd);
            let app = image("app");
            let id = app.id(containerd);
            if untagged {
                b.store.lock().unwrap().untagged.push(id.clone());
            } else {
                b.store.lock().unwrap().tags.insert("theirs:1".into(), id.clone());
            }
            let reply = b.load(&archive(&[app.named("app:1")], app.files()), &[("app:1", id.clone())]);
            assert!(reply.contains("Loaded") && !reply.contains("error"), "{reply}");
            assert!(b.owned().is_empty(), "containerd: {containerd}, untagged: {untagged}");
            let missing = format!("sha256:{}", "0".repeat(64));
            for (method, there, not) in [
                ("GET", "/images/get?names=app:1".to_owned(), "/images/get?names=nothing:1".to_owned()),
                ("GET", format!("/images/get?names={id}"), format!("/images/get?names={missing}")),
                ("DELETE", "/images/app:1".into(), "/images/nothing:1".into()),
                ("POST", "/images/app:1/tag?repo=mine".into(), "/images/nothing:1/tag?repo=mine".into()),
            ] {
                let reply = run(&b.proxy, method, &there, &[]);
                assert_eq!(reply, run(&b.proxy, method, &not, &[]), "{there}");
                assert!(reply.starts_with("HTTP/1.1 404") && reply.contains("did not have it before"), "{reply}");
            }
            assert!(b.store.lock().unwrap().tags.contains_key("app:1"));
        }
    }
}

#[test]
fn an_archive_that_does_not_bring_the_whole_image_gives_no_receipt() {
    let app = image("app");
    let without = |part: &str| app.files().into_iter().filter(|(path, _)| *path != blob(part).0).collect::<Vec<_>>();
    // Under the layer's name are other bytes.
    let mut lies = without(&app.layer);
    lies.push((blob(&app.layer).0, "other bytes".into()));
    for (what, files, stores) in [
        ("no file", vec![], &[false, true][..]),
        ("no layer", without(&app.layer), &[false, true]),
        ("a false layer", lies, &[false, true]),
        ("no config", without(&app.config), &[false, true]),
        ("no manifest", without(&app.manifest), &[true]),
    ] {
        for &containerd in stores {
            let b = bench(containerd);
            b.load(&archive(&[app.named("app:1")], files.clone()), &[("app:1", app.id(containerd))]);
            assert!(b.owned().is_empty(), "{what}, containerd: {containerd}");
        }
    }
}

/// One file can read as a config to the graph store and as a manifest to the
/// other. Each store's image is proved by that store's rule alone.
#[test]
fn a_proof_for_one_store_is_none_for_the_other() {
    let own = image("own");
    let theirs = hash("their layer");
    let both = json!({"rootfs":{"diff_ids":[theirs]},"config":part(CONFIG, &own.config),"layers":[]}).to_string();
    let mut files = own.files();
    files.extend([blob(&both), ("plain.json".into(), both.clone())]);
    let entry = json!({"mediaType":MANIFEST,"digest":hash(&both),"annotations":{"io.containerd.image.name":"docker.io/library/app:1"}});
    files.push(("index.json".into(), json!({"manifests":[entry]}).to_string()));
    files.push(("manifest.json".into(), json!([{"Config":"plain.json","RepoTags":["app:1"],"Layers":["theirs"]}]).to_string()));
    let data = archive(&[], files);
    let named = inspect(&data).unwrap().into_values().next().unwrap();
    assert!(named.layered.is_empty() && named.trees.contains_key(&hash(&both)));
    let b = bench(false);
    b.load(&data, &[("app:1", hash(&both))]);
    assert!(b.owned().is_empty());
}

/// The proof goes by the type a descriptor gives, as the containerd store does.
#[test]
fn a_part_that_is_no_config_or_layer_by_its_type_proves_nothing() {
    let (app, other) = (image("app"), image("other"));
    let list = json!({"mediaType":INDEX,"manifests":[part(MANIFEST, &other.manifest)]}).to_string();
    let docker = |kind: &str| format!("application/vnd.docker.distribution.manifest.{kind}v2+json");
    let layer = part(LAYER, &app.layer);
    let config = part(CONFIG, &app.config);
    let owned = |config: &Value, layers: Value| {
        let manifest = json!({"mediaType":MANIFEST,"config":config,"layers":layers}).to_string();
        let mut files = app.files();
        files.extend([blob(&manifest), blob(&other.manifest), blob(&list)]);
        let b = bench(true);
        b.load(&archive(&[("app:1", &app, &manifest)], files), &[("app:1", hash(&manifest))]);
        !b.owned().is_empty()
    };
    assert!(owned(&config, json!([layer])));
    for (kind, data) in [
        (MANIFEST, &other.manifest),
        (&docker(""), &other.manifest),
        (INDEX, &list),
        (&docker("list."), &list),
        ("application/json", &other.manifest),
        ("", &other.manifest),
    ] {
        assert!(!owned(&config, json!([layer, part(kind, data)])), "layer {kind}");
        assert!(!owned(&part(kind, data), json!([layer])), "config {kind}");
    }
    assert!(!owned(&config, json!([layer, {"digest":hash(&other.manifest)}])));
    // Nor do an image and a variant whose type is not that of the document.
    let top = json!({"manifests":[part(MANIFEST, &app.manifest)]}).to_string();
    for (kind, data) in [(INDEX, &app.manifest), (MANIFEST, &top), (LAYER, &app.manifest), (INDEX, &top)] {
        let index = json!({"manifests":[{"mediaType":kind,"digest":hash(data),"annotations":{"io.containerd.image.name":"app:1"}}]});
        let mut files = app.files();
        files.extend([blob(&top), ("index.json".into(), index.to_string())]);
        let named = inspect(&archive(&[], files)).unwrap().into_values().next().unwrap();
        assert_eq!(named.trees.is_empty(), kind != INDEX || *data != top, "{kind} {data}");
    }
}

/// The proof follows the containerd store's walk through every entry.
#[test]
fn an_entry_without_a_name_is_whole_or_nothing_is_proven() {
    let (app, sign) = (image("app"), image("signature"));
    for subject in [
        json!({"io.containerd.manifest.subject":app.id(true)}),
        json!({"vnd.docker.reference.type":"attestation-manifest","vnd.docker.reference.digest":app.id(true)}),
        Value::Null,
    ] {
        for (files, whole) in [(sign.files(), true), (vec![blob(&sign.manifest)], false), (vec![], false)] {
            let mut entry = part(MANIFEST, &sign.manifest);
            entry["annotations"] = subject.clone();
            let mut named = part(MANIFEST, &app.manifest);
            named["annotations"] = json!({"io.containerd.image.name":"app:1"});
            let mut all = app.files();
            all.extend(files);
            all.push(("index.json".into(), json!({"manifests":[named, entry]}).to_string()));
            let data = archive(&[], all);
            let b = bench(true);
            b.load(&data, &[("app:1", app.id(true))]);
            assert_eq!(!b.owned().is_empty(), whole, "{subject}");
        }
    }
}

#[test]
fn an_entry_the_archive_leaves_out_counts_for_each_image_it_is_of() {
    let (app, own, theirs) = (image("app"), image("own"), image("theirs"));
    let mut added = part(MANIFEST, &theirs.manifest);
    added["annotations"] = json!({"io.containerd.manifest.subject":app.id(true)});
    let top = json!({"mediaType":INDEX,"manifests":[part(MANIFEST, &own.manifest), added]}).to_string();
    let mut files = app.files();
    files.extend(own.files());
    files.push(blob(&top));
    let data = archive(&[app.named("app:1"), ("own:1", &own, &top)], files);
    let b = bench(true);
    b.store.lock().unwrap().variants = json!([{"ID":own.id(true),"Available":true},{"ID":app.id(true),"Available":true}]);
    b.load(&data, &[("app:1", app.id(true)), ("own:1", hash(&top))]);
    assert!(b.owned().is_empty());
}

/// `docker save` of two tags of one cached build: one manifest, and an
/// attestation of its own in each index.
#[test]
fn images_of_one_archive_that_share_a_manifest_are_both_whole() {
    let (app, one, two, last) = (image("app"), image("one"), image("two"), image("last"));
    let of = |image: &Image, subject: &Image| {
        let mut entry = part(MANIFEST, &image.manifest);
        entry["annotations"] = json!({"vnd.docker.reference.type":"attestation-manifest","vnd.docker.reference.digest":subject.id(true)});
        entry
    };
    let top = |entries: &[Value]| {
        let mut all = vec![part(MANIFEST, &app.manifest)];
        all.extend(entries.iter().cloned());
        json!({"mediaType":INDEX,"manifests":all}).to_string()
    };
    let owned = |tops: [&String; 2], files: Vec<(String, String)>| {
        let b = bench(true);
        b.load(
            &archive(&[("one:1", &app, tops[0]), ("two:1", &app, tops[1])], files),
            &[("one:1", hash(tops[0])), ("two:1", hash(tops[1]))],
        );
        b.owned()
    };
    let tops = [top(&[of(&one, &app)]), top(&[of(&two, &app)])];
    let mut files = app.files();
    files.extend(one.files().into_iter().chain(two.files()));
    files.extend(tops.iter().map(|top| blob(top)));
    assert_eq!(owned([&tops[0], &tops[1]], files.clone()), ["one:1", "two:1"]);
    // One the archive leaves out counts for both, by way of others too.
    let long = top(&[of(&two, &app), of(&last, &two)]);
    files.push(blob(&long));
    assert!(owned([&tops[0], &long], files.clone()).is_empty());
    files.extend(last.files());
    assert_eq!(owned([&tops[0], &long], files), ["one:1", "two:1"]);
}

#[test]
fn a_save_of_a_loaded_image_has_only_what_was_loaded() {
    let (app, theirs, sign, own) = (image("app"), image("theirs"), image("their signature"), image("own signature"));
    let top = json!({"mediaType":INDEX,"manifests":[part(MANIFEST, &app.manifest), part(MANIFEST, &theirs.manifest)]}).to_string();
    let belongs = |image: &Image| {
        let mut entry = part(MANIFEST, &image.manifest);
        entry["annotations"] = json!({"io.containerd.manifest.subject":hash(&top)});
        entry
    };
    let mut named = part(INDEX, &top);
    named["annotations"] = json!({"io.containerd.image.name":"app:1"});
    let mut files = app.files();
    files.extend(own.files());
    files.push(blob(&top));
    let mut brought = files.iter().map(|(path, _)| path.clone()).collect::<Vec<_>>();
    brought.sort();
    files.push(("index.json".into(), json!({"manifests":[named, belongs(&own)]}).to_string()));
    let b = bench(true);
    b.store.lock().unwrap().variants = json!([{"ID":app.id(true),"Available":true},{"ID":theirs.id(true),"Available":false}]);
    b.load(&archive(&[], files.clone()), &[("app:1", hash(&top))]);
    assert_eq!(b.owned(), ["app:1"]);

    // The engine's own archive, with more in it.
    let engine = |row: &Image| {
        let mut all = BTreeMap::from_iter(files.clone());
        all.extend(theirs.files().into_iter().chain(sign.files()));
        all.insert("index.json".into(), json!({"manifests":[part(INDEX, &top), belongs(&own), belongs(&sign)]}).to_string());
        let row = json!([{"Config":blob(&row.config).0,"RepoTags":null,"Layers":[blob(&row.layer).0]}]);
        all.insert("manifest.json".into(), row.to_string());
        all.into_iter().collect::<Vec<_>>()
    };
    let foreign = [&theirs, &sign].map(|image| image.files().into_iter().map(|(path, _)| path[13..].to_owned())).into_iter().flatten();
    let foreign = foreign.collect::<Vec<_>>();
    let check = |b: &Bench, name: &str| {
        for (row, rows) in [(&app, 1), (&theirs, 0)] {
            let (paths, metadata) = b.save(name, &engine(row));
            assert_eq!(paths, brought);
            assert!(foreign.iter().all(|hash| !metadata.contains(hash)) && metadata.contains(&own.id(true)), "{metadata}");
            assert_eq!(metadata.matches("\"Config\"").count(), rows);
        }
    };
    check(&b, "app:1");
    check(&b, &hash(&top));
    // Under another tag, and after a restart of the proxy.
    assert_eq!(b.code("POST", "/images/app:1/tag?repo=app&tag=2"), "201");
    assert_eq!(b.code("DELETE", "/images/app:1"), "200");
    let b = Bench { proxy: proxy(b.root.path()), ..b };
    check(&b, "app:2");
    // Nothing is kept of an image without a tag.
    let kept = || std::fs::read_to_string(b.root.path().join("images.json")).unwrap().contains(&app.id(true));
    assert!(kept());
    assert_eq!(b.code("DELETE", "/images/app:2"), "200");
    assert!(!kept());
}

#[test]
fn what_is_kept_of_loaded_images_has_an_end() {
    let app = image("app");
    let full = hash("full");
    // The image has three parts.
    for (kept, owned) in [(32765, vec!["app:1", "full:1"]), (32766, vec!["full:1"])] {
        let b = bench(true);
        let held = (0..kept).map(|i| format!("sha256:{i:064x}")).collect::<Vec<_>>();
        let state = json!({"environment":"guest","tags":{"docker.io/library/full:1":full},"held":{&full:held}});
        std::fs::write(b.root.path().join("images.json"), state.to_string()).unwrap();
        let b = Bench { proxy: proxy(b.root.path()), ..b };
        b.load(&archive(&[app.named("app:1")], app.files()), &[("app:1", app.id(true))]);
        // A load without a receipt writes nothing, and the file is as it was.
        assert_eq!(b.owned(), owned);
    }
}

/// What the environment could save whole before stays so after a load of it.
#[test]
fn a_load_of_an_own_image_takes_nothing_from_its_save() {
    let (app, more) = (image("app"), image("more"));
    let b = bench(true);
    let id = app.id(true);
    let tags = json!({"docker.io/library/built:1":id});
    std::fs::write(b.root.path().join("images.json"), json!({"environment":"guest","tags":tags}).to_string()).unwrap();
    let b = Bench { proxy: proxy(b.root.path()), ..b };
    b.store.lock().unwrap().tags.insert("built:1".into(), id.clone());
    b.load(&archive(&[app.named("app:1")], app.files()), &[("app:1", id)]);
    assert_eq!(b.owned(), ["app:1", "built:1"]);
    let mut files = app.files();
    files.extend(more.files());
    files.push(("index.json".into(), json!({"manifests":[part(MANIFEST, &app.manifest)]}).to_string()));
    files.push(("manifest.json".into(), "[]".into()));
    assert_eq!(b.save("app:1", &files).0.len(), 6);
}

#[test]
fn a_variant_the_archive_left_out_must_not_be_on_the_engine() {
    let (app, other) = (image("app"), image("other"));
    let entry = |image: &Image| json!({"mediaType":MANIFEST,"digest":hash(&image.manifest)});
    let top = json!({"mediaType":INDEX,"manifests":[entry(&app), entry(&other)]}).to_string();
    let mut files = app.files();
    files.push(blob(&top));
    let data = archive(&[("app:1", &app, &top)], files.clone());
    let row = |image: &Image, there: Value| json!({"ID":hash(&image.manifest),"Available":there});
    for (variants, owned) in [
        (json!([row(&app, json!(true)), row(&other, json!(false))]), true),
        (json!([row(&app, json!(true)), row(&other, json!(true))]), false),
        (json!([row(&app, json!(true)), row(&other, Value::Null)]), false),
        // One the engine says nothing of, by a list that is short or empty.
        (json!([row(&app, json!(true))]), false),
        (json!([]), false),
        // An engine that does not know the question.
        (Value::Null, false),
    ] {
        let b = bench(true);
        b.store.lock().unwrap().variants = variants.clone();
        b.load(&data, &[("app:1", hash(&top))]);
        assert_eq!(!b.owned().is_empty(), owned, "{variants}");
    }
    // Brought whole, there is nothing to ask. An index of nothing the archive
    // has, and one that is a manifest as well, prove nothing.
    files.extend(other.files());
    let trees = |top: &str, files: Vec<(String, String)>| {
        inspect(&archive(&[("app:1", &app, top)], files)).unwrap().into_values().next().unwrap().trees
    };
    assert!(trees(&top, files.clone())[&hash(&top)].missing.is_empty());
    assert!(trees(&top, vec![blob(&top)]).is_empty());
    let mixed = top.replacen('{', r#"{"layers":[],"#, 1);
    files.push(blob(&mixed));
    assert!(trees(&mixed, files.clone()).is_empty());
    // A variant that is an index itself could hide what is under it.
    let nested = json!({"mediaType":INDEX,"manifests":[entry(&app), {"mediaType":INDEX,"digest":hash("elsewhere")}]}).to_string();
    files.push(blob(&nested));
    assert!(trees(&nested, files).is_empty());
}

#[test]
fn another_client_that_steps_in_during_the_load_keeps_its_image() {
    for containerd in [false, true] {
        let app = image("app");
        let id = app.id(containerd);
        let data = archive(&[app.named("app:1")], app.files());
        // The same image under its own name, and by digest.
        for theirs in ["theirs:1".to_owned(), format!("theirs@{id}")] {
            let b = bench(containerd);
            b.load(&data, &[("app:1", id.clone()), (&theirs, id.clone())]);
            assert!(b.owned().is_empty(), "{theirs}");
        }
        // The graph store lists the digest of their pull apart from the tags.
        // The containerd store makes one up for each tag, from the ID.
        for (pin, owned) in [(hash("their manifest"), false), (id.clone(), true)] {
            let b = bench(containerd);
            b.store.lock().unwrap().pins = vec![format!("app@{pin}")];
            b.load(&data, &[("app:1", id.clone())]);
            assert_eq!(!b.owned().is_empty(), owned, "{pin}");
        }
        // Our tag on another image.
        let b = bench(containerd);
        assert!(b.load(&data, &[("app:1", hash("theirs"))]).contains("unexpected image"));
        assert!(b.owned().is_empty());
    }
}

#[test]
fn each_image_of_an_archive_is_judged_alone() {
    for containerd in [false, true] {
        let (one, two, three) = (image("one"), image("two"), image("three"));
        let mut files = one.files();
        files.extend(two.files());
        // The containerd store walks the whole archive, so there a part that
        // is not whole leaves nothing proven.
        files.extend(three.files().into_iter().skip(usize::from(!containerd)));
        let data = archive(&[one.named("one:1"), one.named("one:2"), two.named("two:1"), three.named("three:1")], files);
        let b = bench(containerd);
        b.store.lock().unwrap().tags.insert("theirs:1".into(), two.id(containerd));
        let ids = [&one, &one, &two, &three].map(|image| image.id(containerd));
        b.load(&data, &["one:1", "one:2", "two:1", "three:1"].into_iter().zip(ids).collect::<Vec<_>>());
        let mut own = vec!["one:1", "one:2"];
        own.extend(containerd.then_some("three:1"));
        assert_eq!(b.owned(), own);
        // One more name for an image that is owned is what `docker tag` gives.
        b.load(&archive(&[one.named("again:1")], one.files()), &[("again:1", one.id(containerd))]);
        own.insert(0, "again:1");
        assert_eq!(b.owned(), own);
    }
    // Without a name there is nothing a receipt could be for.
    let b = bench(true);
    let nameless = image("nameless");
    let data = archive(&[], nameless.files());
    assert!(b.load(&data, &[]).contains("Loaded"));
    assert_eq!(b.store.lock().unwrap().log, ["POST /v1.45/images/load?quiet=1"]);
}

/// The proof does not rest on how the load ended, and without it the
/// environment could neither use nor remove what is there.
#[test]
fn what_a_failed_load_left_behind_is_owned_by_the_same_rule() {
    let (one, two) = (image("one"), image("two"));
    let mut files = one.files();
    files.extend(two.files());
    let b = bench(true);
    b.store.lock().unwrap().says = json!({"error":"x","errorDetail":{"message":"x"}});
    let reply = b.load(&archive(&[one.named("one:1"), two.named("two:1")], files), &[("one:1", one.id(true))]);
    assert_eq!(reply.matches("error\"").count(), 1, "{reply}");
    assert_eq!(b.owned(), ["one:1"]);
}

#[test]
fn in_doubt_the_load_goes_on_without_a_receipt() {
    let app = image("app");
    let data = archive(&[app.named("app:1")], app.files());
    let by_id = "GET /v1.45/images/sha256:";
    for broken in ["GET /v1.45/info", by_id] {
        let b = bench(true);
        b.store.lock().unwrap().broken = Some(broken);
        let reply = b.load(&data, &[("app:1", app.id(true))]);
        assert!(reply.contains("Loaded") && !reply.contains("error"), "{reply}");
        assert!(b.owned().is_empty(), "{broken}");
    }
    // The IDs are asked about before the archive goes out, not after.
    let b = bench(true);
    b.load(&data, &[("app:1", app.id(true))]);
    let log = b.store.lock().unwrap().log.clone();
    let at = |start: &str| log.iter().position(|line| line.starts_with(start)).unwrap();
    assert!(at(by_id) < at("POST "), "{log:?}");
}

#[test]
fn proving_an_archive_has_an_end() {
    let app = image("app");
    let large = format!("{}{}", app.config, " ".repeat(1024 * 1024));
    let rows = (0..32).map(|i| json!({"Config":"large.json","RepoTags":[format!("app:{i}")],"Layers":[blob(&app.layer).0]}));
    let rows = Value::from(rows.collect::<Vec<_>>()).to_string();
    let mut files = app.files();
    files.extend([("large.json".into(), large.clone()), ("manifest.json".into(), rows)]);
    let named = inspect(&archive(&[], files)).unwrap();
    let whole = named.values().filter(|named| named.layered.contains(&hash(&large))).count();
    assert_eq!((named.len(), whole), (32, 15));
}
