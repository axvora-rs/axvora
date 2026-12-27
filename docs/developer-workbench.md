# Developer Workbench

## Current baseline

AXVORA has one CLI and framework-aware building blocks. The workbench includes `doctor`, watched `dev` startup, verified CRUD resource generation, API route discovery, OpenAPI 3.1 export, TypeScript SDK generation from that export, loopback API requests with local history/replay/cURL export, and compile-verified request test drafts. `axvora deploy dockerfile` generates a reviewable multi-stage OCI Dockerfile and refuses to overwrite an existing path. `axvora deploy container` reuses that generator and, with `--build`, builds a tagged image only after validating that Docker is available; `axvora deploy compose` writes an application-plus-services Compose topology; `axvora deploy native` builds the release binary and can install it at a new path or print a JSON artifact manifest. Each target validates its full plan before writing a file or starting a build. `axvora add database --dry-run` validates and prints a content-free composition plan without changing files. `axvora add database` configures a database URL, attaches the database to the only enabled service (or `--service`), and enables the matching `<provider>-migrations` facade feature. Credential-bearing URLs must be supplied through an environment reference such as `${DATABASE_URL}`. Provider registration is added per provider in deterministic order. Repeating the same named AXVORA-managed database and URL is a no-op; a different URL for an existing name is refused. A matching pre-existing configuration requires the explicit `--adopt-existing` option. Database tables store a local provenance marker and content digest; the marker never contains the URL. `axvora remove database NAME` removes a verified managed instance and its single service reference. It refuses unmarked or modified configurations, developer-owned service references, and instances with multiple service references. Persistent database contents are never touched. `axvora add auth` generates a bearer API-key security layer and requires `AXVORA_API_KEY` at startup. Exact method/path grants come from the semicolon-separated `AXVORA_AUTH_ALLOWED_ROUTES` environment variable (for example, `GET /;POST /widgets`); an absent or empty value denies every route, and malformed entries fail startup. The generated policy maps the single configured key to one operator principal; JWT, OIDC, sessions, CSRF, tenant policies, and multi-principal authorization are not implemented. Runtime acceptance covers allowed and denied requests, configuration errors, startup without credentials, and explicitly confirmed removal. `--remove` now requires `--allow-public-routes`, because removing the deny-by-default layer can make every route public. Removal preserves pre-existing Cargo features and refuses to delete modified `src/security.rs` or edited auth wiring. `axvora add observability` enables AXVORA structured logging and inserts initialization into the supported `async main` shape; `axvora add observability --remove` removes only its exact generated line and Cargo features it added. Unsupported entry points and modified generated lines fail with manual-integration guidance. A generated-app acceptance verifies JSON log emission and HTTP availability; after confirmed removal, application-owned logging code remains while the AXVORA logger is disabled. Multi-file database, authentication, and observability changes use a private journal with authenticated metadata and keyed file fingerprints. `axvora recover` rolls back only resources that still match the recorded post-change fingerprint and refuses drift. The journal stores no configuration or source snapshots, database URLs, or credentials. Database-instance removal is a single-file atomic update and does not need a multi-file journal. Operations without a journal still use the composition lock and local rollback. Atomic per-file replacement and local recovery do not claim universal crash durability; an editor can still race with a file replacement. `axvora test` and `axvora build` reuse the bounded Cargo output path from `dev`; `build` supports package, binary, and release selection. With the optional `crypto-config` feature, `axvora crypto status` validates the configured `[crypto]` policy and an optional AXVORA crypto inventory file without loading key material, printing trust domains, or contacting a provider. Application startup and service lifecycle stay in `axvora-host`; the CLI composes existing Cargo, service-manifest, and database capabilities. The relevant code is under `apps/cli/src/`.

Repeated authentication or observability installation succeeds as a no-op only when its generated wiring and required facade feature still match the installed state. Drifted source or missing features fail without changing project files.

Database removal also refuses a managed service reference that has a developer comment attached to its TOML array entry. Detach that reference manually before removing the database so the comment remains under developer control.

After all instances of a provider have been removed, `axvora remove database-provider PROVIDER` removes an AXVORA-owned provider registration and its Cargo feature when AXVORA added them. The command preserves other providers and pre-existing features and is a no-op when the integration is already absent. It refuses to remove registrations without recorded AXVORA ownership or while database configuration still uses that provider.

For Git projects, composition plans capture the branch reference and resolved HEAD revision. Apply rechecks them before writes and before commit; interrupted recovery refuses a changed branch or HEAD and retains its journal until the original Git state is restored. This reads local Git metadata without invoking Git or accessing the network. A Git operation can still race between a recheck and an individual filesystem operation, just as an editor can.

