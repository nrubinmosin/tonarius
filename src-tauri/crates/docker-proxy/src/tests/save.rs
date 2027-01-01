use super::*;
use crate::archive::{fixture, inspect, rebuild};
use crate::images::Tag;

fn hash(c: char) -> String {
    c.to_string().repeat(64)
}
fn id(c: char) -> String {
    format!("sha256:{}", hash(c))
}
/// A proxy that owns these tags.
fn owning(root: &Path, tags: &[(&str, char)]) -> Proxy {
    let tags = tags.iter().map(|(name, c)| (Tag::parse(name).unwrap().0, id(*c))).collect::<std::collections::BTreeMap<_, _>>();
    std::fs::write(root.join("images.json"), json!({"environment":"guest","tags":tags}).to_string()).unwrap();
    proxy(root)
}
/// What the engine writes for one image asked for by ID.
fn containerd(c: char) -> Vec<u8> {
    let config = format!("blobs/sha256/{}", hash('d'));
    let index = json!({"schemaVersion":2,"manifests":[
        {"mediaType":"manifest","digest":id(c),"size":4,"annotations":{"containerd.io/distribution.source.example.com":"other/place"}},
        {"mediaType":"manifest","digest":id('e'),"size":3,"annotations":{"io.containerd.manifest.subject":id(c),"other":"place"}},
    ]});
    fixture(&[
        (&format!("blobs/sha256/{}", hash(c)), "tree"),
        (&config, "{}"),
        (&format!("blobs/sha256/{}", hash('e')), "sig"),
        ("index.json", &index.to_string()),
        ("manifest.json", &json!([{"Config":config,"RepoTags":null,"Layers":[]}]).to_string()),
        ("oci-layout", r#"{"imageLayoutVersion":"1.0.0"}"#),
    ])
}
fn graph(c: char) -> Vec<u8> {
    fixture(&[
        (&format!("blobs/sha256/{}", hash(c)), "{}"),
        (&format!("blobs/sha256/{}", hash('9')), "tree"),
        ("index.json", &json!({"manifests":[{"mediaType":"manifest","digest":id('9'),"size":4}]}).to_string()),
        ("manifest.json", &json!([{"Config":format!("blobs/sha256/{}", hash(c)),"RepoTags":null,"Layers":[]}]).to_string()),
        ("oci-layout", "{}"),
        ("repositories", r#"{"other":{"place":"x"}}"#),
    ])
}
/// The engine's framing. Cut short, the last chunk is missing.
fn chunked(data: &[u8], whole: bool) -> Vec<u8> {
    let mut out = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
    for part in data.chunks(700) {
        out.extend(format!("{:x}\r\n", part.len()).bytes());
        out.extend(part);
        out.extend(b"\r\n");
    }
    if whole {
        out.extend(b"0\r\n\r\n");
    }
    out
}
fn plain(status: u16, body: &Value) -> Vec<u8> {
    let body = body.to_string();
    format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\n\r\n{body}", body.len()).into_bytes()
}
fn is(c: char) -> Vec<u8> {
    plain(200, &json!({"Id":id(c)}))
}
fn engine(root: &Path, replies: Vec<Vec<u8>>) -> thread::JoinHandle<Vec<String>> {
    let listener = UnixListener::bind(root.join("engine")).unwrap();
    thread::spawn(move || {
        let answer = |reply: Vec<u8>| {
            let mut reader = BufReader::new(listener.accept().unwrap().0);
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") {
                assert_ne!(reader.read_line(&mut head).unwrap(), 0)
            }
            // The proxy can have seen enough and be gone.
            let _ = reader.get_mut().write_all(&reply);
            head.lines().next().unwrap().to_owned()
        };
        replies.into_iter().map(answer).collect()
    })
}
/// The archive in a reply, `None` where its body has no end.
pub(super) fn archive(reply: &str) -> Option<Vec<u8>> {
    let (head, mut body) = reply.split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with("HTTP/1.1 200 OK\r\n") && head.contains("Content-Type: application/x-tar"), "{head}");
    let mut out = Vec::new();
    loop {
        let (size, rest) = body.split_once("\r\n")?;
        let size = usize::from_str_radix(size, 16).unwrap();
        if size == 0 {
            assert_eq!(rest, "\r\n");
            return Some(out);
        }
        out.extend(rest.get(..size)?.as_bytes());
        body = rest.get(size + 2..)?;
    }
}
pub(super) fn files(archive: &[u8]) -> Vec<(String, String)> {
    let mut archive = tar::Archive::new(archive);
    archive
        .entries()
        .unwrap()
        .map(|entry| {
            let mut entry = entry.unwrap();
            let mut data = String::new();
            entry.read_to_string(&mut data).unwrap();
            (String::from_utf8(entry.path_bytes().into_owned()).unwrap(), data)
        })
        .collect()
}
fn read(files: &[(String, String)], path: &str) -> Value {
    serde_json::from_str(&files.iter().find(|(name, _)| name == path).unwrap().1).unwrap()
}

