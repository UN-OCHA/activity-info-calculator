# Generates a Rust API Client for ActivityInfo in ./activity-info

openapi-generator generate -i /Users/cy/Desktop/UN/AIS/activityinfo_openapi.json -g rust -o ./activity-info/ --type-mappings int64=i64,Null=serde_json::Value --additional-properties=packageName=activity-info-sdk,library=reqwest-trait,topLevelApiClient=true

printf "\npub type Null = serde_json::Value;\n" >> ./activity-info/src/models/mod.rs