# Generates the `openapi-activityinfo` crate (OpenAPI → Rust) at repo root.

openapi-generator generate -i /Users/cy/Desktop/UN/AIS/activityinfo_openapi.json -g rust -o ./openapi-activityinfo/ --type-mappings int64=i64,Null=serde_json::Value --additional-properties=packageName=openapi-activityinfo,library=reqwest-trait,topLevelApiClient=true

# OpenAPI Generator always emits `pub mod apis` + direct `reqwest` deps. The Worker build needs
# models without the reqwest client, so gate `apis` and keep `openapi-activityinfo/Cargo.toml`
# wasm-friendly (optional reqwest + `client` / `native-tls` features). If Cargo.toml was reset, restore it from git.
python3 <<'PY'
from pathlib import Path
lib = Path("openapi-activityinfo/src/lib.rs")
text = lib.read_text()
if "#[cfg(feature = \"client\")]" not in text:
    old = "pub mod apis;\npub mod models;"
    new = "pub mod models;\n#[cfg(feature = \"client\")]\npub mod apis;"
    if old in text:
        lib.write_text(text.replace(old, new, 1))
    else:
        raise SystemExit("unexpected openapi-activityinfo/src/lib.rs layout; update generate.sh patch")
PY
if ! grep -q 'optional = true' openapi-activityinfo/Cargo.toml 2>/dev/null; then
  printf '%s\n' "generate.sh: openapi-activityinfo/Cargo.toml has no optional reqwest; restore wasm-friendly Cargo.toml from git before building aic_cfw." >&2
fi

printf "\npub type Null = serde_json::Value;\n" >> ./openapi-activityinfo/src/models/mod.rs