# Architecture Delta: change-toolchain-rust-1-100
<!-- BASE: 76aa28672f513af0859f16afae69e383fb88c6c8 -->

<!-- DELTA:CHANGED -->
## Components

- exaudfclient (crates/exaudfclient/): process entry point; validates argv, installs the stderr tracing subscriber with a reloadable level filter, runs the runtime, and ends with `std::process::exit` | owns: process exit code, tracing filter handle | depends on: exa-udf-runtime
- exa-udf-runtime (crates/exa-udf-runtime/): host runtime; drives one UDF session through handshake, `%udf_object` resolution, `.so` load, output-shape and annotated-schema checks, scalar/set or single-call dispatch, cleanup hook, and the final message | owns: loaded UDF handle, emit buffer, input row set, connect-back Tokio runtime | depends on: exa-zmq-protocol, exa-proto, exasol-udf-sdk, exarrow-rs
- exa-zmq-protocol (crates/exa-zmq-protocol/): typed protocol state machine (`Protocol` maps each `ExascriptResponse` to a `HostEvent` and `HostAction`), the ZMQ REQ transport, and the proto-to-`ExaType` column mapping | owns: protocol phase, `UdfMeta`, `ConnInfo` | depends on: exa-proto, exasol-udf-sdk
- exa-proto (crates/exa-proto/): prost-generated bindings for the vendored `zmqcontainer.proto`, compiled with a vendored `protoc` | owns: wire message types | depends on: none
- exasol-udf-sdk (crates/exasol-udf-sdk/): public SDK; `UdfRun` and `UdfContext` traits, `Value`, `ExaType`, `ColumnInfo`, `ExaConnection`, the ABI vtable and fingerprint, the `udf_log!` macro, and an optional Arrow `RecordBatch` emit path | owns: ABI version, SDK fingerprint | depends on: none
- exasol-udf-macros (crates/exasol-udf-macros/): public proc macro `#[exasol_udf]`; generates the `__exa_udf_entry_<NAME>` symbol and vtable, wraps calls in `catch_unwind`, and embeds annotated schemas and the output shape | owns: generated vtable code | depends on: exasol-udf-sdk
- cargo-exasol-udf (crates/cargo-exasol-udf/): public cargo subcommand with `new`, `build`, and `validate`; `validate` checks entry points, ABI version, fingerprint, glibc symbol floor, and dynamic dependencies against the SLC library surface | owns: glibc floor and library surface lists | depends on: exasol-udf-sdk
- SLC image (Dockerfile): builds `exaudfclient` in `rust:<version>-trixie` at the `rust-toolchain.toml` channel, stages a shell-less runtime tree from `debian:trixie-slim`, and exports `lc-rs.tar.gz` from a `scratch` stage | owns: container tarball, bundled license files | depends on: exaudfclient
- install script (scripts/install.sh): builds the SLC, places it in BucketFS over HTTP or into an Exasol Personal deployment, and merges the `RUST` entry into `SCRIPT_LANGUAGES` with `ALTER SYSTEM` | owns: none | depends on: SLC image, exapump, BucketFS
- it (crates/it/): integration-test harness behind the `integration` feature; starts `exasol/docker-db`, uploads the SLC and UDF artifacts to BucketFS, registers `RUST`, and runs SQL | owns: test container lifecycle | depends on: exarrow-rs, testcontainers
- test-udfs (test-udfs/): fixture UDF cdylib crates loaded by runtime and integration tests | owns: none | depends on: exasol-udf-sdk, exasol-udf-macros
- exa-mock-db (crates/exa-mock-db/): dev-only mock engine; a ZMQ REP peer that drives a UDF client through handshake and run cycles with pre-encoded input and counts `MT_EMIT` frames | owns: mock session state | depends on: exa-proto, bench-schema
- benches (benches/): benchmark suite; `bench-schema` holds the shared column schema, `bench-udfs` the benchmark UDF cdylib, and `udf-bench` the Tier 2 `run` and `compare` driver against a live database | owns: benchmark result JSON | depends on: exasol-udf-sdk, exasol-udf-macros, it, exarrow-rs
<!-- /DELTA:CHANGED -->

