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

### Important: nested-object traversal is not supported

Resolver behavior is **flat-key only**:

- `IND.MM.AGE` resolves by direct key lookup of `"IND.MM.AGE"`
- It does **not** traverse nested JSON objects like `{ "IND": { "MM": { "AGE": ... }}}`

## Operators

### Unary

- `!expr`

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
6. atoms (literals, variables, function calls, unary `!`, parenthesized expressions)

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

### `SUM(arg1, arg2, ...)`

- Arity: 1..N
- Coerces each arg to number and returns numeric sum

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
- Default resolver implementation returns `Null` unless overridden

### `AGGREGATE(function, formId, criteria, expression)`

- Arity: 4
- Delegates to resolver: `resolver.aggregate(...)`
- Default resolver implementation returns `Null` unless overridden

## Error Behavior

Possible error classes include:

- Parse errors (`FormulaError::Parse`)
- Unknown function (`FormulaError::UnknownFunction`)
- Function arity mismatch (`FormulaError::FunctionArity`)
- Eval errors (for example division by zero)

## Caching

`FormulaCache` stores compiled expressions in an internal `RwLock<HashMap<...>>`.

Use `get_or_compile(formula)` to avoid recompiling repeated formulas.

## Current Non-Goals / Limitations

- No nested-object path traversal for variable resolution
- No array/object runtime values in `Value` (JSON arrays/objects map to `Null`)
- No user-defined functions
- No implicit locale-aware parsing/formatting rules

