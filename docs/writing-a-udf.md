[language-container-rs](../README.md) › [docs](index.md) › Writing a Rust UDF

---

# Writing a Rust UDF

## Prerequisites

- Rust 1.100.1 — the SLC's own toolchain. The ABI fingerprint pairs the SDK version with the exact `rustc` version, so a `.so` built with any other release is rejected at load time (see the upgrade note below).
- `cargo-exasol-udf` installed from crates.io (or `--path crates/cargo-exasol-udf` from this workspace):
  ```bash
  cargo install cargo-exasol-udf
  ```
- A running Exasol cluster with BucketFS write access.

### Build environment

`cargo exasol-udf build` runs a **host** `cargo build --release`, so the `.so` is
linked against the build machine's C library. The deployable artifact must be a
Linux ELF of the **same architecture as the SLC** (`x86_64`, or `aarch64` for an
Apple Silicon Exasol Personal deployment) whose glibc version is **no newer than
the SLC's floor** — `2.41`, committed in
`crates/cargo-exasol-udf/slc-glibc-floor.txt`, the machine-readable source both
the container build and `cargo exasol-udf validate` read. Otherwise:

- Building on a host with a **newer glibc** produces a `.so` that references a
  `GLIBC_x.y` symbol above `2.41`. It uploads fine, then fails at `dlopen` in the
  container at runtime as a raw loader error — the ABI fingerprint check covers
  the SDK version and rustc, not glibc. Run `cargo exasol-udf validate` on the
  built `.so` first: it reports the highest `GLIBC_x.y` reference against the
  floor and rejects an artifact that exceeds it, catching the mismatch on your
  own machine instead of at `dlopen` in the container.
- On **macOS/Windows** the host build emits a `.dylib`/`.dll`, not a Linux ELF; the
  tool has no deployable artifact to produce and errors with "no artifact produced".
  A macOS host also cannot cross-compile a Linux ELF natively (no Linux linker or
  sysroot) — build inside a Linux container of the target architecture instead.

Build inside `rust:1.100.1-trixie` (or an equivalent Linux host of the SLC's
architecture whose glibc is ≤ the floor) to guarantee a loadable artifact. Use
`--target <triple>` only for a native build on another installed target, not to
cross the glibc boundary.

> **Upgrade note (SLC on Rust 1.100.1):** the SLC's `exaudfclient` and every UDF
> `.so` must be compiled by the same `rustc`; its version is half of the ABI
> fingerprint. A `.so` built with an earlier toolchain fails at load time with
> `Fingerprint mismatch: expected <sdk>:rustc_1.100.1__…, found <sdk>:rustc_1.98.1__…`.
> Rebuild it with Rust 1.100.1 (`cargo exasol-udf build`) and upload it again;
> no source change is needed.

### The SLC library surface

The staged container ships a curated set of dynamic libraries beyond
`exaudfclient`'s own link closure: the glibc runtime and compatibility stubs,
`libgcc_s`/`libstdc++`, the NSS/resolver modules (`libnss_files`, `libnss_dns`,
`libresolv`), OpenSSL 3 (`libssl`, `libcrypto`, `ossl-modules`, `engines-3`), and
the compression libraries `libz`, `libbz2`, `libzstd`. This staging holds
regardless of whether the client itself uses these libraries — it currently uses
none of the OpenSSL or compression set. A UDF may link dynamically against this
surface: a `native-tls`-based crate or a compression `-sys` crate resolves at
`dlopen` without extra work.

Anything outside that surface must be vendored into the `.so` — build the
dependency statically, typically via `features = ["vendored"]` on a `-sys` crate.
A UDF linking a library outside the surface fails at `dlopen` in the container
with a raw loader error. `cargo exasol-udf validate` catches this first: it
reports the artifact's dynamic dependencies and warns on any outside the
surface, and `--deny-unknown-deps` turns that warning into a failure for CI.

## 1. Scaffold a UDF crate

```bash
cargo exasol-udf new my-udf
cd my-udf
```

Or create the crate manually. The crate must be a `cdylib`:

```toml
[lib]
crate-type = ["cdylib"]

[dependencies]
exasol-udf-sdk    = { version = "0.34" }
exasol-udf-macros = { version = "0.34" }
```

## 2. The `#[exasol_udf]` macro

Annotate a public function with `#[exasol_udf]`. The macro generates the C ABI entry point and vtable the runtime expects, and reads the function's return type to pick the output shape (see §6): `Result<Option<T>, UdfError>` selects RETURNS; `Result<(), UdfError>` selects EMITS.

```rust
use exasol_udf_macros::exasol_udf;
use exasol_udf_sdk::context::UdfContext;
use exasol_udf_sdk::error::UdfError;
use exasol_udf_sdk::value::Value;

#[exasol_udf]
pub fn my_udf(ctx: &mut dyn UdfContext) -> Result<Option<Value>, UdfError> {
    // ...
    Ok(None)
}
```

The function name becomes the SQL script name (case-insensitive). `Ok(Some(v))` sets the RETURNS output value; `Ok(None)` maps to SQL `NULL`.

### Multiple UDFs per `.so`

A single cdylib can export any number of `#[exasol_udf]`-annotated functions. Each function generates its own C entry point and vtable; they never conflict:

```rust
#[exasol_udf(input(x: i64))]
pub fn identity(ctx: &mut dyn UdfContext) -> Result<Option<i64>, UdfError> { /* … */ }

#[exasol_udf(input(x: i64))]
pub fn double_it(ctx: &mut dyn UdfContext) -> Result<Option<i64>, UdfError> { /* … */ }
```

Both entry points live in the same `.so`. Each is registered as a separate SQL script:

```sql
CREATE OR REPLACE RUST SCALAR SCRIPT my_schema.identity(x BIGINT)
RETURNS BIGINT AS
%udf_object /buckets/bfsdefault/default/udf/libmy_udf.so;
/

CREATE OR REPLACE RUST SCALAR SCRIPT my_schema.double_it(x BIGINT)
RETURNS BIGINT AS
%udf_object /buckets/bfsdefault/default/udf/libmy_udf.so;
/
```

### Entry-point naming and the `name` attribute

