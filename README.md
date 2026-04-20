# Activity Info Calculator (AIC)

A Rust workspace that runs ActivityInfo external calculation formulas against form records.

## Workspace crates

| Crate                  | Role                                                                                          |
|------------------------|-----------------------------------------------------------------------------------------------|
| `crates/aic`           | CLI binary (`main.rs`): env, tracing, `ReqwestTransport`, runs the pipeline                   |
| `crates/aic_core`      | Library: external calculation runner, formula engine, shared utilities                        |
| `crates/aic_cfw`       | Cloudflare Worker (cron + `fetch` ActivityInfo transport)                                     |
| `crates/aic_scheduler` | Ratatui TUI to register scheduled database batches and monitor run windows                    |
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

## Run (Scheduler TUI)

`aic_scheduler` reads ActivityInfo databases and a scheduler snapshot from `aic_cfw`.

Required environment variables:

- `API_TOKEN` — ActivityInfo API token (list accessible databases)
- `AIC_SCHEDULER_WORKER_URL` — base URL to your deployed worker (for example `https://aic-cfw.<subdomain>.workers.dev`)
- `CLOUDFLARE_ACCOUNT_ID` — Cloudflare account id
- `CLOUDFLARE_API_TOKEN` — token is used for Cloudflare API calls

- `CLOUDFLARE_WORKER_SCRIPT` — worker script name as shown in Cloudflare dashboard (for example `aic-cfw`)

`AIC_SCHEDULER_ADMIN_TOKEN` is used for both:

- Worker scheduler API auth (`x-admin-token` header)
- Cloudflare API calls (schedules + Workers analytics)

Worker-side secret required for scheduler API auth:

```bash
cd crates/aic_cfw
wrangler secret put SCHEDULER_ADMIN_TOKEN
```

Optional but recommended for persistence across worker restarts:

1) Create a KV namespace:

```bash
wrangler kv namespace create SCHEDULER_STATE
```

2) Add this binding to `crates/aic_cfw/wrangler.toml` using your generated id:

```toml
[[kv_namespaces]]
binding = "SCHEDULER_STATE"
id = "<your-kv-namespace-id>"
```

Without this KV binding, registered database IDs remain in memory and can reset on cold starts.

Run the TUI:

```bash
cargo run -p aic_scheduler
```

Key controls:

- `j` / `k` or arrows: move selection
- `p`: open database picker modal
- `space`: toggle database selected state
- `enter`: apply picker selection
- `s`: save selected registration batch to worker
- `r`: refresh data
- `q`: quit

## Test and check

```bash
cargo check --workspace
cargo test --workspace
```

Formula engine tests only:

```bash
cargo test -p aic_core formulas::tests
```

Scheduler projection + payload tests:

```bash
cargo test -p aic_scheduler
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
