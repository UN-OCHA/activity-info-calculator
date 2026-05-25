# Formula Engine README

This document describes every currently supported formula feature in `src/formulas`.

## Overview

The engine evaluates expressions against JSON records through:

- parsing (`parser.rs`, `expression.pest`)
- compilation (`compiled.rs`)
- evaluation (`evaluator.rs`)
- data resolution (`resolver.rs`)

Primary API:

- `compile_formula(input: &str) -> Result<CompiledExpression, FormulaError>`
- `evaluate_compiled(compiled, resolver) -> Result<Value, FormulaError>`
- `FormulaCache` for compiled-expression reuse

## Value Types

Supported runtime values (`Value`):

- `Null`
- `Number(f64)`
- `String(String)`
- `Bool(bool)`

## Literals and Tokens

Supported literals:

- Numbers: `1`, `-3`, `2.5`
- Strings: `"hello"` with escapes: `\"`, `\\`, `\n`, `\r`, `\t`
- Booleans: `true`, `false`

Whitespace is ignored between tokens.

## Field References

### Flattened dotted identifiers

Field references are written as dotted names, e.g.:

- `IND.MM.REFCODE`
- `AMOUNT.PLAN.VALUE`

### Origin references

Prefix with `@` to resolve from origin data:

- `@IND.MM.REFCODE`

Resolver behavior supports both styles:

- Prefer direct flat-key lookup first (for example key `"IND.MM.AGE"`).
- If not found, fallback to nested traversal by path segments
  (for example `{ "IND": { "MM": { "AGE": ... }}}`).

## Operators

### Unary

- `!expr`
- `-expr`
- `NOT(expr)` (function alias for `!expr`)

### Arithmetic

- `+`, `-`, `*`, `/`

Division by zero returns evaluation error: `"division by zero"`.

### Comparison

- `==`, `!=`, `<`, `>`, `<=`, `>=`

### Logical

- `&&`, `||`

Logical operators short-circuit:

- `A && B`: if `A` is falsy, `B` is not evaluated
- `A || B`: if `A` is truthy, `B` is not evaluated

## Operator Precedence

From lowest to highest:

1. `||`
2. `&&`
3. comparisons (`==`, `!=`, `<`, `>`, `<=`, `>=`)
4. `+`, `-`
5. `*`, `/`
6. unary (`!`, unary `-`)
7. atoms (literals, variables, function calls, parenthesized expressions)

Use parentheses for explicit grouping.

## Truthiness Rules

Used by logical operators and `IF` condition:

- `Null` -> false
- `Bool(v)` -> `v`
- `Number(v)` -> false if `0.0`, true otherwise
- `String(v)` -> false if empty, true otherwise

## Type Coercion Rules

Numeric coercion (`number(...)` helper):

- `Number(v)` -> `v`
- `Bool(true)` -> `1.0`
- `Bool(false)` -> `0.0`
- `String(s)` -> parsed `f64`, fallback `0.0` if parse fails
- `Null` -> `0.0`

String coercion (`as_string(...)` helper):

- `Null` -> `""`
- `Bool(v)` -> `"true"` / `"false"`
- `Number(v)` -> `v.to_string()`
- `String(v)` -> unchanged

Equality (`==`) behavior:

- Same-type values compare directly
- Mixed-type comparison falls back to string comparison after coercion

## Supported Functions

Function names are case-insensitive at parse time (normalized to uppercase for dispatch).

### `IF(condition, thenExpr[, elseExpr])`

- Arity: 2 or 3
- If condition is truthy, returns `thenExpr`
- Else returns `elseExpr` when provided, otherwise `Null`

### `COALESCE(arg1, arg2, ...)`

- Arity: 1..N
- Returns first argument that is neither `Null` nor empty string
- If none found, returns `Null`

### `ISBLANK(value)`

- Arity: 1
- Returns `true` for `Null` or empty string, else `false`

### `ISNUMBER(value)`

- Arity: 1
- Returns `true` only when runtime type is `Number`

### `SEARCH(substring, string[, start_index])`

- Arity: 2 or 3
- Returns one-based position of first `substring` match in `string`
- Matching is case-insensitive
- `start_index` (if provided) is one-based and clamps to at least `1`
- Returns `Null` when no match is found

### `NOT(value)`

- Arity: 1
- Alias for unary `!value`
- Returns boolean negation of `value` truthiness

### `SUM(arg1, arg2, ...)`

- Arity: 1..N
- Coerces each arg to number and returns numeric sum

### `MIN(arg1, arg2, ...)`

