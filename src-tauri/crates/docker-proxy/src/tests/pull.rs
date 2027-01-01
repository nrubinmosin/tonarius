use super::*;

const SECRET: &str = "open /srv/secret/path: other-image:private";

/// Pulls from an engine that answers with `status` and `body`.
fn pull(query: &str, status: u16, body: Value) -> String {
    let root = tempfile::tempdir().unwrap();
    let p = proxy(root.path());
    let mut replies = vec![(404, json!({})), (status, body)];
    // A pull by digest looks nothing up first.
    if query.contains("sha256") {
        replies.remove(0);
    }
    let server = fake(root.path(), replies);
    let reply = run(&p, "POST", &format!("/images/create?{query}"), &[]);
    server.join().unwrap();
    assert!(!root.path().join("images.json").exists(), "{reply}");
    for word in ["secret", "other-image", "resource not found"] {
        assert!(!reply.contains(word), "{reply}");
    }
    reply
}

#[test]
fn a_pull_refused_before_the_stream_is_told_by_its_kind() {
    for (code, status, text, words) in [
        (404, 404, "x: not found", "the registry has no image reg.example/team/app:v1. "),
        (
            404,
            404,
            "pull access denied for x",
            "the registry does not give out reg.example/team/app:v1. It wants a sign-in, or has no such",
        ),
        // The Docker CLI would ask for a password nobody here uses.
        (401, 403, "unauthorized: x", "the registry does not give out reg.example/team/app:v1. "),
        (429, 429, "toomanyrequests: x", "limit on pulls is reached, so it did not give out reg.example/team/app:v1. "),
        (500, 500, "dial tcp: x", "Docker could not reach the registry for reg.example/team/app:v1, "),
        (500, 500, "x", "the pull of reg.example/team/app:v1 failed, and Tonarius cannot tell"),
    ] {
        let reply = pull("fromImage=reg.example%2Fteam%2Fapp&tag=v1", code, json!({"message":format!("{text} {SECRET}")}));
        assert!(reply.starts_with(&format!("HTTP/1.1 {status} ")), "{reply}");
        assert!(reply.contains(&format!("Tonarius: {words}")) || reply.contains(words), "{reply}");
    }
    // A body that is not the engine's form is no reason to pass it on.
    for body in [json!(SECRET), json!([SECRET]), json!({"message":[SECRET]}), Value::Null] {
        assert!(pull("fromImage=app", 500, body).contains("the pull of app failed"));
    }
}