#[test]
fn owned_images_are_asked_for_by_id_and_named_as_they_were_asked() {
    let root = tempfile::tempdir().unwrap();
    let p = owning(root.path(), &[("app:one", 'a'), ("example.com/team/app:two", 'a'), ("tool:x", 'b')]);
    let server = engine(root.path(), vec![is('a'), is('b'), is('a'), chunked(&containerd('a'), true), chunked(&containerd('b'), true)]);
    let reply = run(&p, "GET", "/images/get?names=app:one&names=tool:x&names=example.com%2Fteam%2Fapp:two", &[]);
    let saved = archive(&reply).unwrap();
    let requests = server.join().unwrap();
    // No tag goes to the engine with the export: it could have moved.
    assert_eq!(requests[3], format!("GET /v1.45/images/get?names={} HTTP/1.1", id('a')));
    assert_eq!(requests[4], format!("GET /v1.45/images/get?names={} HTTP/1.1", id('b')));

    let files = files(&saved);
    let paths = files.iter().map(|(path, _)| path.as_str()).collect::<std::collections::BTreeSet<_>>();
    assert_eq!(paths.len(), files.len(), "a shared blob is there twice");
    let rows = read(&files, "manifest.json");
    assert_eq!(rows[0]["RepoTags"], json!(["app:one", "example.com/team/app:two"]));
    assert_eq!(rows[1]["RepoTags"], json!(["tool:x"]));
    let index = read(&files, "index.json");
    let named =
        |i: usize| (index["manifests"][i]["digest"].clone(), index["manifests"][i]["annotations"]["io.containerd.image.name"].clone());
    // The signature stays with its image, and nobody's repository is told.
    assert_eq!(index["manifests"][0]["annotations"], json!({"io.containerd.manifest.subject":id('a')}));
    assert_eq!(named(1), (json!(id('a')), json!("docker.io/library/app:one")));
    assert_eq!(named(2), (json!(id('a')), json!("example.com/team/app:two")));
    assert_eq!(named(4), (json!(id('b')), json!("docker.io/library/tool:x")));
    assert!(!reply.contains("place"), "{reply}");

    // A load here takes it, under the same names.
    let targets = inspect(&rebuild(&saved).unwrap()).unwrap();
    assert_eq!(
        targets.keys().cloned().collect::<Vec<_>>(),
        ["app:one", "tool:x", "example.com/team/app:two"].map(|n| Tag::parse(n).unwrap())
    );
}

