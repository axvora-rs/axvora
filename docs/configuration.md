# Application configuration

The host is the composition root and owns the initial `axvora.toml` loader. It parses app metadata, service activation, and named database settings into one `ApplicationConfig` that can be applied to `AxvoraBuilder`.

```toml
[application]
name = "commerce"
environment = "development"

[services.notifications]
enabled = false

[services.users]
databases = ["users"]

[databases.users]
driver = "sqlite"
url = "${USERS_DB_URL}"
max_connections = 5
acquire_timeout_seconds = 10
tls_mode = "driver_default"

[remote_services.orders]
url = "${ORDERS_SERVICE_URL}"
token = "${ORDERS_SERVICE_TOKEN}"
timeout_seconds = 3
max_request_bytes = 262144
max_response_bytes = 1048576
max_in_flight = 32

[profiles.production.services.notifications]
enabled = true

[profiles.production.databases.users]
max_connections = 20
```

The profile named by `[application].environment` is deep-merged over the base settings. Tables merge recursively; arrays and scalar values replace their base value. Unset profile fields inherit the base value. Profiles may override services, databases, remote service endpoints, and crypto policy. The explicit `axvora config check --profile production` option selects another declared profile and reports an error if it does not exist.

Validate the file with `axvora config check` or `axvora config check --file path/to/axvora.toml`. The command reports application metadata and service/database/remote endpoint counts, never endpoint URLs, database URLs, or tokens. Missing environment references report the setting path and variable name. Environment values are read when parsing the selected profile, so each process receives a resolved immutable configuration snapshot. Endpoint tokens are redacted from settings debug output. Configuration checks, host parsing, and applications using `ApplicationConfig::parse_for_profile` share the same profile merge rules.

`axvora service scaffold <name>` creates `services/<name>/` with a workspace crate and a typed `service.toml`, adds the crate to `Cargo.toml`, and sets `[services.<name>].enabled = true` here. It creates a minimal `[application]` section if the file does not exist and preserves existing comments and settings.

Use `axvora service disable <name>` or `axvora service enable <name>` to change activation. The CLI validates the resulting enabled service graph and preserves service files and persistent data. It refuses to disable a service required by another enabled service.

`axvora service remove <name>` prints a plan without changing files. Add `--confirm` to apply it: the CLI removes the explicit workspace member and activation entry, then moves the whole service directory into `.axvora-removed-services/<name>`. This keeps service files and data recoverable. The operation refuses to break the enabled dependency graph; named database configuration is retained.

`axvora service extract <name> --output <path>` prints a plan by default. Add `--confirm` to copy a supported HTTP service into a new directory outside the workspace. The extractor preserves the embedded service and its migrations, writes a standalone launcher/configuration, and replaces configured database URLs with environment references such as `AXVORA_<SERVICE>_<DATABASE>_DATABASE_URL`. It rejects service-to-service dependencies, host capability requirements, custom Cargo dependencies/targets, and unsupported source layouts until their runtime adapters can be represented safely. It does not migrate database contents, change service activation, or route traffic; review and perform those steps manually. The generated manifest depends on the local AXVORA checkout until the public facade is published. See [ADR 0011](adr/0011-supported-service-extraction.md).

`[remote_services.<service-id>]` entries configure the HTTP service client when the application enables the `service-http` Cargo feature. `url` and `token` support `${ENV_VAR}` references; `token` must come from an environment or secret provider. The client rejects non-loopback plain HTTP, disables redirects, enforces each configured budget, and never retries calls automatically. See [typed service communication](architecture/service-communication.md).

Applications can parse and apply the same model through the public facade:

```rust,ignore
let config = axvora::ApplicationConfig::parse(&std::fs::read_to_string("axvora.toml")?)?;
let application = axvora::builder()
    .configuration(config)?
    .register_http(UsersService)
    .build()?;
```

Configured service names must match registered services. Services omitted from `[services.*]` remain enabled; an explicit `enabled = false` removes the service before dependency and route validation. Database names listed under a service must exist in `[databases.*]`; each becomes a required service dependency. Database definitions are registered at the host and opened only when an active service declares them.

Configuration profiles and explicit profile selection are implemented for the current typed fields. General command-line setting overrides, automatic environment-variable overlays beyond `${NAME}` references, secret-reference backends, reload, and a complete capability/deployment model are not implemented. Provider settings beyond database and configured HTTP service endpoints are not accepted yet.
