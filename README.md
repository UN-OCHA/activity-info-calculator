# Activity Info Calculator (AIC)

A high-performance Rust application that runs ActivityInfo external calculation formulas against form records.

## What It Does

- Loads calculation config rows from ActivityInfo form `0.3.4`
- Filters to external formulas (`APPLY = External`)
- Orders execution by `EXTCALCORDER`
- Repeats each formula row `EXTREPEAT` times (blank defaults to `1`)
- For each repeat:
    - re-fetches target form records
    - evaluates filter + formula expressions
    - updates only changed `*_ECALC` fields

## Project Layout

- `src/main.rs` - application entrypoint and runtime setup
- `src/external_calculations.rs` - external calculation pipeline
- `src/formulas/` - parser/compiler/evaluator/resolver for formula expressions
- `src/formulas/README.md` - full formula language reference
- `activity-info/` - generated Rust API client from OpenAPI

## Requirements

- Rust toolchain (stable)
- ActivityInfo API token

## Configuration

Set environment variable:

- `API_TOKEN` - bearer token used by the generated ActivityInfo client

Optional:

- `RUST_LOG` - log filter (defaults to `info`)

## Run

```bash
cargo run
```

The current database id is configured in `src/main.rs` when constructing
`ExternalCalculationRunner`.

## Test and Check

```bash
cargo check
cargo test
```

Run only formula tests:

```bash
cargo test formulas::tests
```

## Formula Engine Notes

- Field references use flattened dotted identifiers (for example `IND.MM.REFCODE`)
- Nested JSON traversal is intentionally not supported
- Functions and operators are documented in `src/formulas/README.md`

## Regenerating the ActivityInfo Client

The local client is generated with:

```bash
sh ./generate.sh
```