#[test]
fn a_graph_stores_archive_loses_the_file_a_load_here_refuses() {
    let root = tempfile::tempdir().unwrap();
    let p = owning(root.path(), &[("app:one", 'a')]);
    let server = engine(root.path(), vec![is('a'), chunked(&graph('a'), true)]);
    let saved = archive(&run(&p, "GET", "/images/app:one/get", &[])).unwrap();
    server.join().unwrap();
    assert!(!files(&saved).iter().any(|(path, _)| path == "repositories"));
    assert_eq!(inspect(&rebuild(&saved).unwrap()).unwrap().into_keys().collect::<Vec<_>>(), [Tag::parse("app:one").unwrap()]);
}

#[test]
fn an_image_saved_by_id_has_no_name() {
    let root = tempfile::tempdir().unwrap();
    let p = owning(root.path(), &[("app:one", 'a')]);
    let tagged = plain(200, &json!({"Id":id('a'),"RepoTags":["app:one","theirs:tag"]}));
    let server = engine(
        root.path(),
        [id('a'), hash('a'), "a".repeat(12)].iter().flat_map(|_| [tagged.clone(), chunked(&containerd('a'), true)]).collect(),
    );
    for name in [id('a'), hash('a'), "a".repeat(12)] {
        let reply = run(&p, "GET", &format!("/images/get?names={name}"), &[]);
        let files = files(&archive(&reply).unwrap());
        assert_eq!(read(&files, "manifest.json")[0]["RepoTags"], Value::Null);
        assert!(!reply.contains("theirs") && !reply.contains("app:one"));
    }
    server.join().unwrap();
}

#[test]
fn one_image_that_is_not_owned_refuses_the_whole_save() {
    let missing = {
        let root = tempfile::tempdir().unwrap();
        let p = owning(root.path(), &[]);
        let server = engine(root.path(), vec![plain(404, &json!({"message":"No such image"}))]);
        let reply = run(&p, "GET", "/images/get?names=nothing:x", &[]);
        server.join().unwrap();
        reply
    };
    assert!(missing.starts_with("HTTP/1.1 404") && missing.contains("resource not found"), "{missing}");
    let (foreign, digest) = (id('f'), format!("app:one@{}", id('a')));
    for (names, inspected) in [
        (vec!["theirs:x"], vec!['f']),
        (vec!["app:one", "theirs:x"], vec!['a', 'f']),
        (vec!["theirs:x", "app:one"], vec!['f']),
        (vec!["app:one", foreign.as_str()], vec!['a', 'f']),
        // A tag another client moved since the receipt.
        (vec!["app:one"], vec!['f']),
        // A digest reference has no receipt, whatever the tag in it.
        (vec![digest.as_str()], vec![]),
        (vec!["theirs"], vec![]),
    ] {
        let root = tempfile::tempdir().unwrap();
        let p = owning(root.path(), &[("app:one", 'a')]);
        let server = engine(root.path(), inspected.iter().map(|c| is(*c)).collect());
        let query = names.iter().map(|name| format!("names={name}")).collect::<Vec<_>>().join("&");
        assert_eq!(run(&p, "GET", &format!("/images/get?{query}"), &[]), missing, "{names:?}");
        assert!(server.join().unwrap().iter().all(|line| line.contains("/json ")), "{names:?}");
    }
}

#[test]
fn a_tag_being_written_is_not_saved() {
    let root = tempfile::tempdir().unwrap();
    let p = owning(root.path(), &[("app:one", 'a'), ("app:two", 'b')]);
    let server = engine(root.path(), vec![is('a'), is('a'), is('b')]);
    let lease = p.images.reserve([Tag::parse("app:one").unwrap()].into()).unwrap();
    assert!(run(&p, "GET", "/images/get?names=app:one", &[]).starts_with("HTTP/1.1 404"));
    assert!(run(&p, "GET", "/images/get?names=app", &[]).contains("image name busy"));
    drop(lease);
    // The one still to be asked for.
    p.images.reserve([Tag::parse("app:two").unwrap()].into()).unwrap();
    server.join().unwrap();
}

