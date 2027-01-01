# B9. Host image selector to the environment channel and registry

Part of the [threat model](../threat-model.md), which has the assets, the
actors with the trust contract, and the list of all parts.

The host refuses every environment command before registry or engine access
in a keyless release. Release Settings also requires a supported local
Docker Desktop Linux engine on Windows x64. Creation uses the host image
selector. An interrupted creation can resume only with its recorded image
descriptor, verified again under the signing key and rollback floor. It
does not consult the channel first or substitute a new image. Settings
reports a failed authenticated update check without blocking attachment.
Neither that selector nor the installation path is exposed to guests or MCP.
Its signing key cannot sign an app update or Linux core. This boundary is
independent of B6's app-latest endpoint and precedes B8's engine checks.

| STRIDE | Threat | Status |
| --- | --- | --- |
| S, T, E | A registry, locator, or app signature substitutes image code | mitigated: bounded envelope, separate compiled Ed25519 key and signing domain, signature checked before claims, one exact repository/platform, schema and Tonarius floor. Pull and create by the signed platform manifest digest. Check the registry-qualified digest and OS/architecture on image inspect, and the engine's immutable image ID and requested reference before starting the container. Release builds with no authenticated baseline fail closed. The separate Linux core asset also binds purpose, exact app version, filename and target under B6. |
| T, R | Build output or an unrelated attestation reaches the signing key | mitigated: package-write build and OIDC provenance jobs have no signing key. The protected tag-only sign job runs no build code. It checks out the reviewed source SHA, reads the registry manifest/config, and checks verified SLSA provenance against the exact subject, repository, workflow, tag and commit before it signs, and that the security checks passed on that commit within a day ([supply chain](supply-chain.md)). Publish has contents write alone. |
| T | The package mirror or an upstream release host substitutes a dependency during the image build | mitigated: HTTPS, APT's Debian signature checks, and exact snapshot `InRelease` hashes verified for all suites before package installation. Each upstream archive and additional license download is checked against its pinned SHA-256 before use. The release attests a scan of the tested image to the same platform digest as its build provenance. |
| T, D | A stale publish, replay, interrupted update, or concurrent Tonarius process rolls back the image | mitigated: the publisher retains numbered releases independently of order. The pointer advances only to larger tags and compares the previous blob SHA. The whole baseline descriptor uses the same target-version claim checks as downloaded descriptors. Selecting it offline and accepting remote candidates both advance the private version and digest floor atomically under the registry lock and an exclusive private image floor lock. Concurrent creates and replacements pin the floor with shared locks. Equal version with a different digest and invalid state fail closed. |
| I | Image discovery discloses a token or account path | mitigated: fixed public endpoints, no request credentials, no account/project paths. The Docker guest makes no discovery request on the host's behalf. |
| D | The service withholds new descriptors or registry content | accepted: no hard expiry for offline use. The locator can be frozen or unavailable, and a new installation cannot infer the latest release number. The bundled floor/baseline bounds replay, and existing installations retain the last verified compatible descriptor. This does not make registry content available offline. |

Key theft remains a separate image supply-chain risk, including the risk of
an arbitrary accepted version preventing recovery on an affected host. The
receipt is not a defense against tampering by the same OS user who owns
Tonarius's files or an independent client that controls the entire Docker engine.
See the bootstrap and rotation procedure in
[Releasing](../../releasing.md#releasing-the-docker-environment-image).
