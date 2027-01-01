//! What a failed pull is told as. The engine's text quotes the registry and can
//! name paths and other images, so it is read here for the kind of failure and
//! goes no further. The codes and texts are those Engine 29.10.2 gave on both
//! image stores (docs/architecture/docker-proxy.md, "Failed pulls").
use serde_json::Value;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Missing,
    Incomplete,
    Refused,
    Limit,
    Platform,
    Registry,
    Network,
    Unknown,
}

impl Failure {
    /// `code` is the answer's status or, once the stream has begun, the code in
    /// its error record. It counts before the text, which can be the registry's.
    pub fn read(code: u64, text: &str, streaming: bool) -> Self {
        let has = |parts: &[&str]| parts.iter().any(|part| text.contains(part));
        match code {
            429 => return Self::Limit,
            401 => return Self::Refused,
            // The engine's own refusal of a name it keeps for itself.
            403 if has(&["is a reserved name"]) => return Self::Unknown,
            403 => return Self::Refused,
            404 if has(&["pull access denied"]) => return Self::Refused,
            404 if has(&["no matching manifest for"]) => return Self::Platform,
            404 if streaming => return Self::Incomplete,
            404 => return Self::Missing,
            _ => (),
        }
        // What follows this is the registry's, whatever it says.
        if text.starts_with("error from registry: ") {
            return Self::Registry;
        }
        // The graph store on an answer that is not a registry's, such as a page.
        if let Some(status @ (401 | 403 | 404 | 429)) =
            text.strip_prefix("error parsing HTTP ").and_then(|rest| rest.get(..3)).and_then(|status| status.parse().ok())
        {
            return Self::read(status, "", streaming);
        }
        // Every part has a space or is the whole text, so no image name is
        // taken for one.
        if has(&["429 Too Many Requests"]) || text.starts_with("toomanyrequests: ") {
            Self::Limit
        } else if has(&["401 Unauthorized", "403 Forbidden", "no basic auth credentials", "pull access denied"]) {
            Self::Refused
        } else if has(&["no matching manifest for"]) {
            Self::Platform
        } else if text == "unknown blob" {
            Self::Incomplete
        } else if has(&["unexpected status from ", "received unexpected HTTP status: ", "error parsing HTTP "]) {
            Self::Registry
        } else if has(&[
            "failed to do request: ",
            "dial tcp ",
            "dial tcp: ",
            "short read: ",
            "net/http: ",
            "(Client.Timeout exceeded ",
            "connection reset by peer",
        ]) || text.ends_with("EOF")
        {
            Self::Network
        } else {
            Self::Unknown
        }
    }

    /// The kind of a build's failed base image. The error record of a build has
    /// no code, so the text alone decides, and what it leaves open is `Unknown`.
    fn of_base(text: &str) -> Self {
        // Behind this can be a sign-in, a limit or a fault of the registry. Only
        // the registry's words tell, and only the usual ones are taken.
        if let Some(said) = text.strip_prefix("error from registry: ") {
            let sign_in = ["authentication required", "access to the resource is denied"].iter().any(|words| said.contains(words));
            return if sign_in { Self::Refused } else { Self::Unknown };
        }
        let form = |start: &str, middle: &str| text.strip_prefix(start).is_some_and(|rest| rest.contains(middle));
        if text.starts_with("unauthorized: ") {
            Self::Refused
        } else if form("manifest for ", " not found: manifest unknown")
            || form("repository ", " not found: name unknown")
            || text.starts_with("failed to resolve reference \"") && text.ends_with(": not found")
        {
            Self::Missing
        } else if text.contains("could not fetch content descriptor ") && text.ends_with(" from remote: not found") {
            Self::Incomplete
        } else {
            Self::read(0, text, false)
        }
    }

    /// `image` is the reference as the request gave it, already parsed, or as the
    /// Dockerfile did.
    pub fn tell(self, image: &str) -> String {
        let words = match self {
            Self::Missing => {
                format!(
                    "the registry has no image {image}. There is no such repository, or no such tag or digest in it. Check the spelling."
                )
            }
            Self::Incomplete => format!("the registry lists {image} but does not have all of its parts. Try another tag."),
            Self::Refused => format!(
                "the registry does not give out {image}. It wants a sign-in, or has no such repository, and Docker does not tell which. \
                 Check the name. A pull here sends no sign-in: pull a private image on This PC, and containers here can use it."
            ),
            Self::Limit => format!(
                "the registry's limit on pulls is reached, so it did not give out {image}. Wait before you try again, or pull it on This PC with a sign-in."
            ),
            Self::Platform => format!("{image} has no version for this PC's platform. Choose a tag that has one."),
            Self::Registry => format!("the registry answered the pull of {image} with an error of its own. Try again later."),
            Self::Network => format!(
                "Docker could not reach the registry for {image}, or lost the connection to it. Check the registry's name and This PC's network, then try again."
            ),
            Self::Unknown => format!(
                "the pull of {image} failed, and Tonarius cannot tell from Docker's answer what kind of failure it was. Try again, or pull it on This PC to see Docker's own message."
            ),
        };
        format!("Tonarius: {words}")
    }
}