#[test]
fn a_repository_without_a_tag_stands_for_its_owned_tags() {
    let root = tempfile::tempdir().unwrap();
    let p = owning(root.path(), &[("app:one", 'a'), ("app:two", 'b'), ("app:gone", 'c'), ("apple:x", 'c')]);
    // In the order of the names. "gone" is another image by now.
    let server = engine(root.path(), vec![is('f'), is('a'), is('b'), chunked(&containerd('a'), true), chunked(&containerd('b'), true)]);
    let saved = archive(&run(&p, "GET", "/images/get?names=app", &[])).unwrap();
    assert_eq!(inspect(&saved).unwrap().into_keys().collect::<Vec<_>>(), ["app:one", "app:two"].map(|n| Tag::parse(n).unwrap()));
    assert!(server.join().unwrap().iter().all(|line| !line.contains("names=app") && !line.contains("app/json")));
}

#[test]
fn only_a_bounded_number_of_names_and_no_other_parameter() {
    let root = tempfile::tempdir().unwrap();
    let p = owning(root.path(), &[]);
    for (path, words) in [
        ("/images/get", "no image to save"),
        ("/images/get?names=a:x&platform=linux%2Famd64", "unsupported parameter"),
        ("/images/get?names=a:x&platform=a&platform=b", "invalid query"),
        ("/images/a:x/get?names=b:y", "unsupported parameter"),
        ("/images/json?names=a&names=b", "invalid query"),
        ("/images/a:x/get?names=b&names=c", "invalid query"),
        ("/images/get?names=", "invalid image name"),
        ("/images/get?names=a%26names%3Db", "invalid image name"),
        ("/images/get?names=..%2Fa:x", "invalid image name"),
    ] {
        let reply = run(&p, "GET", path, &[]);
        assert!(reply.starts_with("HTTP/1.1 403") && reply.contains(words), "{path}: {reply}");
    }
    let names = (0..33).map(|i| format!("names=app:t{i}")).collect::<Vec<_>>().join("&");
    let root = tempfile::tempdir().unwrap();
    let tags = (0..33).map(|i| format!("app:t{i}")).collect::<Vec<_>>();
    let p = owning(root.path(), &tags.iter().map(|tag| (tag.as_str(), 'a')).collect::<Vec<_>>());
    let server = engine(root.path(), vec![is('a'); 64]);
    for query in [names.as_str(), "names=app"] {
        let reply = run(&p, "GET", &format!("/images/get?{query}"), &[]);
        assert!(reply.starts_with("HTTP/1.1 403") && reply.contains("too many images"), "{reply}");
    }
    assert!(server.join().unwrap().iter().all(|line| line.contains("/json ")));
}

#[test]
fn an_archive_that_breaks_off_is_never_ended_and_carries_no_engine_text() {
    let whole = containerd('a');
    let secret = br#"{"errorDetail":{"message":"open /srv/secret: theirs:tag"}}"#;
    let swapped = containerd('f');
    let strange = fixture(&[("etc/passwd", "secret"), ("index.json", "{}"), ("manifest.json", "[]")]);
    for (case, body) in [
        ("text behind the archive", chunked(&[&whole[..], secret].concat(), true)),
        ("text in place of an entry", chunked(&[&whole[..1024], secret].concat(), true)),
        ("text in place of a blob", chunked(&[&whole[..512], secret].concat(), true)),
        ("a connection cut in a blob", chunked(&whole[..514], false)),
        ("a connection cut at the end", chunked(&whole, false)),
        ("the archive of another image", chunked(&swapped, true)),
        ("a file no store writes", chunked(&strange, true)),
        ("no archive", chunked(b"", true)),
    ] {
        let root = tempfile::tempdir().unwrap();
        let p = owning(root.path(), &[("app:one", 'a')]);
        let server = engine(root.path(), vec![is('a'), body]);
        let reply = run(&p, "GET", "/images/get?names=app:one", &[]);
        assert!(archive(&reply).is_none(), "{case}");
        assert!(!reply.contains("secret") && !reply.contains("theirs"), "{case}: {reply}");
        server.join().unwrap();
    }
}