`axvora dev` runs project tests, builds the selected application binary, starts it, checks `/health/ready`, watches source/configuration files, and rebuilds after changes. `--debounce-ms` coalesces rapid edits; repeat `--ignore PATH` to exclude relative path prefixes under the application root. The watcher skips common build/output directories by default and fails with the file path if modification-time inspection fails. Readiness polling detects an exited child immediately during startup and recovery. Failed builds leave the current process running so the developer can fix the error. `axvora resource scaffold NAME` generates in-memory CRUD handlers, validation, a service route manifest, and CRUD tests; it rolls back generated changes if verification fails. SQLite-backed scaffolding distinguishes missing migration directories from unsafe paths and propagates provider and filesystem errors. `axvora api routes` reads declared service routes. `axvora api openapi` exports an OpenAPI 3.1 document generated with Utoipa from the same declared route-contract source used by `axvora-host` (host `openapi` feature). The CLI manifest export uses application metadata (name/version from `axvora.toml` or `Cargo.toml`) and omits host runtime health routes; missing metadata may use the documented fallback, while unreadable or malformed TOML fails with the path and cause. Runtime `Axvora::openapi_document()` includes declared service routes plus host health probes. Operations without declared request/response contracts are marked `x-axvora-contract: incomplete` instead of inventing schemas. For workbench resources explicitly declared as `named-resource-v1` (five CRUD routes with matching path/method shape), the export includes Utoipa-generated request/response/parameter schemas. `axvora api sdk --output PATH` consumes that generated OpenAPI document and writes a small TypeScript client for declared `named-resource-v1` services only; it does not maintain a second schema engine. No OpenAPI endpoint or UI is exposed automatically. `axvora api request` uses a native Hyper client restricted to literal loopback IPs, bounds request/response sizes and timeouts, and saves only request metadata by default. `--save-request` explicitly persists the raw URL and body in the local private history; that choice may store credentials or personal data, and no secret-detection heuristic is claimed as a guarantee. Replay requires `--confirm`; use `--body-file` for request bodies that should not appear in process arguments.

`axvora api test-draft ID --path /accounts --expect-status 201 --fixture-file fixtures/account.json --expect-json-file fixtures/created-account.json --confirm` writes a test under `tests/`, then compiles and runs it against the generated app's in-process router. The command never copies the saved URL or request body. Route paths and explicitly supplied fixtures are copied into source, so review them for credentials and personal data first. These tests exercise request routing without starting provider or database lifecycle hooks.

## Selecting an application and reproducing a regression

Use `axvora dev --package billing --bin server` from the workspace root. Cargo metadata selects the root package or a single matching default member. Ambiguous choices fail before tests run. Tests and watching cover the invocation root, and the application runs in its package directory. Restart dev after renaming packages or binaries. A failed initial test or build now waits for an edit. Later failures keep the existing process alive. Invalid Cargo metadata at discovery still exits.

Use the request ID printed by `api request`. Supply the intended behavior independently. For a missing account, preview the exact source, then compile it even if the application still returns 500.

```sh
axvora api test-draft "$ID" --path /accounts/999 --expect-status 404 --name missing_account --dry-run
axvora api test-draft "$ID" --path /accounts/999 --expect-status 404 --name missing_account --compile-only --confirm
cargo test --locked --test api_request_missing_account
```

With dev running, the watcher also runs the new test. Fix the handler and wait for a successful restart. Without `--compile-only`, failed verification rolls back an unchanged draft. Preview output includes reviewed fixtures. Avoid redirecting it to public logs.

History retains at most 200 entries and 8 MiB. Writers lock a stable sibling file for up to three seconds before reading and replacing history. Keep that file in place while writers are active. To clear history, stop writers and delete `.axvora/api-history.json`. New Unix history files use mode 0600. A history write error can occur after an HTTP side effect, so check the application before retrying.

## Priorities

Scores are provisional engineering judgments using the weights in the workbench request. The workflow smoke below measures manual actions for one temporary project; it is not usage telemetry or a productivity study and does not establish typical time savings.