The macro derives the exported C symbol from the Rust function name: it converts the identifier to `UPPER_SNAKE_CASE` and prefixes it with `__exa_udf_entry_`. For example, `fn double_it` → `__exa_udf_entry_DOUBLE_IT`.

Use `name = "..."` to override the derived SQL name (and the symbol suffix) without renaming the Rust function:

```rust
#[exasol_udf(name = "MY_SPECIAL_UDF", input(x: i64))]
pub fn internal_impl(ctx: &mut dyn UdfContext) -> Result<Option<i64>, UdfError> { /* … */ }
// exports __exa_udf_entry_MY_SPECIAL_UDF
```

The SQL `CREATE SCRIPT` name must match exactly (case-insensitive on the SQL side, but the symbol suffix is verbatim):

```sql
CREATE OR REPLACE RUST SCALAR SCRIPT my_schema.my_special_udf(x BIGINT)
RETURNS BIGINT AS
%udf_object /buckets/bfsdefault/default/udf/libmy_udf.so;
/
```

> **Upgrade note (sdk < 0.14.0):** Versions before 0.14.0 exported a single bare `__exa_udf_entry` symbol. If you have an existing `.so` built against an older SDK, rebuild it with sdk >= 0.14.0 before registering it with a `CREATE SCRIPT` that uses the named entry-point convention. The runtime will reject a `.so` that lacks the expected `__exa_udf_entry_<NAME>` symbol with a clear error message.

### Optional type annotations

If you annotate the input types, the runtime validates the SQL input-column schema at load time. The annotation type must name the column's **wire type**, which is not always the obvious Rust integer: a `BIGINT` (or any `DECIMAL`/`NUMBER`) column arrives as `Value::Numeric`, so annotate it `Decimal` — annotating it `i64` fails validation at load time (`annotated input column … is typed 'Int64' but the database supplied 'Numeric'`). A `DOUBLE` column annotates as `f64`.

```rust
// `val` is a BIGINT column → Numeric on the wire, so annotate it `Decimal`.
// Read it with ctx.get_i64(0), which accepts a scale-0 Numeric (see §3).
#[exasol_udf(input(val: Decimal))]
pub fn scalar_double(ctx: &mut dyn UdfContext) -> Result<Option<i64>, UdfError> {
    // ...
}
```

For an EMITS UDF, annotate the output columns too:

```rust
#[exasol_udf(input(k: Decimal), emits(i: Decimal))]
pub fn emit_k(ctx: &mut dyn UdfContext) -> Result<(), UdfError> {
    // ...
}
```

Supported annotation types: `i32`, `i64`, `f64`, `f32`, `bool`, `String`, `&str`, `Decimal`, `NaiveDate`, `NaiveDateTime`. `i32`/`i64` validate only against a column whose wire type is genuinely `Int32`/`Int64`; standard Exasol integer types (`BIGINT`, `INT`, `INTEGER`) are all `DECIMAL` and therefore `Decimal`.

### Session-end cleanup: the `cleanup(path)` section

`cleanup(path)` names a function the runtime calls once when the session ends. Use it to flush, report, or release what `run()` accumulated. It combines with every other section, including `input(...)`, `emits(...)`, and the spec hooks of §15:

```rust
#[exasol_udf(cleanup(report))]
pub fn count_rows(ctx: &mut dyn UdfContext) -> Result<(), UdfError> { /* … */ }

fn report(ctx: &mut dyn UdfContext) -> Result<(), UdfError> { /* … */ }
```

The hook signature is `fn(&mut dyn UdfContext) -> Result<(), UdfError>`. It receives no argument saying whether the session succeeded.

**When it runs.** One UDF process runs one session, and the hook runs once per process, when that process's dispatch ends:

- After the last group (SET), the last row (SCALAR), or the single call (§15) that process ran. It also runs when that process ran no group at all.
- After `run()` returned an error, and after the database closed the session.
- Never when the load-time checks fail before dispatch (a RETURNS/EMITS mismatch, or an annotated schema the columns do not match): the session closes with the validation error alone.

The database may start several processes for one statement and give each a share of the groups. State that `run()` keeps in a `static` is per process, so each hook sees only the groups its own process ran.

**Error reporting.** A hook that returns `Err` fails the statement with `F-UDF-CL-RUST-9001` and the hook's error text, in place of the clean `MT_FINISHED` ending. A panic in the hook is caught and fails the statement with `F-UDF-CL-RUST-9001` and `UDF cleanup returned error code 2`, without hook text. When `run()` had already failed, the one error message names the original error first and the cleanup error after it, as `… (cleanup also failed: …)`.

**What the context offers.** The handshake accessors (`script_name()`, `node_id()`, `session_id()`, and the rest) return their live values. `next()`, `get()`, and `emit()` return `Err`, because no input remains and the database accepts no output after `MT_CLEANUP`.

For connect-back (§12), `ctx.connect_back(&conn)` works in cleanup, but `ctx.connection(name)` is refused with `UdfError::Connection`. A CONNECTION lookup is a request to the database (`MT_IMPORT`), and after `MT_CLEANUP` the database accepts no request. Resolve the `ConnectionObject` during `run()` and keep it, for example in a `static`:

```rust
use exasol_udf_sdk::ConnectionObject;
use std::sync::OnceLock;

static AUDIT_CONN: OnceLock<ConnectionObject> = OnceLock::new();

#[exasol_udf(cleanup(write_audit))]
pub fn audited(ctx: &mut dyn UdfContext) -> Result<Option<Value>, UdfError> {
    if AUDIT_CONN.get().is_none() {
        let conn = ctx.connection("AUDIT_CONN")?;
        AUDIT_CONN.get_or_init(|| conn);
    }
    // ...
    Ok(None)
}

fn write_audit(ctx: &mut dyn UdfContext) -> Result<(), UdfError> {
    let Some(conn) = AUDIT_CONN.get() else {
        return Ok(());
    };
    let mut session = ctx.connect_back(conn)?;
    session.execute("INSERT INTO audit.udf_runs VALUES (CURRENT_TIMESTAMP)")?;
    Ok(())
}
```

The invoking statement's transaction is still open while the hook runs, so a connect-back write in cleanup follows the §12 session-model rules: write only pre-committed tables that the invoking query does not read.