/// The engine fails while it reads a file, and its text goes on where the bytes
/// of the file should. Nothing of it may be sent, also not what stands before the
/// place where the proxy begins to send, or fills the file up to its end.
#[test]
fn text_in_place_of_a_large_blobs_bytes_never_leaves() {
    const MIB: usize = 1024 * 1024;
    let text = |len: usize| format!("{{\"message\":\"open /srv/secret: theirs:tag{}\"}}\r\n", "#".repeat(len - 44)).into_bytes();
    let size = 5 * MIB;
    let path = format!("blobs/sha256/{}", hash('a'));
    let mut cases =
        vec![(0, 200), (0, 2000), (size / 2, 200), (size - 100, 200), (size - 200, 200), (size - 512, 512), (size - 2000, 2000)];
    // Around each place where the output, with its header, is cut in two.
    for at in [MIB, 2 * MIB, 3 * MIB, 4 * MIB] {
        cases.extend([(at - 612, 200), (at - 512, 200), (at - 712, 200), (at - 100, 200), (at, 200)]);
    }
    for (at, len) in cases {
        let text = text(len);
        assert_eq!(text.len(), len);
        let mut body = crate::archive::header(&path, Some(size as u64)).unwrap().as_bytes().to_vec();
        body.resize(512 + at, b'x');
        body.extend(&text);
        let root = tempfile::tempdir().unwrap();
        let p = owning(root.path(), &[("app:one", 'a')]);
        let server = engine(root.path(), vec![is('a'), chunked(&body, true)]);
        let (mut client, down) = UnixStream::pair().unwrap();
        client.write_all(b"GET /v1.45/images/get?names=app:one HTTP/1.1\r\nHost: test\r\n\r\n").unwrap();
        let reply = thread::scope(|s| {
            s.spawn(|| exchange(down, &p));
            let mut reply = String::new();
            client.read_to_string(&mut reply).unwrap();
            reply
        });
        server.join().unwrap();
        assert!(archive(&reply).is_none(), "{at} {len}");
        assert!(!reply.contains(['{', '#', '"']), "{at} {len}");
        // What came long before it did go out, so there was something to cut.
        assert_eq!(reply.contains("xxxx"), 512 + at + len >= 2 * MIB, "{at} {len}");
    }
}

/// Broken off between two files, an archive is still not whole.
#[test]
fn an_archive_without_its_end_is_not_ended() {
    let whole = containerd('a');
    let end = whole.iter().rposition(|b| *b != 0).unwrap().next_multiple_of(512);
    let root = tempfile::tempdir().unwrap();
    let p = owning(root.path(), &[("app:one", 'a')]);
    let server = engine(root.path(), vec![is('a'), chunked(&whole[..end], true), is('a'), chunked(&whole[..end + 1024], true)]);
    assert!(archive(&run(&p, "GET", "/images/get?names=app:one", &[])).is_none());
    assert!(archive(&run(&p, "GET", "/images/get?names=app:one", &[])).is_some());
    server.join().unwrap();
}

#[test]
fn an_export_the_engine_refuses_keeps_its_status_line() {
    for (status, expected) in [(404, "HTTP/1.1 404"), (500, "HTTP/1.1 502")] {
        let root = tempfile::tempdir().unwrap();
        let p = owning(root.path(), &[("app:one", 'a')]);
        let server = engine(root.path(), vec![is('a'), plain(status, &json!({"message":"/srv/secret"}))]);
        let reply = run(&p, "GET", "/images/get?names=app:one", &[]);
        assert!(reply.starts_with(expected) && !reply.contains("secret"), "{reply}");
        server.join().unwrap();
    }
}