| Slice | Daily use | Time saved | Fit | Adoption | Low cost | Low risk | Weighted score | Evidence and decision |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| `doctor` readiness check | 5 | 4 | 5 | 4 | 5 | 5 | 4.60 | Existing CLI checks were separate; shipped as a read-only composition of existing validators. |
| Unified `dev` startup | 5 | 5 | 4 | 4 | 3 | 3 | 4.30 | Implemented with Cargo tests/build, watched rebuild, configurable debounce and ignore paths, readiness check, graceful stop, child cleanup, and recovery after compile errors. |
| API request workflow | 4 | 4 | 3 | 4 | 3 | 3 | 3.65 | Implemented for loopback requests, bounded response inspection, metadata-only history by default, confirmed replay, route discovery, schema-honest OpenAPI export, and explicit-fixture request test drafts. Runtime trace correlation remains open. |
| Database workbench | 4 | 4 | 4 | 3 | 3 | 4 | 3.75 | List, inspect, health, and migrations reuse the configured provider registry. Read-only schema and bounded row browsing reuse the SQLite provider API behind `--features sqlite`; other provider schemas and row browsing remain unavailable through current provider contracts. |

The scores reflect the requested weights: daily usefulness 25%, time saved 25%, architecture fit 15%, adoption 15%, implementation cost 10%, and security/reliability risk 10%. “Frequency” remains unknown until developer workflows are observed.

## Research and architecture decisions