/// Follows a classic build's stream for the step that fetches a base image.
#[derive(Default)]
pub struct Base {
    /// The image of the `FROM` that runs now, and whether it names a platform.
    step: Option<(String, bool)>,
}
impl Base {
    /// The words for a record that ends the build at its base image. Every other
    /// record stays as it is, and so does a failure of no known kind.
    pub fn read(&mut self, event: &Value) -> Option<String> {
        if let Some(said) = event["stream"].as_str() {
            // The engine ends the line of a step in a record of its own. Any
            // other output means that the base image is there.
            if !said.trim().is_empty() {
                self.step = from(said);
            }
        }
        let text = event["errorDetail"]["message"].as_str().or(event["error"].as_str())?;
        let (image, platform) = self.step.as_ref()?;
        // A command can print what looks like a step before it fails.
        if text.starts_with("The command '") {
            return None;
        }
        match Failure::of_base(text) {
            Failure::Unknown => None,
            // Its words are about this PC's platform.
            Failure::Platform if *platform => None,
            // The step shows a variable by its name, the engine what it holds.
            kind if image.contains('$') => Some(kind.tell(resolved(text).unwrap_or(image))),
            kind => Some(kind.tell(image)),
        }
    }
}
/// The image of `Step 1/2 : FROM [--platform=...] image [AS name]`.
fn from(step: &str) -> Option<(String, bool)> {
    let (_, line) = step.strip_prefix("Step ")?.split_once(" : ")?;
    let mut words = line.split_whitespace();
    if !words.next()?.eq_ignore_ascii_case("from") {
        return None;
    }
    let mut platform = false;
    let image = words.find(|word| {
        let flag = word.starts_with("--");
        platform |= flag;
        !flag
    })?;
    Some((image.to_owned(), platform))
}
/// The reference in the engine's own part of the text.
fn resolved(text: &str) -> Option<&str> {
    [
        ("failed to resolve reference \"", "\""),
        ("manifest for ", " not found: "),
        ("repository ", " not found: "),
        ("pull access denied for ", ", "),
    ]
    .iter()
    .find_map(|(start, end)| Some(text.split_once(start)?.1.split_once(end)?.0))
    .filter(|image| !image.is_empty() && image.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.:@/[]".contains(&b)))
}

#[test]
fn every_answer_seen_has_its_kind() {
    use Failure::*;
    let blob = "failed to copy: httpReadSeeker: failed open: ";
    let head = "unknown: failed to resolve reference \"r/a:b\": unexpected status from HEAD request to http://r/v2/a/manifests/b: ";
    for (kind, streaming, code, text) in [
        // The containerd store.
        (Missing, false, 404, "failed to resolve reference \"r/a:b\": r/a:b: not found".to_owned()),
        (Refused, false, 404, "pull access denied for r/a, repository does not exist or may require 'docker login'".into()),
        (Refused, false, 500, "failed to resolve reference \"r/a:b\": pull access denied, repository does not exist or may require authorization: authorization failed: no basic auth credentials".into()),
        (Refused, false, 401, "error from registry: dial tcp ".into()),
        (Refused, false, 403, "error from registry: requested access to the resource is denied".into()),
        (Refused, false, 500, format!("{head}401 Unauthorized")),
        (Limit, false, 429, "error from registry: not found".into()),
        (Limit, false, 500, format!("{head}429 Too Many Requests")),
        (Registry, false, 500, format!("{head}503 Service Unavailable")),
        (Platform, false, 404, "no matching manifest for linux/amd64/v4 in the manifest list entries: no match for platform in manifest: not found".into()),
        (Network, false, 500, "failed to resolve reference \"r/a:b\": failed to do request: Head \"https://r/v2/a/manifests/b\": EOF".into()),
        (Incomplete, true, 404, format!("{blob}could not fetch content descriptor sha256:0 (x) from remote: not found")),
        (Refused, true, 500, format!("{blob}authorization failed: no basic auth credentials")),
        (Limit, true, 429, "error from registry: You have reached your limit".into()),
        (Registry, true, 500, "error from registry: 429 Too Many Requests".into()),
        (Network, true, 500, "short read: expected 10240 bytes but got 100: unexpected EOF".into()),
        (Unknown, true, 412, "failed commit on ref \"manifest-sha256:0\": commit failed: failed precondition".into()),
        // The graph store.
        (Missing, false, 404, "repository r/a not found: name unknown: x".into()),
        (Missing, false, 404, "manifest for r/a:b not found: manifest unknown: x".into()),
        (Refused, false, 401, "unauthorized: authentication required".into()),
        (Limit, false, 429, "toomanyrequests: x".into()),
        (Limit, false, 500, "toomanyrequests: x".into()),
        (Missing, false, 500, "error parsing HTTP 404 response body: invalid character 'o' in literal null: \"nothing\"".into()),
        (Limit, false, 500, "error parsing HTTP 429 response body: x".into()),
        (Registry, false, 500, "error parsing HTTP 418 response body: x".into()),
        (Registry, false, 500, "received unexpected HTTP status: 500 Internal Server Error".into()),
        (Network, false, 500, "Get \"https://r/v2/\": dial tcp: lookup r on 192.0.2.1:53: no such host".into()),
        (Network, false, 500, "Get \"https://r/v2/\": context deadline exceeded (Client.Timeout exceeded while awaiting headers)".into()),
        (Network, false, 500, "Get \"https://r/v2/\": net/http: request canceled while waiting for connection".into()),
        (Refused, true, 404, "pull access denied for r/a, repository does not exist or may require 'docker login': denied: x".into()),
        (Platform, true, 500, "no matching manifest for linux/amd64 in the manifest list entries".into()),
        (Incomplete, true, 500, "unknown blob".into()),
        (Network, true, 500, "unexpected EOF".into()),
        (Unknown, true, 500, "manifest verification failed for digest sha256:0".into()),
        // Neither the engine's own refusal nor silence is the registry's.
        (Unknown, false, 403, "'scratch' is a reserved name".into()),
        (Unknown, false, 500, String::new()),
        (Unknown, true, 0, "open /srv/secret: no space left on device".into()),
        // Nor is an image's name.
        (Unknown, false, 500, "something about r/toomanyrequests/eof:EOF here".into()),
    ] {
        assert_eq!(Failure::read(code, &text, streaming), kind, "{code} {text}");
    }
}