#[test]
fn an_export_ends_with_its_client() {
    let root = tempfile::tempdir().unwrap();
    let p = owning(root.path(), &[("app:one", 'a')]);
    let listener = UnixListener::bind(root.path().join("engine")).unwrap();
    let server = thread::spawn(move || {
        for reply in [is('a'), b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_vec()] {
            let mut reader = BufReader::new(listener.accept().unwrap().0);
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") {
                assert_ne!(reader.read_line(&mut head).unwrap(), 0)
            }
            let mut stream = reader.into_inner();
            stream.write_all(&reply).unwrap();
            if head.contains("/images/get") {
                // A blob of 9 GiB: the export is over long before it is.
                let header = crate::archive::header(&format!("blobs/sha256/{}", hash('a')), Some(9 << 30)).unwrap();
                assert_eq!(header.entry_size().unwrap(), 9 << 30);
                stream.write_all(header.as_bytes()).unwrap();
                while stream.write_all(&[0; 65536]).is_ok() {}
            }
        }
    });
    let (mut client, down) = UnixStream::pair().unwrap();
    client.write_all(b"GET /v1.45/images/get?names=app:one HTTP/1.1\r\nHost: test\r\n\r\n").unwrap();
    thread::scope(|s| {
        s.spawn(|| exchange(down, &p));
        client.read_exact(&mut [0; 70_000]).unwrap();
        drop(client);
    });
    server.join().unwrap();
}

/// An engine that owns up to `app:one` and `tool:x`, answers an export of the
/// first image where `quick` says so and prepares every other without an end. It
/// tells of each export it began and of each its client hung up on.
fn preparing(root: &Path, quick: bool) -> std::sync::mpsc::Receiver<&'static str> {
    let listener = UnixListener::bind(root.join("engine")).unwrap();
    let (tell, told) = std::sync::mpsc::channel();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let tell = tell.clone();
            thread::spawn(move || {
                let mut reader = BufReader::new(stream.unwrap());
                let mut head = String::new();
                while !head.ends_with("\r\n\r\n") {
                    assert_ne!(reader.read_line(&mut head).unwrap(), 0)
                }
                let reply = match head.split(' ').nth(1).unwrap() {
                    path if path.ends_with("app:one/json") => is('a'),
                    path if path.ends_with("tool:x/json") => is('b'),
                    path if quick && path.ends_with(&id('a')) => chunked(&containerd('a'), true),
                    path if path.contains("/images/get") => {
                        let _ = tell.send("began");
                        let _ = reader.read(&mut [0]);
                        let _ = tell.send("ended");
                        return;
                    }
                    _ => plain(200, &json!({"Version":"1"})),
                };
                let _ = reader.get_mut().write_all(&reply);
            });
        }
    });
    told
}
fn ask(path: &str) -> (UnixStream, UnixStream) {
    let (mut client, down) = UnixStream::pair().unwrap();
    write!(client, "GET /v1.45{path} HTTP/1.1\r\nHost: test\r\n\r\n").unwrap();
    (client, down)
}

#[test]
fn exports_being_prepared_are_few_and_hold_up_nothing_else() {
    const SOON: std::time::Duration = std::time::Duration::from_secs(20);
    let root = tempfile::tempdir().unwrap();
    let p = owning(root.path(), &[("app:one", 'a')]);
    let told = preparing(root.path(), false);
    thread::scope(|s| {
        let begin = || {
            let (client, down) = ask("/images/get?names=app:one");
            let turn = s.spawn(|| exchange(down, &p));
            assert_eq!(told.recv_timeout(SOON), Ok("began"));
            (client, turn)
        };
        let mut waiting = (0..crate::proxy::MAX_SAVES).map(|_| begin()).collect::<Vec<_>>();
        // Each of them would hold one of the slots every request takes.
        assert!(run(&p, "GET", "/_ping", &[]).ends_with("OK"));
        let reply = run(&p, "GET", "/images/get?names=app:one", &[]);
        assert!(reply.starts_with("HTTP/1.1 403") && reply.contains("too many images are being saved at once. Wait"), "{reply}");
        // A client that leaves ends the engine's work and frees its place.
        let (client, turn) = waiting.pop().unwrap();
        drop(client);
        assert_eq!(told.recv_timeout(SOON), Ok("ended"));
        turn.join().unwrap();
        waiting.push(begin());
        drop(waiting);
    });
}

