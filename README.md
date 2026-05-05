# Activity Info Calculator (AIC)

A Rust workspace that runs ActivityInfo external calculation formulas against form records.

## Workspace crates

| Crate                  | Role                                                                                          |
|------------------------|-----------------------------------------------------------------------------------------------|
| `crates/aic`           | CLI binary (`main.rs`): env, tracing, `ReqwestTransport`, runs the pipeline                   |
| `crates/aic_core`      | Library: external calculation runner, formula engine, shared utilities                        |
| `openapi-activityinfo` | Generated OpenAPI client + models (`openapi-activityinfo` crate; `reqwest` optional for WASM) |

The repository root is a virtual workspace (`Cargo.toml` with `[workspace]` only).

## What it does

- Loads calculation config rows from ActivityInfo form `0.3.4`
- Filters to external formulas (`APPLY = External`)
- Orders execution by `EXTCALCORDER`
- Repeats each formula row `EXTREPEAT` times (blank defaults to `1`)
- For each repeat:
    - re-fetches target form records
    - evaluates filter + formula expressions
    - updates only changed `*_ECALC` fields

## Requirements

- Rust toolchain (stable)
- ActivityInfo API token

## Configuration

- `API_TOKEN` — bearer token for the ActivityInfo client

Optional:

- `RUST_LOG` — tracing filter (defaults to `info` in the CLI)
- `AIC_BASE_URL` (or `API_BASE_URL`) — ActivityInfo instance base URL (for example `https://3w.humanitarianaction.info`). The CLI appends `/resources` automatically.

## Run (CLI)

From the repo root (default workspace member is the CLI):

```bash
cargo run -- <database_id> [database_id ...]
```

Example:

```bash
cargo run -- cfvz98mmnwznfw813ze otherdbid
```

Or explicitly:

```bash
cargo run -p aic -- <database_id> [database_id ...]
```

Each database is processed in order; a shared ActivityInfo client is reused.

## Test and check

```bash
cargo check --workspace
cargo test --workspace
```

Formula engine tests only:

```bash
cargo test -p aic_core formulas::tests
```

Benchmarks (in `aic_core`):

```bash
cargo bench -p aic_core
```

## Documentation

- Formula language: `crates/aic_core/src/formulas/README.md`

## Regenerating the OpenAPI crate

```bash
sh ./generate.sh
```

OpenAPI input path is configured inside `generate.sh`. Output is `./openapi-activityinfo/` (Rust package
`openapi-activityinfo`).
