# Generates the `openapi-activityinfo` crate (OpenAPI → Rust) at repo root.

openapi-generator generate -i /Users/cy/Desktop/UN/AIS/activityinfo_openapi.json -g rust -o ./openapi-activityinfo/ --type-mappings int64=i64,Null=serde_json::Value --additional-properties=packageName=openapi-activityinfo,library=reqwest-trait,topLevelApiClient=true

printf "\npub type Null = serde_json::Value;\n" >> ./openapi-activityinfo/src/models/mod.rs