- Keep Cargo as the build and test engine; `cargo check` and `cargo test` already provide compiler and test workflows. AXVORA should add framework context around them rather than reimplement compilation.
- Established command systems such as [Laravel Artisan](https://laravel.com/docs/12.x/artisan) show the value of one discoverable application CLI. [Quarkus Dev UI](https://quarkus.io/guides/dev-ui/) and [Dev Services](https://quarkus.io/guides/dev-services/) show the benefit of framework-aware local development, while also making clear that service startup has lifecycle and ownership costs.
- The implementation stays in the existing CLI and reuses the service manifest reader, Cargo, and host runtime. It adds no crate or runtime server; API requests use the existing Hyper dependency and are restricted to literal IP loopback.
- Generated applications expose `build_router()` so CLI-generated integration tests exercise the real composed routes in process, without invoking provider lifecycle hooks or connecting to configured databases.
- `axvora db schema NAME --json` is read-only. SQLite uses its schema inspector; PostgreSQL and MySQL read their catalogs through the enabled relational-provider feature. `axvora db rows NAME --table TABLE` reads a bounded page, resolves table and column identifiers from inspected schema before quoting them, caps `--limit` at 500 and `--offset` at 1,000,000. SQLite reports `NULL` and BLOB values without dumping unbounded data; relational providers return bounded text previews. A generated-app acceptance has exercised PostgreSQL schema and row reads against PostgreSQL 17, while the broader MySQL/MariaDB live-provider matrix remains unverified.
- `axvora dev` supervises one application binary at a time. It does not start provider services automatically. Readiness currently checks the standard `/health/ready` endpoint.

## Security and verification

`doctor` remains read-only. API requests reject non-loopback, TLS, and credential-bearing URLs and connect directly to the validated loopback socket without redirects or proxy configuration. History stores no response body and stores no URL or request body unless `--save-request` was specified. Explicitly saved values are raw; local file permissions reduce exposure but do not replace application authentication or guarantee secrecy.

CLI tests cover configuration diagnostics, generated project/resource compilation, CRUD behavior, route discovery, OpenAPI export, loopback request execution, target rejection, metadata-only request history, explicit replay confirmation, generated GET/POST tests with expected JSON assertions, and the `dev` startup/edit/compiler-failure/recovery/graceful-shutdown flow. Cross-repository checks are run without the aggregator's local Cargo patch configuration.

## Verification inventory · 2026-12-13

From outside the aggregator, use each absolute manifest path with Cargo 1.100.1. This avoids inherited [Cargo configuration](https://doc.rust-lang.org/cargo/reference/config.html#hierarchical-structure). Package selection uses [Cargo metadata format 1](https://doc.rust-lang.org/cargo/commands/cargo-metadata.html). Locked metadata covered 35 workspace members across 12 root manifests. Studio and nested tooling were outside this count. No release or registry compatibility claim follows from locked Git builds.

| Workspace | Default tests passed | All features passed | Notes |
|---|---:|---:|---|
| axvora | 66 | 74 | Baseline 66. Real startup error recovery, multi-package selection, dry run and an intentionally failing compiled test added to existing scenarios. |
| integration | 8 | 11 | Restored jobs Git source 4d7ff132 in Cargo.lock. Local sibling override moved to .cargo/config.toml.disabled. |
| runtime | 95 | 161 | Existing credential reference getter reused by feature-gated validation. Observability compiled. |
| crypto | 24 | 68 | Two additional OpenBao live tests ignored. Shared lease dispatch restored. SQLite, PostgreSQL, both together and envelope-age tested separately. No live PostgreSQL verification. |

Executed gate forms with `m` pointing to each Cargo.toml and `repo` to its repository. All four passed after corrections. All-feature test and strict Clippy results are separate from default counts.

```sh
cargo metadata --locked --format-version 1 --manifest-path "$m"
cargo fmt --manifest-path "$m" --all -- --check
cargo check --workspace --all-targets --locked --manifest-path "$m"
cargo clippy --workspace --all-targets --locked --manifest-path "$m" -- -D warnings
cargo test --workspace --locked --manifest-path "$m"
cargo test --workspace --doc --locked --manifest-path "$m"
cargo clippy --workspace --all-targets --all-features --locked --manifest-path "$m" -- -D warnings
cargo test --workspace --all-features --locked --manifest-path "$m"
cargo audit -f "$repo/Cargo.lock"
cargo deny --manifest-path "$m" check
```

The axvora and crypto locks now resolve p521 0.14.1 via hpke and age (`cargo tree --all-features --locked -i p521`). The earlier audit reported RUSTSEC-2026-0662. The AXVORA age fork removes the basic-toml path. Chrono remains covered by the time limited advisory exception in SECURITY.md. A separate local loopback run with 16 simultaneous CLI processes retained 16 distinct IDs and mode 0600.

### Real acceptance run

Apple M5 Max, macOS arm64, rustc 1.100.1, debug build, shared warm target directory, temporary app, loopback only. Single monotonic wall-clock run with 100 ms readiness sampling. Each command exited 0, including dev after SIGINT. HTTP status is independent of CLI exit status.

```sh
axvora new accept-demo --directory .
cd accept-demo
axvora resource scaffold accounts --dry-run
axvora resource scaffold accounts
# In src/resources/accounts.rs, insert as first arm of match repository.get(id)
# Ok(None) if id == 999 => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
AXVORA_LISTEN_ADDR=127.0.0.1:51553 axvora dev
# From the application directory in another terminal
axvora api routes --json
axvora api request get http://127.0.0.1:51553/accounts/999
axvora api history
axvora api test-draft 1797158373761128000-55923-0 --path /accounts/999 --expect-status 404 --compile-only --confirm
# Remove the injected arm after the failing assertion and wait for readiness
axvora api request get http://127.0.0.1:51553/accounts/999
cargo test --workspace --locked
```

Creation 37 ms, preview 7 ms, verified generation 2.249 s, startup to readiness 1.253 s. The first request returned 500 in a 13 ms CLI invocation. The draft compiled in 210 ms. The watcher reported actual 500 versus expected 404 and kept the process running. After repair, the test passed and readiness returned in 2.091 s. The second request returned 404. Final suite took 87 ms. Ten tool invocations and two source edits. The regression no longer requires manually restoring a rolled-back test. No paired speedup or tool-switch measurement. This run used in-memory CRUD and did not verify external provider readiness or runtime trace correlation.

### Architecture review

CLI service.rs went from 472 to 377 lines by moving manifest discovery to service/manifests.rs and atomic persistence to file_ops.rs. dev.rs went from 194 to 156 lines by sharing initial startup, restart and recovery. No new crates or public Rust API changes. The CLI flags are additive. Ambiguous virtual workspaces now require explicit selection. Remaining review targets include host configuration (621 lines), crypto key management (447), OpenBao transit (437), migration (426) and envelope (405). These were not comprehensively refactored.

## Remaining work

Next, connect the loopback request ID to opt-in runtime tracing and verify service attribution without storing raw payloads. Add explicit missing-instrumentation results before attempting database timelines. Remaining dev gaps include process-tree shutdown during Cargo execution and configurable restart policies.

The request-to-test slice now generates and runs in-process tests for generated projects. The developer supplies the route path, expected status, and reviewed JSON fixtures; the command does not infer expected outcomes from the recorded response status and does not copy saved request secrets. Generated apps created before this change need a `build_router()` test seam before using it. Runtime request-debugger correlation across middleware, service calls, and database queries is absent. Deterministic test data, snapshots, and slow-query tools remain unimplemented. Local provider and email services, external API mocks, webhook and auth testing, and contract validation remain unimplemented. TypeScript SDK generation exists only as `axvora api sdk` for explicitly declared `named-resource-v1` services and consumes the generated OpenAPI document; it is not a general SDK generator. Current API route discovery and OpenAPI export are based on declared route contracts (with Utoipa-generated schemas only where contracts declare them, e.g. `named-resource-v1`); they do not infer runtime handlers, authentication, or undeclared request/response schemas.

`axvora module validate --file axvora-module.toml` checks the versioned TOML metadata contract without Cargo resolution, builds, artifact loads, or code execution. Version 1 accepts only official embedded-module trust declarations. See [Module metadata v1](architecture/module-manifest-v1.md) for scope, capability, resource ownership, lifecycle, and versioning rules.