- Arity: 1..N
- Returns the smallest numeric value among arguments
- Skips `Null` and blank strings (same rules as `AGGREGATE`/`MOSAIC` `MIN`)
- Returns `Null` when no argument contributes a numeric value

### `MAX(arg1, arg2, ...)`

- Arity: 1..N
- Returns the largest numeric value among arguments
- Skips `Null` and blank strings (same rules as `AGGREGATE`/`MOSAIC` `MAX`)
- Returns `Null` when no argument contributes a numeric value

### `COUNT(arg1, arg2, ...)`

- Arity: 1..N
- Counts args that are neither `Null` nor empty string
- Returns numeric count as `Number`

### `CONCAT(arg1, arg2, ...)`

- Arity: 1..N
- Coerces each arg to string and concatenates

### `LOOKUP(formId, criteria, expression)`

- Arity: 3
- Delegates to resolver: `resolver.lookup(...)`
- `formId` may be passed as a quoted string (`"FORM1"`) or an unquoted identifier (`FORM1`)
- In external calculations, `formId` may be either:
  - exact form id, or
  - unique prefix of a form label (resolved once before execution)
- With `JsonResolver`, `formId` is looked up in preloaded foreign records.
- `criteria` and `expression` are evaluated per foreign record.
- Blank criteria is allowed by passing `""` (or `Null`), which means "match all records".
- Returns the `expression` value for the first foreign record where `criteria` is truthy.
- Inside foreign evaluation:
  - normal field refs read from the foreign record
  - `@FIELD` reads from the originating/current record

### `AGGREGATE(function, formId, criteria, expression)`

- Arity: 4
- Delegates to resolver: `resolver.aggregate(...)`
- `function` and `formId` may be passed as quoted strings or unquoted identifiers
  (for example `AGGREGATE(SUM, FORM2, ...)`)
- In external calculations, `formId` may be either:
  - exact form id, or
  - unique prefix of a form label (resolved once before execution)
- With `JsonResolver`, `formId` is looked up in preloaded foreign records.
- `criteria` and `expression` are evaluated per foreign record.
- Blank criteria is allowed by passing `""` (or `Null`), which means "match all records".
- Supported aggregate functions: `SUM`, `COUNT`, `MIN`, `MAX`, `AVG`.
- For matched foreign records:
  - `SUM`/`MIN`/`MAX`/`AVG` use numeric coercion rules
  - `COUNT` returns number of matched records
- Unknown aggregate function returns an eval error.

### `MOSAIC(formId, criteria, expression, groupCol1, groupFn1, groupCol2, groupFn2, ...)`

- Arity: 5..N with required `groupCol/groupFn` pairs (odd number of args overall).
- Filters rows like `AGGREGATE`, then performs nested reductions from left to right:
  - Step 1 uses `groupFn1`, grouping by `groupCol2..groupColN`
  - Step 2 uses `groupFn2`, grouping by `groupCol3..groupColN`
  - ...
  - Final step uses `groupFnN` with no remaining groups.
- Supported MOSAIC functions: `SUM`, `SUMADJ`, `SUMCPX`, `COUNT`, `MIN`, `MAX`, `AVG`, `AVERAGE`, `LATEST`.
- `groupCol` arguments may be arbitrary expressions (for example `POPTYPE.REFCODE == "REF"`), evaluated per row before grouping.
- `LATEST` is MOSAIC-only and picks the value associated with the latest value of the current stage’s `groupCol`.
- `SUMADJ` (MOSAIC-only) deduplicates by the current stage dimension (MAX per dimension value, including blank), sums non-blank dimension totals, then `MAX` with the blank dimension total to avoid subtotal double-counting.
- `SUMCPX` (MOSAIC-only) applies the same deduplication/subtotal handling as `SUMADJ`, then aggregates using `SUMCPXGROUP` metadata from the dimension reference table and `0.3.5_Sum_Complex_Groups` (`REFCODE`, `FN`, `NEXTGROUP`). Falls back to `SUMADJ` when the dimension column is not a simple reference field, when `SUMCPXGROUP` is unavailable, or when group metadata cannot be resolved.

## Error Behavior

Possible error classes include:

- Parse errors (`FormulaError::Parse`)
- Unknown function (`FormulaError::UnknownFunction`, raised during compile)
- Function arity mismatch (`FormulaError::FunctionArity`)
- Eval errors (for example division by zero)

## Caching

`FormulaCache` stores compiled expressions in an internal `RwLock<HashMap<...>>`.

Use `get_or_compile(formula)` to avoid recompiling repeated formulas.

## Current Non-Goals / Limitations

- No array/object runtime values in `Value` (JSON arrays/objects map to `Null`)
- No user-defined functions
- No implicit locale-aware parsing/formatting rules