## 3. The `UdfContext` interface

Every UDF receives `&mut dyn UdfContext`. The four core operations are:

| Method | What it does |
|--------|-------------|
| `ctx.get(col)` | Returns `&Value` for column `col` (0-indexed) on the current input row |
| `ctx.emit(values)` | Appends one output row, taking the `Vec<Value>` by value so string cells move into the wire buffer instead of being copied. Valid only for EMITS output — the host returns `Err` if a RETURNS UDF calls it (see §6) |
| `ctx.next()` | Advances to the next input row of a SET group, spanning `MT_NEXT` batches; returns `false` at the group boundary. Valid only for SET input — the host returns `Err` if a SCALAR UDF calls it |
| `ctx.set_return(value)` | Sets the invocation's single RETURNS output value. The `#[exasol_udf]` macro calls this for you from the function's `Ok(Some(v))` / `Ok(None)` return; you never call it directly |

| `ctx.input_column_count()` | Number of input columns |
| `ctx.input_column(i)` / `ctx.output_column(i)` | `&ColumnInfo` for input/output column `i`: `name`, `typ`, `type_name`, `size`, `precision`, `scale`, exactly as the database declared it. `ctx.output_column_count()` gives the output width |

`next()` is for SET UDFs only — call it before the first `get()` on each row; it walks every row of the group across all `MT_NEXT` batches transparently. SCALAR UDFs start with the single input row already loaded and must not call `next()`. See §6 for the full RETURNS/EMITS × SCALAR/SET matrix.

### Supported types and wire mapping

The declared precision of a `DECIMAL` column decides which wire block it arrives in:

| Declared column | Wire type | `Value` variant |
|-----------------|-----------|-----------------|
| `DECIMAL(1..9, 0)` / `TINYINT` / `SMALLINT` | `PB_INT32` | `Int32` |
| `DECIMAL(10..18, 0)` / `INTEGER` | `PB_INT64` | `Int64` |
| `DECIMAL(19..36, 0)` / `BIGINT`, or any scale > 0 | `PB_NUMERIC` | `Numeric` |
| `DOUBLE` / `FLOAT` / `REAL` | `PB_DOUBLE` | `Double` |
| `BOOLEAN` | `PB_BOOLEAN` | `Bool` |
| `VARCHAR(n)` / `CHAR(n)` | `PB_STRING` | `String` |
| `DATE` | `PB_DATE` (string block) | `Date` |
| `TIMESTAMP(p)` | `PB_TIMESTAMP` (string block) | `Timestamp` |

`GEOMETRY`, `HASHTYPE`, interval types, `TIMESTAMP WITH LOCAL TIME ZONE`,
`TIME`, and `ARRAY` are rejected by the DB as UDF column types.

Input timestamps arrive at microsecond precision regardless of the column's
declared `TIMESTAMP(p)`; emitted timestamps carry nanoseconds and the engine
truncates to the declared precision on receipt.

`VARCHAR` max 2,000,000 characters, `CHAR` max 2,000. Emitting a longer value is
rejected by the DB. Emitting an empty string yields NULL (Exasol treats `''` as
NULL). Maximum `DECIMAL` precision is 36.

### Emitted rows are validated