#[test]
fn a_pull_that_fails_within_the_stream_is_told_by_its_kind() {
    for (record, words) in [
        (json!({"error":SECRET,"errorDetail":{"code":429,"message":SECRET}}), "limit on pulls"),
        (json!({"error":SECRET,"errorDetail":{"code":404,"message":SECRET}}), "does not have all of its parts"),
        (json!({"error":SECRET,"errorDetail":{"message":format!("short read: {SECRET}")}}), "lost the connection"),
        (json!({"errorDetail":{"message":SECRET}}), "Tonarius cannot tell"),
        (json!({"error":format!("dial tcp {SECRET}")}), "could not reach the registry"),
        (json!({"error":{"a":SECRET},"status":SECRET,"aux":SECRET}), "Tonarius cannot tell"),
        (json!({"error":null,"status":SECRET}), "Tonarius cannot tell"),
    ] {
        let reply = pull("fromImage=app&tag=v1", 200, record);
        let body: Value = serde_json::from_str(reply.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert!(body["error"].as_str().unwrap().contains(words), "{body}");
        assert!(body["error"].as_str().unwrap().contains("app:v1"), "{body}");
        assert_eq!(body, json!({"error":body["error"],"errorDetail":{"message":body["error"]}}));
    }
}

#[test]
fn a_failed_pull_names_the_image_as_it_was_asked_for() {
    let digest = format!("sha256:{}", "b".repeat(64));
    for (query, name) in [
        ("fromImage=app".to_owned(), "app".to_owned()),
        ("fromImage=app&tag=".into(), "app".into()),
        ("fromImage=docker.io%2Flibrary%2Fapp&tag=v1".into(), "docker.io/library/app:v1".into()),
        ("fromImage=app:v1".into(), "app:v1".into()),
        (format!("fromImage=app&tag={digest}"), format!("app@{digest}")),
        (format!("fromImage=app:v1&tag={digest}"), format!("app:v1@{digest}")),
        (format!("fromImage=app@{digest}&tag=v1"), format!("app@{digest}")),
        (format!("fromImage=app@{digest}&tag={digest}"), format!("app@{digest}")),
    ] {
        let reply = pull(&query, 404, json!({"message":SECRET}));
        assert!(reply.contains(&format!("the registry has no image {name}. ")), "{query}: {reply}");
    }
}

#[test]
fn a_pull_that_breaks_off_does_not_end_like_a_good_one() {
    let root = tempfile::tempdir().unwrap();
    let p = proxy(root.path());
    let listener = UnixListener::bind(root.path().join("engine")).unwrap();
    let server = thread::spawn(move || {
        for reply in [
            "HTTP/1.1 404 X\r\nContent-Length: 2\r\n\r\n{}",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n15\r\n{\"status\":\"Pulling\"}\n\r\n9\r\n{\"status\"",
        ] {
            let mut reader = BufReader::new(listener.accept().unwrap().0);
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") {
                assert_ne!(reader.read_line(&mut head).unwrap(), 0)
            }
            reader.get_mut().write_all(reply.as_bytes()).unwrap();
        }
    });
    let reply = run(&p, "POST", "/images/create?fromImage=app", &[]);
    server.join().unwrap();
    let last = reply.lines().last().unwrap();
    assert!(reply.contains("Pulling") && last.starts_with("{\"error\":") && last.contains("the pull of app failed"), "{reply}");
}

/// What is there but belongs to something else is not told apart by a pull, and
/// the answers for it are what they were.
#[test]
fn foreign_things_keep_their_answers() {
    let root = tempfile::tempdir().unwrap();
    let p = proxy(root.path());
    let missing = (404, json!({"message":SECRET}));
    let server = fake(root.path(), vec![clean_image(), clean_image(), missing.clone(), missing]);
    assert!(run(&p, "POST", "/images/create?fromImage=theirs", &[]).contains("Tonarius: foreign image name. "));
    for (method, path) in [("DELETE", "/images/theirs"), ("DELETE", "/images/nothing"), ("GET", "/images/nothing/json")] {
        let reply = run(&p, method, path, &[]);
        let words = if method == "GET" {
            "Tonarius: resource not found. Only resources created"
        } else {
            "Tonarius: resource not found: this environment"
        };
        assert!(reply.starts_with("HTTP/1.1 404") && reply.contains(words), "{reply}");
        assert!(!reply.contains("secret"), "{reply}");
    }
    assert!(server.join().unwrap().iter().all(|request| request.starts_with("GET ")));
}

/// The records of a classic build with these lines from the engine.
fn build(records: &[Value]) -> Vec<Value> {
    let root = tempfile::tempdir().unwrap();
    let p = proxy(root.path());
    let body = records.iter().map(|record| format!("{record}\n")).collect::<String>();
    let listener = UnixListener::bind(root.path().join("engine")).unwrap();
    let server = thread::spawn(move || {
        let mut reader = BufReader::new(listener.accept().unwrap().0);
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            assert_ne!(reader.read_line(&mut head).unwrap(), 0)
        }
        reader.read_exact(&mut [0; 3]).unwrap();
        write!(reader.get_mut(), "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    });
    let reply = run(&p, "POST", "/build", b"tar");
    server.join().unwrap();
    reply.split_once("\r\n\r\n").unwrap().1.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}
fn failed(text: &str) -> Value {
    json!({"error":text,"errorDetail":{"message":text}})
}
/// What the client is told when `step` fails with `text`.
fn base(step: &str, text: &str) -> String {
    let records =
        [json!({"stream":format!("Step 1/2 : {step}")}), json!({"stream":"\n"}), json!({"status":"Pulling","id":"v"}), failed(text)];
    let told = build(&records);
    assert_eq!(told[..3], records[..3]);
    let words = told[3]["error"].as_str().unwrap().to_owned();
    assert_eq!(told[3], failed(&words));
    words
}

/// The texts are those of Engine 29.10.2, the first four kinds on both stores.
#[test]
fn a_build_that_fails_on_its_base_image_is_told_by_the_kind_of_a_pull() {
    let (missing, refused, network) =
        ("the registry has no image r/a:b. ", "the registry does not give out r/a:b. ", "Docker could not reach the registry for r/a:b, ");
    let (limit, registry) = ("so it did not give out r/a:b. ", "the registry answered the pull of r/a:b with an error of its own");
    let head = "unknown: failed to resolve reference \"r/a:b\": unexpected status from HEAD request to http://r/v2/a/manifests/b: ";
    for (text, words) in [
        ("failed to resolve reference \"r/a:b\": r/a:b: not found", missing),
        ("repository r/a not found: name unknown: x", missing),
        ("manifest for r/a:b not found: manifest unknown: x", missing),
        (
            "failed to resolve reference \"r/a:b\": pull access denied, repository does not exist or may require authorization: authorization failed: no basic auth credentials",
            refused,
        ),
        (&format!("{head}401 Unauthorized"), refused),
        ("error from registry: unauthorized: authentication required", refused),
        ("error from registry: requested access to the resource is denied", refused),
        ("unauthorized: dial tcp ", refused),
        ("pull access denied for r/a, repository does not exist or may require 'docker login': denied: x", refused),
        (
            "failed to resolve reference \"r/a:b\": failed to do request: Head \"https://r/v2/a/manifests/b\": dial tcp 192.0.2.1:1: connect: connection refused",
            network,
        ),
        ("Get \"https://r/v2/\": dial tcp: lookup r on 192.0.2.1:53: no such host", network),
        (&format!("{head}429 Too Many Requests"), limit),
        ("toomanyrequests: x", limit),
        (&format!("{head}500 Internal Server Error"), registry),
        ("received unexpected HTTP status: 500 Internal Server Error", registry),
        ("no matching manifest for linux/amd64 in the manifest list entries", "r/a:b has no version for this PC's platform"),
        ("unknown blob", "lists r/a:b but does not have all of its parts"),
        (
            "failed to copy: httpReadSeeker: failed open: could not fetch content descriptor sha256:0 (x) from remote: not found",
            "lists r/a:b but does not have all of its parts",
        ),
    ] {
        for step in ["FROM r/a:b", "from   r/a:b as x", "FROM --platform=linux/amd64 r/a:b AS x"] {
            let told = base(step, text);
            if step.contains("--platform") && text.starts_with("no matching") {
                assert_eq!(told, text);
            } else {
                assert!(told.starts_with("Tonarius: ") && told.contains(words), "{step}, {text}: {told}");
            }
        }
    }
    // A variable is told by what it held, where the engine says that.
    assert!(base("FROM $BASE", "manifest for r/a:b not found: manifest unknown: x").contains(missing));
    assert!(base("FROM r/${A}:b", "failed to resolve reference \"r/a:b\": r/a:b: not found").contains(missing));
    assert!(base("FROM $BASE", "unauthorized: x").contains("does not give out $BASE. "));
}

#[test]
fn what_is_no_failed_base_image_passes_through_a_build() {
    let not_found = "manifest for r/a:b not found: manifest unknown: x";
    let step = |line: &str| json!({"stream":format!("Step 1/2 : {line}")});
    let ran = "The command '/bin/sh -c curl r; echo dial tcp ' returned a non-zero code: 7";
    for records in [
        // The base image is there, and something else fails.
        vec![
            step("FROM r/a:b"),
            json!({"stream":" ---> 0123456789ab\n"}),
            step("COPY --from=r/x /a /a"),
            failed(&format!("invalid from flag value r/x: {not_found}")),
        ],
        vec![step("FROM r/a:b"), json!({"stream":" ---> 0123456789ab\n"}), failed(not_found)],
        vec![step("RUN x"), json!({"stream":"dial tcp \n"}), failed("dial tcp x")],
        // A command that prints a build of its own.
        vec![step("RUN x"), step("FROM r/a:b"), failed(ran)],
        // Not said by the engine to be of a kind.
        vec![step("FROM Bad//name"), failed("invalid reference format")],
        vec![step("FROM r/a:b"), failed("error from registry: something else")],
        vec![step("FROM r/a:b"), failed("unknown: nothing")],
        vec![step("FROM"), failed(not_found)],
        vec![failed(not_found)],
        vec![step("FROM r/a:b"), json!({"error":{"a":1}}), json!({"stream":"end"})],
    ] {
        assert_eq!(build(&records), records);
    }
}
