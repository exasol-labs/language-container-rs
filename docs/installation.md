[language-container-rs](../README.md) › [docs](index.md) › Installation

# Installing the language container

There are three ways to get the `RUST` script language registered in an Exasol database:

| Path | When to use |
|------|-------------|
| [Automated](#automated-install-scriptsinstallsh) | `exapump` has direct network access to both BucketFS and the DB SQL port (e.g. a local Docker-db). One command does everything. |
| [Exasol Personal](#exasol-personal-install) | An Exasol Personal deployment. It publishes no BucketFS endpoint at all, so the container is placed in the BucketFS directory the engine reconciles from the filesystem instead of being uploaded. |
| [Manual](#manual-install) | No `exapump`/BucketFS network access — e.g. Exasol SaaS, or any hosted platform that only exposes a BucketFS upload UI or REST API. Every step is a `curl`/SQL command or a UI action, no Docker or Rust toolchain required. |

## Release assets

Each release publishes two SLC tarballs on the [GitHub Releases](https://github.com/exasol-labs/language-container-rs/releases) page:

| Asset | Architecture |
|-------|--------------|
| `lc-rust-<version>.tar.gz` | x86_64 (the unsuffixed name is the x86_64 build) |
| `lc-rust-<version>-aarch64.tar.gz` | aarch64 |

## Platform support matrix

Pick a row by where the target database runs, then follow that row's install path.

| Platform | Release tarball | Install path | UDF build target |
|----------|------------------|---------------|-------------------|
| Docker-db (local, x86_64) | `lc-rust-<version>.tar.gz` | [Automated](#automated-install-scriptsinstallsh) | `cargo exasol-udf build` (glibc cdylib, host default `x86_64-unknown-linux-gnu`) |
| Exasol SaaS (x86_64 backend) | `lc-rust-<version>.tar.gz` | [Manual](#manual-install) | `cargo exasol-udf build` on an x86_64 host (glibc cdylib), or `--target x86_64-unknown-linux-gnu` |
| Exasol Personal (Apple Silicon, aarch64) | `lc-rust-<version>-aarch64.tar.gz` | [Exasol Personal](#exasol-personal-install) | `cargo exasol-udf build` on/in a Linux aarch64 host (glibc cdylib, host default `aarch64-unknown-linux-gnu`); a macOS host cannot emit a Linux `.so` natively |

The UDF `.so`'s architecture must match the SLC's. Build on a host of the same architecture as the target database, or cross the gap with `--target` (see [Writing a Rust UDF §13](writing-a-udf.md#13-build-and-deploy)).

## Automated install (`scripts/install.sh`)

`scripts/install.sh` builds the Docker image, exports the container filesystem, uploads it to BucketFS, and registers the `RUST` script language — all in one command:

```bash
scripts/install.sh \
  --host localhost \
  --password exasol \
  --bfs-password <write-password>
```

The BucketFS write password for the Docker image can be read with:

```bash
docker exec exasol-db bash -c \
  "xmllint --xpath '//BucketFSService[@id=\"bfsdefault\"]/Bucket[@id=\"default\"]/WritePasswd/text()' \
  /exa/etc/EXAConf"
```

Full option reference: `scripts/install.sh --help`

The install reads the current `SCRIPT_LANGUAGES` value, adds the `RUST` entry
beside the entries already registered, and persists the result with `ALTER
SYSTEM`. The account passed to `--user`/`--password` therefore needs `SELECT` on
`EXA_PARAMETERS` and the privilege to run `ALTER SYSTEM`; if the read fails the
install aborts without registering rather than replacing the parameter.

## Exasol Personal install

Exasol Personal publishes only a SQL port from its VM, on a host that
defaults to `127.0.0.1` (`connection.host` in `deployment.json`) at a
port assigned per deployment (`connection.dbPort`, defaulting to `8563`
when absent) — there is no BucketFS HTTP endpoint to
upload to, so the [automated path](#automated-install-scriptsinstallsh)
dead-ends at its upload step. Personal's engine reconciles BucketFS from the
filesystem instead: extracting the container into the deployment's
`<service>/<bucket>/<slc-name>/` BucketFS directory creates a real bucket within
about a second, visible to UDFs at `/buckets/<service>/<bucket>/<slc-name>/`.

Two mechanisms reach that directory, chosen by the deployment directory itself.
A `deployment.json` carrying `connection.sshPort` plus a readable
`local/node_access.pem` selects the SSH mechanism, which copies the container
into the VM's `/var/lib/exa/bucketfs/`; otherwise the container is extracted
into the host directory the deployment's own BucketFS mapping
(`local/runtime/vm-shared/exa/bucketfs.conf`) serves. Placement is the only step
that differs: every option below, and the registration, is the same on both.

`scripts/install.sh` switches to this transport when you pass `--deployment`:

```bash
scripts/install.sh --deployment my-db
```

It builds the container for the host architecture (on Apple Silicon: an aarch64
SLC), or reuses a prebuilt tarball when `SLC_TARBALL` is set:

```bash
SLC_TARBALL=/path/to/lc-rs.tar.gz \
  scripts/install.sh --deployment my-db
```

The `--deployment` path needs `jq`, `exapump`, either `ssh`/`scp` (SSH
mechanism) or `tar` (shared-directory mechanism), and Docker unless
`SLC_TARBALL` is set; it resolves the SQL host, port, user, and DB password
from the deployment descriptor, registers with `ALTER SYSTEM`, and needs no
BucketFS password. The host defaults to `127.0.0.1`, overridden by the
deployment's `connection.host` and then by `--host`. The port resolves from
`connection.dbPort` (defaulting to `8563` when absent), overridden by
`--port`. The user resolves from `connection.username` (defaulting to
`sys`), overridden by `--user`. The DB password is read from the
deployment's `secrets.json` `.dbPassword`, overridden by `--password` when
you want a different one. A host running several local deployments serves
each on its own port, so it is the deployment's descriptor — not a fixed
value — that decides which database receives the registration. Full option
reference: `scripts/install.sh --help`.

> **Building UDFs for Personal:** the UDF `.so` itself must be built on — or
> inside — a Linux environment matching the deployment's architecture (an aarch64
> Linux host or container for an Apple Silicon Personal). A macOS host cannot emit
> a Linux `.so` natively: there is no Linux cross-linker or sysroot, so neither a
> native `cargo` build nor `cargo exasol-udf build` produces a loadable artifact
> there. Build in the same Linux aarch64 environment the SLC uses.

> **Deploying a UDF `.so` on Personal:** Personal has no BucketFS HTTP endpoint,
> so `writing-a-udf.md` §13's "upload via the HTTP API" step does not apply. Copy
> the built `.so` into the deployment's BucketFS directory by the mechanism the
> install uses — the `udf/` prefix maps to `/buckets/<service>/<bucket>/udf/`. On
> a fresh deployment the bucket holds only the SLC dir, so create `udf/` first.
>
> Shared host directory — no SSH inputs published, and no tool beyond `cp`:
>
> The path below is the usual one; the authoritative host directory for a given
> `<service>`/`<bucket>` is the one the deployment's own
> `local/runtime/vm-shared/exa/bucketfs.conf` names, which is where
> `scripts/install.sh` reads it from.
>
> ```bash
> bucket=~/.exasol/personal/deployments/<name>/local/runtime/vm-shared/exa/bucketfs/bfsdefault/default
> mkdir -p "$bucket/udf" && cp libmy_udf.so "$bucket/udf/"
> ```
>
> Over SSH — `connection.sshPort` and `local/node_access.pem` published:
>
> ```bash
> # sshPort is reassigned on every `exasol start`; read it fresh each time.
> ssh_port="$(jq -r '.connection.sshPort' \
>   ~/.exasol/personal/deployments/<name>/deployment.json)"
> # Without the mkdir, scp dead-ends with an opaque `dest open ".../udf/": Failure`.
> ssh -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null \
>   -i ~/.exasol/personal/deployments/<name>/local/node_access.pem -p "$ssh_port" \
>   root@127.0.0.1 'mkdir -p /var/lib/exa/bucketfs/bfsdefault/default/udf'
> scp -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null \
>   -i ~/.exasol/personal/deployments/<name>/local/node_access.pem -P "$ssh_port" \
>   libmy_udf.so root@127.0.0.1:/var/lib/exa/bucketfs/bfsdefault/default/udf/
> ```
>
> The `.so` is then visible to `CREATE SCRIPT` at
> `/buckets/bfsdefault/default/udf/libmy_udf.so`.

| Step | What it does, and why |
|------|-----------------------|
| Read the connection details | Takes `connection.host`, `connection.username`, `connection.dbPort`, and — on the SSH mechanism — `connection.sshPort` and the node key from `~/.exasol/personal/deployments/<name>/` on **every** run. `exasol start` reassigns the SSH port, so a remembered one is wrong after the first restart. A descriptor with no `connection.dbPort` is malformed and produces a warning naming the fallback port (`8563`) it registers over instead. |
| Place the container | SSH mechanism: `scp` over the SSH port, then extract into `/var/lib/exa/bucketfs/<service>/<bucket>/<slc-name>/` in the VM. Shared-directory mechanism: extract into the host directory the deployment's BucketFS mapping serves, printing it first and replacing `<slc-name>/` alone, so your own `udf/` artifacts in the same bucket survive. A `--bfs-service`/`--bucket` pair that mapping does not serve fails instead of writing a directory the engine never reconciles. Both confirm `exaudf/exaudfclient` landed executable. |
| Register | `ALTER SYSTEM SET SCRIPT_LANGUAGES` over the resolved SQL port (`connection.dbPort`, default `8563`), so the registration survives a restart. The resolved `host:port` is printed before the `ALTER` runs. The current value is read first and the `RUST` entry appended to it, so entries added by `exasol slc install` are preserved. |

Re-running after `exasol stop && exasol start` is the supported way to recover:
it picks up the reassigned SSH port and replaces its own `RUST` entry without
disturbing the others.

### Exasol Personal on a cloud backend

The steps above cover a **local** Personal deployment (a VM on this machine).
Personal can also run on a cloud backend (`aws`/`azure`/`exoscale`/`stackit`):
that VM reaches the DB over the network and exposes the ordinary BucketFS HTTP
endpoint, so the local transport above does not apply to it — it uses the same
HTTP upload-and-register path as the [automated install](#automated-install-scriptsinstallsh).

`scripts/install.sh --deployment` handles both cases from the same flag: it
reads `deployment.json`'s `.backend` field in
`~/.exasol/personal/deployments/<name>/` and picks the transport at runtime —
`"local"` keeps the local path above unchanged; any other value resolves the DB
host, port, and user from `deployment.json`'s `.connection` object and the DB
password from the sibling `secrets.json`'s `.dbPassword`, then uploads over
HTTP exactly as the automated path does.

Because cloud Personal provisions no BucketFS password, `--bfs-password` is
**required** for a cloud deployment (unlike the local path, which needs none):

```bash
scripts/install.sh --deployment my-cloud-db --bfs-password <bfs-write-password>
```

`--host`, `--port`, `--user`, and `--password` still work as explicit
overrides of the descriptor-derived values. The cloud path registers with
`ALTER SYSTEM SET SCRIPT_LANGUAGES` after merging into the current value,
identically to the local path. Full option reference:
`scripts/install.sh --help`.

## Manual install

Use this path when `exapump` can't reach BucketFS or the DB directly. Every step below
is a plain `curl`/SQL command (or a UI action), so it works from any machine with
network access to the platform's API — no Docker, no Rust toolchain.

### Step 1 — Download the prebuilt release tarball

Every version-bumped merge to `main` publishes a [GitHub Release](https://github.com/exasol-labs/language-container-rs/releases)
with two SLC tarballs (see [Release assets](#release-assets)). Download the one that
matches the CPU architecture of your Exasol host:

```bash
# x86_64
curl -fsSL -o rustslc.tar.gz \
  https://github.com/exasol-labs/language-container-rs/releases/download/v<VERSION>/lc-rust-<VERSION>.tar.gz

# aarch64
curl -fsSL -o rustslc.tar.gz \
  https://github.com/exasol-labs/language-container-rs/releases/download/v<VERSION>/lc-rust-<VERSION>-aarch64.tar.gz
```

**Pick the version your UDFs were built with.** `<VERSION>` must equal the
`exasol-udf-sdk` version that the UDF `.so` was built against, which the UDF's
`Cargo.toml` pins. The newest release is not always the right one. The SLC checks an
ABI fingerprint (SDK version plus `rustc` version) when it loads a `.so`, and a
mismatch fails every call:

```text
F-UDF-CL-RUST-9001: Fingerprint mismatch: expected 0.32.0:rustc_1.100.1__…, found 0.33.0:rustc_1.100.1__…
```

`expected` is the installed SLC and `found` is the `.so`. Install the SLC version that
`found` names, or rebuild the UDF against the installed one. To list the releases, run
`gh release list --repo exasol-labs/language-container-rs`.

**Naming — this is the one thing that must stay consistent for the rest of the guide:**
the filename must remain `rustslc.tar.gz`. This name (minus `.tar.gz`) is embedded
verbatim in the BucketFS upload destination, the directory BucketFS auto-extracts it
to, and the `SCRIPT_LANGUAGES` string in step 4. If you need several SLC versions
installed side by side, pick a different name for the `-o` flag above and swap
`rustslc` for it everywhere below — otherwise just use `rustslc` as-is.

### Step 2 — Upload `rustslc.tar.gz` to BucketFS

Pick whichever channel is available on your platform. In all three, upload straight to
the bucket root as `rustslc.tar.gz` — no subfolder needed, which keeps the destination
path (and the path embedded in `SCRIPT_LANGUAGES` in step 4) as short as possible.

#### a) BucketFS upload UI

Any platform that provides a BucketFS file browser (e.g. Exasol SaaS's "Files" tab):
drop `rustslc.tar.gz` at the bucket root. BucketFS auto-extracts recognized archives on
upload regardless of which channel does the uploading, so there's no explicit "extract"
step — right after upload you should see `rustslc.tar.gz` appear in the browser.

The BucketFS service/bucket names differ per platform — the SaaS ones are given in 2c
below; for any other platform confirm the names via its UI or docs before step 4.

#### b) Raw HTTP PUT

For an on-prem/Docker BucketFS that's reachable over the network, but without
`exapump` installed:

```bash
curl -X PUT -T rustslc.tar.gz -u w:<BFS_WRITE_PASSWORD> \
  http://<HOST>:2580/bfsdefault/default/rustslc.tar.gz
```

BucketFS endpoints are addressed as `/<service>/<bucket>/<path>` — `bfsdefault/default`
is the on-prem/Docker default; swap it for whatever service/bucket your platform uses.
Use `https://` and port `2581` (add `--insecure` for the self-signed Docker-db cert) if
the BucketFS service requires TLS. `w` is the fixed BucketFS write-username; the
password is the bucket's write password (for a local Docker-db, read it with the
`xmllint`/`EXAConf` snippet in the [automated install](#automated-install-scriptsinstallsh) section above).
`-u` sends the same Basic-Auth credential as embedding it in the URL, but avoids putting credentials in the URL (so they don’t end up in URL-logging proxies/access logs).
To keep the password out of shell history and `ps` output, pass only the username (`-u w`) and let `curl` prompt for the password.

#### c) Exasol SaaS REST API

SaaS doesn't expose the raw BucketFS ports at all, so on SaaS this is the only path
that isn't the UI. A couple of SaaS-specific things to know first:

- The BucketFS service/bucket on SaaS is always `uploads/default` (**not**
  `bfsdefault/default`, which is the on-prem/Docker default).
- Auth is `Authorization: Bearer <PAT>` — a SaaS personal access token.
- The API needs your SaaS `accountID` and the target `databaseID` as inputs — there is
  **no** API endpoint to list or discover them (the SaaS OpenAPI spec at
  `https://cloud.exasol.com/openapi.json` has no bare `/accounts` listing route;
  `accountId` only ever appears as a required path parameter). Get both from the SaaS
  web console before starting this step. Once you have `accountID`, you can confirm
  `databaseID` by listing databases in that account and matching by name:
  ```bash
  curl -H "Authorization: Bearer <PAT>" \
    https://cloud.exasol.com/api/v1/accounts/<accountID>/databases
  ```
  Use `cloud-staging.exasol.com` instead of `cloud.exasol.com` if you're on the staging
  environment.

Upload is a two-step presigned-URL dance (root key, so no `/`-encoding to worry about):

```bash
curl -X POST -H "Authorization: Bearer <PAT>" \
  "https://cloud.exasol.com/api/v1/accounts/<accountID>/databases/<databaseID>/files/rustslc.tar.gz"
# → {"url": "<presigned PUT URL>"}

curl -X PUT --upload-file rustslc.tar.gz "<presigned PUT URL>"
```

The presigned URL expires in ~600s and is signed for `host` only — don't add extra
headers, and run both commands back-to-back.

### Step 3 — Confirm the tarball is uploaded

List the bucket through whichever channel you used in step 2 (UI file browser,
`GET .../files`, or `exapump bucketfs ls` if you have it) and confirm `rustslc.tar.gz`
is present — that's the full confirmation available at this stage, on every platform.

BucketFS extracts the archive internally so the language container can load it, but
that extracted content is for the container's own use, not a browsable part of the
bucket listing — so `rustslc.tar.gz` being present is the green light to continue. The
definitive end-to-end confirmation comes from step 4 (the language registers without
error) and from actually writing and running a UDF (see
[Writing a Rust UDF](writing-a-udf.md)).

### Step 4 — Register the language via SQL

First check whether `SCRIPT_LANGUAGES` already has a value — a real cluster likely
already has `PYTHON3`/`JAVA`/`R` registered, and the `ALTER ... SET` below **replaces**
the whole value, so the new `RUST` entry must be appended to whatever is already there,
not used to overwrite it:

```sql
SELECT * FROM EXA_PARAMETERS WHERE PARAMETER_NAME = 'SCRIPT_LANGUAGES';
```

Build the registration string from the BucketFS service/bucket used in step 2
(on-prem/Docker: `bfsdefault/default`; Exasol SaaS: `uploads/default`) plus the
`rustslc` name fixed in step 1, and append it to the existing value:

> This guide uploads to the bucket root, so `rustslc` is the whole path. If your
> platform's upload UI forces a destination folder, or you choose to mirror
> `scripts/install.sh`'s own layout (which uploads under `slc/<name>` — see
> `BFS_PATH` in the script), prefix that folder onto `rustslc` in *both* URIs below,
> e.g. `slc/rustslc` instead of `rustslc`.

Register the language with `ALTER SYSTEM`. It applies to every session and needs the
`ALTER SYSTEM` privilege:

```sql
ALTER SYSTEM SET SCRIPT_LANGUAGES='<existing value, if any> RUST=localzmq+protobuf:///<bfs-service>/<bucket>/rustslc?lang=rust#buckets/<bfs-service>/<bucket>/rustslc/exaudf/exaudfclient';
```

> **Use `ALTER SESSION` only for a quick test.** `ALTER SESSION SET SCRIPT_LANGUAGES`
> changes only your own session. A Rust UDF, including one that a virtual schema adapter
> runs, uses the language list of the session that calls it. So every other user, and
> every later session of yours, fails with
> `SCRIPT_LANGUAGES - no definition found for language: RUST`. Use it only to try an
> SLC before you register it system-wide:
>
> ```sql
> ALTER SESSION SET SCRIPT_LANGUAGES='<existing value, if any> RUST=localzmq+protobuf:///<bfs-service>/<bucket>/rustslc?lang=rust#buckets/<bfs-service>/<bucket>/rustslc/exaudf/exaudfclient';
> ```

## Troubleshooting

### `22002 VM crashed`

`22002 VM crashed` almost always means the engine could not execute the UDF client — not a bug in the UDF's Rust code. Check the `SCRIPT_LANGUAGES` registration first.

Fix: confirm the `#` fragment in the `RUST=...` entry points at the `exaudfclient` **executable**, not its containing directory, and has **no leading slash**:

```
# correct
...#buckets/bfsdefault/default/rustslc/exaudf/exaudfclient

# wrong: points at the directory, not the executable
...#buckets/bfsdefault/default/rustslc/exaudf/

# wrong: leading slash
...#/buckets/bfsdefault/default/rustslc/exaudf/exaudfclient
```

Re-run the `ALTER SYSTEM SET SCRIPT_LANGUAGES` statement (Step 4 above, or `scripts/install.sh` with or without `--deployment`) with the corrected fragment, then retry the failing UDF call.

## Next step — write your first UDF

With `RUST` registered, you're ready to write, build, and deploy an actual UDF. That's
covered in full in [Writing a Rust UDF](writing-a-udf.md) — scaffolding a UDF crate,
building the `.so` with `cargo-exasol-udf`, and the `CREATE SCRIPT` SQL to register it.
