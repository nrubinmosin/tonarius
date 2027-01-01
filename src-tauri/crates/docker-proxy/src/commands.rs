//! Docker commands the policy has no route for. A refusal of one says which it
//! is and what does the job here. Every word of it is written here: nothing of
//! the request is repeated.
use crate::Error;

pub const SHARED_CACHE: &str = "The build cache is shared with This PC. Clear it there.";

pub fn words(command: &str, way: &str) -> String {
    format!("Tonarius: this environment does not allow {command}. {way}")
}
pub fn refused(command: &str, way: &str) -> Error {
    Error::Refusal(words(command, way))
}

/// The refusal of a request whose route belongs to a known command, `None` for
/// one the policy allows and for one nobody here knows.
pub fn refusal(method: &str, path: &str) -> Option<Error> {
    let parts = path.strip_prefix('/')?.split('/').collect::<Vec<_>>();
    let (command, way) = match (method, parts.as_slice()) {
        ("POST", ["commit"]) => ("docker commit", "Write the change into a Dockerfile and use docker build."),
        ("POST", ["images", _, .., "push"]) => ("docker push", "Write the image to a file with docker save, and push it from This PC."),
        ("POST", ["images", "prune"]) => ("docker image prune", "Remove images of this environment by name with docker image rm."),
        ("POST", ["build", "prune"]) => ("docker builder prune", SHARED_CACHE),
        ("GET", ["system", "df"]) => {
            ("docker system df", "It would count all of This PC. Use docker image ls and docker ps --size for the sizes.")
        }
        ("GET", ["images", _, .., "history"]) => ("docker history", "Use docker image inspect for the image's layers and settings."),
        ("GET", ["images", "search"]) => ("docker search", "Look for the image on the registry's own site."),
        ("POST", ["auth"]) => {
            ("docker login", "A pull here sends no sign-in. Pull a private image on This PC, and containers here can use it.")
        }
        ("GET", ["containers", _, "export"]) => ("docker export", "Copy the files out with docker cp."),
        ("PUT", ["containers", _, "archive"]) => {
            ("docker cp into a container", "Mount a folder of the project, or send the files through docker exec -i.")
        }
        ("POST", ["containers", _, "update"]) => ("docker update", "Create the container again with the new settings."),
        (_, ["swarm", ..]) => ("docker swarm", COMPOSE),
        (_, ["nodes", ..]) => ("docker node", COMPOSE),
        (_, ["services" | "tasks" | "distribution", ..]) => ("docker service or docker stack", COMPOSE),
        (_, ["secrets", ..]) => ("docker secret", COMPOSE),
        (_, ["configs", ..]) => ("docker config", COMPOSE),
        (_, ["plugins", ..]) => ("docker plugin", "A plugin would work for all of This PC's Docker."),
        _ => return None,
    };
    Some(refused(command, way))
}
const COMPOSE: &str = "Run several containers together with docker compose.";

#[test]
fn only_known_commands_are_named() {
    for (method, path) in [
        ("GET", "/commit"),
        ("POST", "/commit/x"),
        ("POST", "/images/push"),
        ("GET", "/images/history/json"),
        ("GET", "/images/prune/json"),
        ("DELETE", "/images/prune"),
        ("POST", "/containers/prune"),
        ("GET", "/containers/export/json"),
        ("GET", "/containers/x/archive"),
        ("GET", "/containers/x/checkpoints"),
        ("POST", "/build"),
        ("GET", "/info"),
        ("POST", "/anything"),
        ("GET", "/"),
        ("GET", ""),
    ] {
        assert!(refusal(method, path).is_none(), "{method} {path}");
    }
}