`emit()` (and the macro's RETURNS return value) is checked against the declared
output columns before the row is buffered. A row of the wrong width, or a cell no
declared column can carry, fails the query with a `Type` error naming the column.
`Value::Null` is valid everywhere; otherwise each column accepts:

| Declared column | Accepted `Value` |
|-----------------|------------------|
| `DECIMAL(p,0)` fitting i32 | `Int32`, `Int64` in i32 range |
| `DECIMAL(p,0)` fitting i64 | `Int32`, `Int64` |
| `DECIMAL(p,s)`, `BIGINT` | `Int32`, `Int64`, `Numeric` |
| `DOUBLE` | `Double` |
| `BOOLEAN` | `Bool` |
| `VARCHAR`, `CHAR` | `String` |
| `DATE` | `Date` |
| `TIMESTAMP` | `Timestamp` |

The database acknowledges an emit batch before it reads the rows, so it never
reports a per-row problem: an unchecked mismatch would land as a wrong result
rather than an error.

### Column metadata

A UDF whose output shape is supplied per call site reads it from the context
instead of taking a redundant column plan as a parameter:

```rust
let mut row = Vec::with_capacity(ctx.output_column_count());
for idx in 0..ctx.output_column_count() {
    let column = ctx.output_column(idx)?;
    row.push(render(&column.typ));
}
ctx.emit(row)?;
```

### Typed getters

`ctx.get(col)` returns the raw `Value` enum. The typed getters unwrap it and return `Ok(None)` for SQL `NULL`:

```rust
fn get_i64(&self, col: usize)      -> Result<Option<i64>,           UdfError>;
fn get_f64(&self, col: usize)      -> Result<Option<f64>,           UdfError>;
fn get_str(&self, col: usize)      -> Result<Option<&str>,          UdfError>;
fn get_bool(&self, col: usize)     -> Result<Option<bool>,          UdfError>;
fn get_decimal(&self, col: usize)  -> Result<Option<Decimal>,       UdfError>;
fn get_date(&self, col: usize)     -> Result<Option<NaiveDate>,     UdfError>;
fn get_datetime(&self, col: usize) -> Result<Option<NaiveDateTime>, UdfError>;
```

Each returns `UdfError::Type` if the column holds a different variant. Exception: `get_i64` deliberately accepts a `Value::Numeric` with `scale == 0` — Exasol sends `BIGINT` as `PB_NUMERIC` on the wire, so this is the normal case (see the Value reference below).

## 4. Value enum reference

`Value` is the runtime representation of any SQL column value:

| Variant | Rust type | SQL type(s) |
|---------|-----------|-------------|
| `Value::Int32(i32)` | `i32` | `DECIMAL(p,0)` fitting i32 |
| `Value::Int64(i64)` | `i64` | `DECIMAL(p,0)` fitting i64 |
| `Value::Numeric(Decimal)` | `Decimal` | `DECIMAL(p,s)`, **`BIGINT`**, `NUMBER` |
| `Value::Double(f64)` | `f64` | `DOUBLE PRECISION`, `FLOAT`, `REAL` |
| `Value::Bool(bool)` | `bool` | `BOOLEAN` |
| `Value::String(String)` | `String` | `VARCHAR`, `CHAR`, `GEOMETRY`, `HASHTYPE`, interval types |
| `Value::Date(NaiveDate)` | `chrono::NaiveDate` | `DATE` |
| `Value::Timestamp(NaiveDateTime)` | `chrono::NaiveDateTime` | `TIMESTAMP` |
| `Value::Null` | — | SQL `NULL` |

> **BIGINT arrives as `Value::Numeric`**, not `Value::Int64`. Exasol sends BIGINT over the wire as `PB_NUMERIC`, a scale-0 decimal. Use `get_i64()` for BIGINT input columns — it accepts both `Int64` and a scale-0 `Numeric`. When emitting a BIGINT output column, use `Value::Numeric(Decimal::from(n))`, not `Value::Int64`.

## 5. SDK type reference

### `Decimal`

`Decimal` backs `Value::Numeric`. It is a `{ unscaled: i128, scale: u8 }` struct — 38-digit precision, no heap allocation. The value is `unscaled × 10⁻ˢᶜᵃˡᵉ`.

```rust
use exasol_udf_sdk::value::Decimal;

let d = Decimal::from_str("3.14")?;   // parse
let d = Decimal::from_f64(3.14)?;     // from float (lossy)
let d = Decimal::from(42_i64);        // scale-0 integer (BIGINT)

// arithmetic via fields
let doubled = Decimal { unscaled: d.unscaled * 2, scale: d.scale };

println!("{d}");   // "3.14"
```

### `ExaType`

`ExaType` is the column-level SQL type, independent of the wire value. It surfaces in typed `#[exasol_udf]` annotations and validation. The variant set covers `Double`, `Int32`, `Int64`, `Numeric { precision, scale }`, `Boolean`, `String { size }`, `Char { size }`, `Date`, `Timestamp { precision }`, and `Unsupported`.

Most UDFs do not need `ExaType` — the `Value` variant and typed getters carry enough information.

### `UdfError`

```rust
pub enum UdfError {
    User(String),          // UDF logic error; use for domain errors
    Type(String),          // wrong Value variant for a getter
    Unimplemented(String), // SDK feature not available in this context
    ConnectBack(String),   // connect-back failure
    Connection(String),    // CONNECTION lookup refused, with the database's reason
}
```

Return `Err(UdfError::User("message".into()))` for expected errors. Use `?` to propagate errors from typed getters and connect-back calls.

## 6. The four dispatch shapes

A UDF's dispatch shape is a product of two independent axes: how many input rows `run()` sees per invocation (SCALAR vs SET), and how a result leaves `run()` (RETURNS vs EMITS). The `#[exasol_udf]` macro derives the output axis from the function's return type; the `CREATE SCRIPT` statement declares both axes via `SCALAR`/`SET` and `RETURNS <type>`/`EMITS (...)`.

| | RETURNS — `Result<Option<T>, UdfError>` | EMITS — `Result<(), UdfError>` |
|---|---|---|
| **SCALAR** — `run()` once per input row | §7 `scalar_double` | §9 `emit_k` |
| **SET** — `run()` once per input group; `ctx.next()` walks rows across batches | §8 `set_sum` | §10 `set_filter` |

A script registered with dynamic output columns — a literal `EMITS (...)` in `CREATE SCRIPT` — must name them at the call site, as in `SELECT emit_k(k) EMITS (idx BIGINT) FROM t`. The macro publishes no default output columns, so the database rejects a call that omits the clause.

`Ok(Some(v))` sets the RETURNS value for this invocation; `Ok(None)` maps to SQL `NULL`. Calling `ctx.emit` in RETURNS output returns `Err` — the return value is the only output channel. Calling `ctx.next()` in SCALAR input returns `Err` — the framework has already loaded the single row before `run()` starts.

A UDF registered under more than one shape can read both axes as the database declared them: `ctx.input_type()` returns `Option<InputType>` (`Scalar` or `Set`) and `ctx.output_type()` returns `Option<OutputType>` (`Returns` or `Emits`). Both name the shapes written in `CREATE SCRIPT`, not the wire's own vocabulary, and both report `None` on a context that carries no host metadata (a hand-written double, for instance).

## 7. Scalar RETURNS example

A SCALAR UDF's `run()` executes once per input row; the single row is already loaded when `run()` starts.

```rust
use exasol_udf_macros::exasol_udf;
use exasol_udf_sdk::context::UdfContext;
use exasol_udf_sdk::error::UdfError;
use exasol_udf_sdk::value::{Decimal, Value};

#[exasol_udf]
pub fn scalar_double(ctx: &mut dyn UdfContext) -> Result<Option<Value>, UdfError> {
    let doubled = match ctx.get(0)? {
        Value::Int64(n) => Value::Int64(n * 2),
        // Exasol sends BIGINT as PB_NUMERIC (typed Decimal with scale=0).
        Value::Numeric(d) if d.scale == 0 => {
            let n = i64::try_from(d.unscaled)
                .map_err(|_| UdfError::Type(format!("Numeric value {} overflows i64", d)))?;
            Value::Numeric(Decimal {
                unscaled: (n * 2) as i128,
                scale: 0,
            })
        }
        Value::Null => return Ok(None),
        _ => return Err(UdfError::Type("expected Int64 or Numeric".into())),
    };
    Ok(Some(doubled))
}
```

```sql
CREATE OR REPLACE RUST SCALAR SCRIPT my_schema.scalar_double(val BIGINT)
RETURNS BIGINT AS
%udf_object /buckets/bfsdefault/default/udf/libmy_udf.so;
/

SELECT my_schema.scalar_double(21);  -- 42
```

`Ok(Some(v))` becomes the row's output value; `Ok(None)` becomes SQL `NULL`. Calling `ctx.emit` here fails at runtime — RETURNS output has no `emit` channel. See `test-udfs/scalar-double` for the full fixture and its unit tests.

## 8. Set RETURNS example

A SET UDF's `run()` executes once per input group. Call `ctx.next()` to walk the group's rows — it spans every `MT_NEXT` batch in the group transparently, so the UDF never sees a batch boundary.

```rust
use exasol_udf_macros::exasol_udf;
use exasol_udf_sdk::context::UdfContext;
use exasol_udf_sdk::error::UdfError;

#[exasol_udf]
pub fn set_sum(ctx: &mut dyn UdfContext) -> Result<Option<i64>, UdfError> {
    let mut sum: i64 = 0;
    while ctx.next()? {
        if let Some(n) = ctx.get_i64(0)? {
            sum += n;
        }
    }
    Ok(Some(sum))
}
```

```sql
CREATE OR REPLACE RUST SET SCRIPT my_schema.set_sum(val BIGINT)
RETURNS BIGINT AS
%udf_object /buckets/bfsdefault/default/udf/libmy_udf.so;
/

SELECT my_schema.set_sum(v) FROM my_table GROUP BY grp;
```

One `set_sum` invocation runs per `grp` value and returns one aggregate row per group — the same `Some`/`None` value/NULL contract as §7's SCALAR RETURNS, just spanning a whole group instead of a single row. See `test-udfs/set-sum` for the full fixture.

**Cluster distribution** — Exasol executes SET UDFs on every node in parallel. Grouping by [`IPROC()`](https://docs.exasol.com/db/latest/sql_references/functions/alphabeticallistfunctions/iproc.htm) pins each group to the node that owns the data, saturating the full cluster with a single query.

## 9. Scalar EMITS example

A SCALAR UDF can still emit a variable number of output rows per input row — the input axis (one row per invocation) and the output axis (RETURNS vs EMITS) are independent.

```rust
use exasol_udf_macros::exasol_udf;
use exasol_udf_sdk::context::UdfContext;
use exasol_udf_sdk::error::UdfError;
use exasol_udf_sdk::value::Value;

#[exasol_udf]
pub fn emit_k(ctx: &mut dyn UdfContext) -> Result<(), UdfError> {
    let k = ctx.get_i64(0)?.unwrap_or(0);
    for i in 0..k {
        ctx.emit(vec![Value::Int64(i)])?;
    }
    Ok(())
}
```

```sql
CREATE OR REPLACE RUST SCALAR SCRIPT my_schema.emit_k(k BIGINT)
EMITS (i BIGINT) AS
%udf_object /buckets/bfsdefault/default/udf/libmy_udf.so;
/

SELECT my_schema.emit_k(k) EMITS (i BIGINT)
FROM (SELECT 0 AS k UNION ALL SELECT 1 UNION ALL SELECT 3) t;
-- k=0 -> 0 output rows
-- k=1 -> 1 row:  i=0
-- k=3 -> 3 rows: i=0, i=1, i=2
```

Each invocation emits `k` rows, so the same query produces 0, 1, or many output rows per input row. See `test-udfs/emit-k` for the full fixture.

## 10. Set EMITS example

A SET UDF that drives `ctx.next()` and calls `ctx.emit` for the rows it keeps — the row-based counterpart to Arrow-batch emission (§11).

```rust
use exasol_udf_macros::exasol_udf;
use exasol_udf_sdk::context::UdfContext;
use exasol_udf_sdk::error::UdfError;
use exasol_udf_sdk::value::{Decimal, Value};

#[exasol_udf]
pub fn set_filter(ctx: &mut dyn UdfContext) -> Result<(), UdfError> {
    while ctx.next()? {
        match ctx.get(0)? {
            Value::Int64(n) if *n > 0 => ctx.emit(vec![Value::Int64(*n)])?,
            // Exasol sends BIGINT as PB_NUMERIC (typed Decimal with scale=0).
            Value::Numeric(d) if d.scale == 0 => {
                let n = i64::try_from(d.unscaled)
                    .map_err(|_| UdfError::Type(format!("cannot convert {} to i64", d)))?;
                if n > 0 {
                    ctx.emit(vec![Value::Numeric(Decimal {
                        unscaled: n as i128,
                        scale: 0,
                    })])?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}
```

```sql
CREATE OR REPLACE RUST SET SCRIPT my_schema.set_filter(x BIGINT) EMITS (y BIGINT) AS
%udf_object /buckets/bfsdefault/default/udf/libmy_udf.so;
/

SELECT my_schema.set_filter(x) FROM nums;  -- one row per positive input value
```

`set_filter` emits zero or one row per input row it sees, so a group of N rows can produce anywhere from 0 to N output rows. See `test-udfs/set-filter` for the full fixture.

## 11. Emitting Arrow batches (SET EMITS via `RecordBatch`)

§10 emits one `Value` row at a time. This is the same SET EMITS output shape, but through a batch-oriented method: if your UDF data is already in an Arrow `RecordBatch`, you can emit it directly without converting each row to `Value`. The runtime encodes the batch column-by-column according to the declared `EMITS` schema and applies the same 4 MB flush semantics as row-based `emit`.

### Enable the feature

```toml
[dependencies]
exasol-udf-sdk = { version = "0.34", features = ["emit-arrow"] }
arrow = "60"
```

The `connect-back` feature implies `emit-arrow`, so you do not need to list it separately if you already enable `connect-back`.

### The method

```rust
fn emit_batch(&mut self, batch: &RecordBatch) -> Result<(), UdfError>;
```

The declared `EMITS` schema — not the Arrow schema — dictates each column's Exasol type. If a column's Arrow type cannot be converted to the declared Exasol type, `emit_batch` returns `UdfError::Type`.

### Example

```rust
use std::sync::Arc;

use arrow::array::{Int64Array, StringArray};
use arrow::datatypes::{DataType, Field, Schema};
use arrow::record_batch::RecordBatch;
use exasol_udf_macros::exasol_udf;
use exasol_udf_sdk::context::UdfContext;
use exasol_udf_sdk::error::UdfError;

#[exasol_udf]
pub fn emit_from_arrow(ctx: &mut dyn UdfContext) -> Result<(), UdfError> {
    while ctx.next()? {}  // drain input rows (SET UDF)

    let schema = Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int64, false),
        Field::new("label", DataType::Utf8, false),
    ]));
    let ids    = Arc::new(Int64Array::from(vec![1i64, 2, 3]));
    let labels = Arc::new(StringArray::from(vec!["a", "b", "c"]));
    let batch  = RecordBatch::try_new(schema, vec![ids, labels])
        .map_err(|e| UdfError::User(e.to_string()))?;

    ctx.emit_batch(&batch)
}
```

```sql
CREATE OR REPLACE RUST SET SCRIPT my_schema.emit_from_arrow(dummy BOOLEAN)
EMITS (id BIGINT, label VARCHAR(1)) AS
%udf_object /buckets/bfsdefault/default/udf/libmy_udf.so;
/
```

### Using your own arrow version

`emit_batch` takes the SDK's `RecordBatch`, so `emit-arrow` ties your UDF to the SDK's arrow major (arrow 60 for SDK 0.34). If another dependency fixes your arrow version, for example DataFusion, leave `emit-arrow` off and call `emit_record_batch_ffi` directly. It takes the batch through the Arrow C Data Interface, which is stable across arrow versions:

```toml
[dependencies]
exasol-udf-sdk = { version = "0.34" }
arrow = { version = "59", default-features = false, features = ["ffi"] }
```

```rust
use arrow::array::{Array, StructArray};
use arrow::ffi::{FFI_ArrowArray, FFI_ArrowSchema};

let data = StructArray::from(batch).into_data();
let (mut array, mut schema) =
    arrow::ffi::to_ffi(&data).map_err(|e| UdfError::Type(e.to_string()))?;
ctx.emit_record_batch_ffi(
    (&mut array as *mut FFI_ArrowArray).cast(),
    (&mut schema as *mut FFI_ArrowSchema).cast(),
)?;
```

The runtime takes ownership of the array and releases it exactly once, so you drop both structs after the call as usual. It behaves like `emit_batch`: the declared `EMITS` schema dictates the column types, and the call fails in a RETURNS UDF. See `test-udfs/emit-arrow-ffi` for a complete fixture.

## 12. Connect-back

Connect-back lets a UDF open a regular Exasol connection from inside `run()` and execute SQL. The connect-back session is an ordinary independent SQL login — Exasol treats it exactly like a connection from PyExasol, JDBC, or any other external client. It has its own session and its own transaction; it cannot access the invoking query's transaction.

### Enable the feature

```toml
[dependencies]
exasol-udf-sdk = { version = "0.34", features = ["connect-back"] }
```

### Create a CONNECTION object

Store the credentials the UDF will use:

```sql
CREATE CONNECTION CB_SELF
  TO '<node-ip>:8563'
  USER 'sys'
  IDENTIFIED BY 'exasol';
```

For a multi-node cluster, omit the static IP and use `ctx.cluster_ip()` inside the UDF to discover the current node's address at runtime (see below). For single-node Docker, the container's eth0 address is also reachable this way.

### Declare the connection in the script

The `%connection` directive makes the named credentials available to the UDF:

```sql
CREATE OR REPLACE RUST SET SCRIPT my_schema.my_udf(...)
EMITS (...) AS
%connection CB_SELF
%udf_object /buckets/bfsdefault/default/udf/libmy_udf.so;
/
```

> Connect-back works from both `SCALAR` and `SET` scripts. Use whichever UDF type fits your logic. The address rules (`cluster_ip()`, never loopback) and transaction-conflict rules below apply equally to both.

### Three methods on `UdfContext`

```rust
// The current node's primary non-loopback IPv4 (e.g. eth0).
// Use this as the host in the CONNECTION object on real clusters.
fn cluster_ip(&self) -> Result<String, UdfError>;

// Fetch the named CONNECTION object's address/user/password via a
// round-trip to the database node (ZMQ MT_IMPORT). A refused lookup returns
// UdfError::Connection with the database's reason, such as
// "connection X does not exist"; the UDF may handle it and continue.
fn connection(&self, name: &str) -> Result<ConnectionObject, UdfError>;

// Open a new, independent Exasol session using those credentials.
fn connect_back(&mut self, conn: &ConnectionObject) -> Result<Box<dyn ExaConnection>, UdfError>;
```

### `ExaConnection` API

```rust
// Execute a query and return rows as SDK Value enums — FFI-safe.
fn query(&mut self, sql: &str)   -> Result<Vec<Vec<Value>>, UdfError>;

// Execute a DML statement; return the number of affected rows.
fn execute(&mut self, sql: &str) -> Result<u64, UdfError>;

// Execute a query and return Arrow RecordBatches.
// Do NOT downcast columns in UDF code — the .so links its own copy of
// the arrow crate, so TypeIds differ across the cdylib boundary and
// downcast_ref silently returns None. Use query() instead.
fn query_arrow(&mut self, sql: &str) -> Result<Vec<RecordBatch>, UdfError>;
```

### Session model

The connect-back session autocommits by default (exarrow-rs behaviour). Each `execute()` call commits on its own. Do not call `conn.execute("COMMIT")` — there is no open transaction, so it errors after the data has already landed.

Because the connect-back session is a separate transaction, Exasol's Serializable isolation applies: if the connect-back session touches an object that the invoking query's transaction also reads or locks, the invoking transaction enters WAIT FOR COMMIT and the deadlock detector will abort it. The rules to avoid this are:

1. **Pre-create and commit the target table before the invoking query runs.** The connect-back session can only see committed objects; DDL inside the connect-back session conflicts with the invoking query's schema locks.
2. **Write a different table than the invoking query reads.** If the query reads `input_t` and the UDF inserts into `result_t`, there is no conflict. Writing the same table the query reads will collide.
3. **Do not issue DDL from within the connect-back session.** Only DML against pre-committed objects.

### Example: read data

```rust
use exasol_udf_macros::exasol_udf;
use exasol_udf_sdk::context::UdfContext;
use exasol_udf_sdk::error::UdfError;
use exasol_udf_sdk::value::Value;

#[exasol_udf]
pub fn db_version(ctx: &mut dyn UdfContext) -> Result<Option<Value>, UdfError> {
    while ctx.next()? {}  // SET only: drain remaining input rows before opening the session

    let cred = ctx.connection("CB_SELF")?;
    let mut conn = ctx.connect_back(&cred)?;
    let rows = conn.query("SELECT PARAM_VALUE FROM SYS.EXA_METADATA WHERE PARAM_NAME = 'databaseProductVersion'")?;

    let version = match rows.first().and_then(|r| r.first()) {
        Some(Value::String(s)) => s.clone(),
        _ => return Err(UdfError::User("unexpected result".into())),
    };
    Ok(Some(Value::String(version)))
}
```

For SET UDFs, drain all remaining input rows before opening the connect-back session. For SCALAR UDFs the single input row is pre-loaded and there is nothing to drain. In both cases, do not interleave ZMQ control traffic with the connect-back TCP session — they share the same thread and interleaving causes a deadlock.

### Example: write data

Pre-create the target table in a separate session before running the query, then insert from the UDF:

```sql
-- Run once before the query:
CREATE OR REPLACE TABLE my_schema.results (v BIGINT, v_squared BIGINT);
```

```rust
#[exasol_udf]
pub fn compute_and_store(ctx: &mut dyn UdfContext) -> Result<(), UdfError> {
    // Drain input before opening the session.
    let mut vals: Vec<i64> = Vec::new();
    while ctx.next()? {
        if let Some(n) = ctx.get_i64(0)? {
            vals.push(n);
        }
    }

    let cred = ctx.connection("CB_SELF")?;
    let mut conn = ctx.connect_back(&cred)?;

    // Batch all rows into one INSERT — each execute() autocommits.
    if !vals.is_empty() {
        let rows = vals.iter()
            .map(|v| format!("({v}, {})", v * v))
            .collect::<Vec<_>>()
            .join(", ");
        conn.execute(&format!("INSERT INTO my_schema.results VALUES {rows}"))?;
    }

    // BIGINT output column → emit as Numeric.
    for _ in &vals {
        ctx.emit(vec![Value::Numeric(Decimal::from(1_i64))])?;
    }
    Ok(())
}
```

Calling this from SQL (`SELECT compute_and_store(v) EMITS (status BIGINT) FROM input_t`) writes squared pairs into `my_schema.results` while returning a status value per input row.

### Discovering the node IP at runtime

On a real cluster the node IP changes per deployment. Read it at runtime rather than hardcoding it:

```rust
#[exasol_udf]
pub fn node_ip(ctx: &mut dyn UdfContext) -> Result<Option<Value>, UdfError> {
    let ip = ctx.cluster_ip()?;
    Ok(Some(Value::String(ip)))
}
```

Use the returned IP when constructing the `CONNECTION` object, or store it in a table as part of cluster administration.

## 13. Build and deploy

```bash
# Build a glibc cdylib .so (release profile; the scaffold strips symbols)
cargo exasol-udf build

# Artifact:
#   target/release/libmy_udf.so

# Upload to BucketFS, then register. Transport depends on the target:
#   * normal cluster / SaaS — the BucketFS HTTP API or your admin tooling
#   * Exasol Personal       — no HTTP endpoint; copy into its BucketFS directory
#                             (see the note below)
```

```sql
CREATE OR REPLACE RUST SCALAR SCRIPT my_schema.scalar_double(val BIGINT)
RETURNS BIGINT AS
%udf_object /buckets/bfsdefault/default/udf/libmy_udf.so;
/
```

`cargo exasol-udf build` defaults to the host glibc target and the release profile; pass `--target <triple>` to override the target without remembering the underlying `cargo build` flags.

The SQL script name must match the UDF's exported entry point. A plain `fn run` exports `__exa_udf_entry_RUN`, so it registers as `... SCRIPT run ...`; `#[exasol_udf(name = "SCALAR_DOUBLE")]` sets the name explicitly (the example above assumes an entry named `SCALAR_DOUBLE`). A mismatch fails at query time with `no entry point found for script '<NAME>'`.

On **Exasol Personal** there is no BucketFS HTTP endpoint, so the upload step above does not apply. Copy the `.so` into the deployment's BucketFS directory by the same mechanism the SLC install uses — over SSH into the VM, or into the host directory the deployment shares into it — as described in [Deploying a UDF `.so` on Personal](installation.md#exasol-personal-install).

## 14. Unit testing

`UdfContext` is a trait. Implement a stub to test UDF logic without a live cluster. Test a RETURNS UDF by asserting on the function's own `Result<Option<T>, UdfError>` return value — the mock does not need to record an output side channel, and should return `Err` from `emit()` so an accidental author `emit()` call fails the test loudly. Test an EMITS UDF by recording into an `emitted: Vec<Vec<Value>>` field and asserting on that.

### RETURNS: `scalar_double`

```rust
#[cfg(test)]
mod tests {
    use super::*;

    struct TestCtx {
        input: Vec<Value>,
    }

    impl TestCtx {
        fn new(row: Vec<Value>) -> Self {
            Self { input: row }
        }
    }

    impl UdfContext for TestCtx {
        fn input_column_count(&self) -> usize {
            self.input.len()
        }

        fn get(&self, col: usize) -> Result<&Value, UdfError> {
            self.input
                .get(col)
                .ok_or_else(|| UdfError::User(format!("col {} out of range", col)))
        }

        fn emit(&mut self, _values: Vec<Value>) -> Result<(), UdfError> {
            Err(UdfError::Unimplemented("emit is banned in RETURNS output".into()))
        }

        fn next(&mut self) -> Result<bool, UdfError> {
            Ok(false)
        }
    }

    #[test]
    fn doubles_positive_int64() {
        let mut ctx = TestCtx::new(vec![Value::Int64(21)]);
        let result = scalar_double(&mut ctx).unwrap();
        assert_eq!(result, Some(Value::Int64(42)));
    }

    #[test]
    fn passes_null_through() {
        let mut ctx = TestCtx::new(vec![Value::Null]);
        let result = scalar_double(&mut ctx).unwrap();
        assert_eq!(result, None);
    }
}
```

The mock does not override `set_return` — the default (`Err(UdfError::Unimplemented(...))`) is never exercised, because the test asserts on `scalar_double`'s own return value, not on a side channel. `set_return` only matters to the runtime bridge driving the compiled `.so`; a unit test calls the annotated function directly.

### EMITS: `set_filter`

```rust
#[cfg(test)]
mod tests {
    use super::*;

    struct TestCtx {
        rows: Vec<Vec<Value>>,
        cursor: usize,
        emitted: Vec<Vec<Value>>,
    }

    impl TestCtx {
        fn new(rows: Vec<Vec<Value>>) -> Self {
            Self { rows, cursor: 0, emitted: Vec::new() }
        }
    }

    impl UdfContext for TestCtx {
        fn input_column_count(&self) -> usize {
            self.rows.first().map_or(0, |r| r.len())
        }

        fn get(&self, col: usize) -> Result<&Value, UdfError> {
            self.rows[self.cursor - 1]
                .get(col)
                .ok_or_else(|| UdfError::User(format!("col {} out of range", col)))
        }

        fn emit(&mut self, values: Vec<Value>) -> Result<(), UdfError> {
            self.emitted.push(values);
            Ok(())
        }

        fn next(&mut self) -> Result<bool, UdfError> {
            if self.cursor < self.rows.len() {
                self.cursor += 1;
                Ok(true)
            } else {
                Ok(false)
            }
        }
    }

    #[test]
    fn emits_only_positive_rows() {
        let mut ctx = TestCtx::new(vec![
            vec![Value::Int64(-1)],
            vec![Value::Int64(3)],
        ]);
        set_filter(&mut ctx).unwrap();
        assert_eq!(ctx.emitted, vec![vec![Value::Int64(3)]]);
    }
}
```

For connect-back UDFs, stub `cluster_ip`, `connection`, and `connect_back` with test implementations that return canned data, or use the integration tests in `crates/it` against a real Docker container.

## 15. IMPORT and EXPORT spec-generation hooks

`IMPORT ... FROM SCRIPT` and `EXPORT ... INTO SCRIPT` let a script decide, at
statement time, which SQL the database then runs. The database calls your hook
once with the statement's specification and expects a `SELECT` back:

```sql
IMPORT INTO staging FROM SCRIPT my_schema.import_gen AT my_conn WITH SHARDS='4';
EXPORT source INTO SCRIPT my_schema.export_gen AT my_conn WITH SHARDS='4' TRUNCATE;
```

Wire a hook with the `import_spec(...)` / `export_spec(...)` annotation sections.
Both name a plain function with the same signature, and both may sit on the same
`#[exasol_udf]` alongside `vs_adapter(...)`:

```rust
#[exasol_udf(import_spec(import_sql))]
pub fn import_gen(_ctx: &mut dyn UdfContext) -> Result<Option<i64>, UdfError> {
    Ok(None)
}

fn import_sql(ctx: &mut dyn UdfContext, json_spec: &str) -> Result<String, UdfError> {
    let spec = ImportSpec::from_json(json_spec)?;
    Ok(format!(
        "SELECT {}.import_worker({}) FROM DUAL",
        ctx.script_schema(),
        spec.parameters.len()
    ))
}
```

`ImportSpec` is the typed view the `import` feature ships, covered below. Build
the statement from the values the worker actually needs and never from
`json_spec` itself: the payload carries the CONNECTION object's password, and
the database parses, executes and records the SQL you hand back. Any value you
do place in a generated SQL literal must have its apostrophes doubled
(`value.replace('\'', "''")`), because a `WITH` value is whatever the
statement's author typed.

The hook receives a live `UdfContext`, so it reads the same handshake metadata
the run loop does — `ctx.script_schema()` to qualify the worker script,
`ctx.node_count()` to size a shard count, `ctx.connection(name)` to resolve
CONNECTION credentials — while it builds the SQL. Returning `Err` fails the
statement with your error text. Omitting the annotation leaves the slot
unwired, and the database raises its own "function not implemented" error.

An `EXPORT` statement discards the generated `SELECT`'s result, so a worker that
needs to report something back to the client has only the error channel.

### The `json_spec` payload

The specification is a protobuf message, which is not ABI-stable across the
`.so` boundary, so the hook receives it as JSON: a field-for-field mirror of
`import_specification_rep` / `export_specification_rep` under the proto field
names. Every key is always present — an absent `optional` is `null` and a
`repeated` is `[]` — so the object's key set never varies with what the database
populated. `parameters` mirrors `key_value_pair` as an ordered array rather than
a map, because a `WITH` clause may repeat a key. A `type` keeps its proto
variant name, such as `"PB_DOUBLE"`.

```json
{
  "is_subselect": true,
  "connection_information": { "kind": "password", "address": "…", "user": "…", "password": "…" },
  "connection_name": null,
  "subselect_column_specification": [
    { "name": "AMOUNT", "type": "PB_DOUBLE", "type_name": "DOUBLE",
      "size": null, "precision": null, "scale": null }
  ],
  "parameters": [{ "key": "FILE", "value": "a.csv" }, { "key": "FILE", "value": "b.csv" }]
}
```

The EXPORT payload carries `has_truncate`, `has_replace`, `created_by`,
`source_column_names`, `connection_information`, `connection_name`, and
`parameters`.

`connection_information` holds the CONNECTION object's password, so never log
the payload.

### Parsing it: the `import` and `export` features

Two non-default cargo features ship typed views of the payload, one per
statement, so a UDF that writes one kind of hook compiles no code for the other.
Each adds `serde` and `serde_json`; a default UDF build takes neither.

```toml
exasol-udf-sdk = { version = "…", features = ["import"] }   # or ["export"], or both
```

```rust
use exasol_udf_sdk::spec::ImportSpec;

fn import_sql(ctx: &mut dyn UdfContext, json_spec: &str) -> Result<String, UdfError> {
    let spec = ImportSpec::from_json(json_spec)?;
    let shards = spec
        .parameters
        .iter()
        .find(|p| p.key == "SHARDS")
        .map_or(1, |p| p.value.parse().unwrap_or(1));
    Ok(format!(
        "SELECT {}.import_worker({shards}) FROM DUAL",
        ctx.script_schema()
    ))
}
```

`ImportSpec::from_json` and `ExportSpec::from_json` return `UdfError::Type` on a
payload they cannot read, and ignore a JSON field they do not know — so a `.so`
built against today's SDK keeps parsing a payload a later proto field widened.
They normalize nothing: `type` stays the proto variant name rather than an
`ExaType`, because the wire-type mapping has exactly one owner and it is not the
SDK.