#[test]
fn the_wait_for_a_later_image_ends_with_the_client_too() {
    const SOON: std::time::Duration = std::time::Duration::from_secs(20);
    let root = tempfile::tempdir().unwrap();
    let p = owning(root.path(), &[("app:one", 'a'), ("tool:x", 'b')]);
    let told = preparing(root.path(), true);
    thread::scope(|s| {
        let (client, down) = ask("/images/get?names=app:one&names=tool:x");
        let turn = s.spawn(|| exchange(down, &p));
        assert_eq!(told.recv_timeout(SOON), Ok("began"));
        drop(client);
        assert_eq!(told.recv_timeout(SOON), Ok("ended"));
        turn.join().unwrap();
    });
}

#[test]
fn a_refused_command_is_named_and_nothing_of_the_request_is_repeated() {
    let root = tempfile::tempdir().unwrap();
    let p = proxy(root.path());
    for (method, path, command) in [
        ("POST", "/commit?container=secret&repo=secret&tag=x", "docker commit. Write the change into a Dockerfile and use docker build."),
        ("POST", "/images/reg.example/secret/push?tag=x", "docker push. Write the image to a file with docker save"),
        ("POST", "/images/prune?filters=secret", "docker image prune. "),
        ("POST", "/build/prune", "docker builder prune. "),
        ("GET", "/system/df", "docker system df. "),
        ("GET", "/images/secret/history", "docker history. "),
        ("GET", "/images/search?term=secret", "docker search. "),
        ("POST", "/auth", "docker login. "),
        ("GET", "/containers/secret/export", "docker export. "),
        ("PUT", "/containers/secret/archive?path=%2F", "docker cp into a container. "),
        ("POST", "/containers/secret/update", "docker update. "),
        ("POST", "/swarm/init", "docker swarm. "),
        ("GET", "/nodes", "docker node. "),
        ("GET", "/services?status=true", "docker service or docker stack. "),
        ("GET", "/secrets", "docker secret. "),
        ("GET", "/configs", "docker config. "),
        ("GET", "/plugins/privileges?remote=secret", "docker plugin. "),
        ("POST", "/images/create?fromSrc=http%3A%2F%2Fsecret%2Fx", "docker import from an address. "),
    ] {
        let reply = run(&p, method, path, &[]);
        assert!(reply.starts_with("HTTP/1.1 403"), "{reply}");
        assert!(reply.contains(&format!("Tonarius: this environment does not allow {command}")), "{method} {path}: {reply}");
        assert!(!reply.replace("docker secret", "").contains("secret"), "{reply}");
    }
    for (method, path) in [("POST", "/secret"), ("GET", "/containers/secret/unknown"), ("GET", "/commit"), ("POST", "/session/x")] {
        let reply = run(&p, method, path, &[]);
        assert!(reply.contains("unsupported Docker endpoint") && !reply.contains("secret"), "{reply}");
    }
    // docker cp sends its files in a framing no other route takes, more of them
    // than a socket holds, and must not find it closed before it reads.
    let (mut client, server) = UnixStream::pair().unwrap();
    let sender = thread::spawn(move || {
        client
            .write_all(b"PUT /v1.45/containers/x/archive HTTP/1.1\r\nHost: test\r\nTransfer-Encoding: chunked\r\n\r\n200000\r\n")
            .unwrap();
        client.write_all(&vec![0; 2 * 1024 * 1024]).unwrap();
        let mut reply = String::new();
        client.read_to_string(&mut reply).unwrap();
        reply
    });
    exchange(server, &p);
    let reply = sender.join().unwrap();
    assert!(reply.contains("docker cp into a container"), "{reply}");
}