<!-- DELTA:CHANGED -->
## Constraints

- The Rust toolchain is pinned in `rust-toolchain.toml`, the single source of the version, and the `rust:<version>-trixie` builder image in the `Dockerfile` and the CI toolchain must equal that channel, because the SDK fingerprint embeds the rustc version.
- The build is pure Cargo with no Bazel; `exa-proto` generates bindings at build time with a vendored `protoc`, so no system `protoc` is needed.
- `arrow` stays pinned to the version `exarrow-rs` uses, because the runtime downcasts exarrow-rs result batches with its own `arrow` types. The `.so` boundary does not depend on it: batches cross through the Arrow C Data Interface.
- `main()` of `exaudfclient` ends with `std::process::exit`, because a normal return joins the connect-back Tokio threads, delays exit by about 10 seconds, and the DB watchdog then sends SIGABRT.
- The `.so` boundary carries the `repr(C)` vtable, C strings, SDK types (`Value` rows, `ColumnInfo`, `ConnectionObject`, `UdfError`), Rust trait objects (`&mut dyn UdfContext`, `Box<dyn ExaConnection>`), and Arrow C Data Interface structs. Protobuf and Rust Arrow types never cross it. Because Rust types cross, the SDK fingerprint pins the rustc version.
- An `abi_version` or fingerprint mismatch at load produces an error instead of undefined behavior; `catch_unwind` in the generated shims turns a UDF panic into return code 2.
- `EMIT_BUFFER_LIMIT_BYTES` is 4,000,000 bytes, a flush target that matches the reference C++ SLC; a single row larger than the target is still sent as one `MT_EMIT`.
- Every emitted row carries the row number of its input row.
- The ZMQ transport polls with a 1 s receive/send timeout and retries `EAGAIN` up to a 120 s total wait per message.
- Connect-back runs on one process-wide `current_thread` Tokio runtime and never enters the ZMQ loop.
- Connect-back uses the native Exasol protocol, not WebSocket, so the DB-side session deregisters in under 1 s on disconnect.
- The SLC image has no shell, package manager, or coreutils; a UDF `.so` may link dynamically only against the staged library surface and the glibc floor listed in `crates/cargo-exasol-udf/`.
- The SLC supports x86_64 and aarch64 glibc targets.
- Only the precompiled `.so` path (Option A) is supported; a script without `%udf_object` closes with an unsupported error.
<!-- /DELTA:CHANGED -->

<!-- DELTA:CHANGED -->
## External Dependencies

- Exasol DB (ZMQ REP peer): starts `exaudfclient` and drives the full protocol, sending input batches and receiving output | failure impact: no UDF can run
- exarrow-rs (crates.io): Arrow ADBC driver the host runtime uses to implement `ExaConnection`; UDFs never link it | failure impact: `ctx.connect_back()` returns an error and UDFs that use connect-back fail at runtime
- BucketFS: stores the SLC tarball and the precompiled UDF `.so` files | failure impact: the SLC cannot be registered and Option A UDFs cannot be loaded
- libzmq (via the `zmq` crate): ZeroMQ transport for the control channel | failure impact: the client cannot connect to the DB
- exapump CLI: runs the SQL that reads and writes `SCRIPT_LANGUAGES` in `scripts/install.sh` | failure impact: the install script cannot register the language
- Docker images `rust:<version>-trixie` and `debian:trixie-slim`: builder and runtime staging bases of the SLC image | failure impact: the SLC image cannot be built
- Docker image `exasol/docker-db`: live database for integration tests and the benchmark driver | failure impact: integration tests and Tier 2 benchmarks cannot run
- cargo-about and the GCC runtime-exception fetch (network): generate the third-party license bundle in the default build path | failure impact: the default SLC build in `scripts/install.sh` fails
<!-- /DELTA:CHANGED -->
