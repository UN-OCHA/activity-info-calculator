# DatabaseTree

## Properties

Name | Type | Description | Notes
------------ | ------------- | ------------- | -------------
**database_id** | **String** |  | 
**user_id** | **String** |  | 
**version** | **String** |  | 
**label** | **String** |  | 
**description** | Option<**String**> |  | [optional]
**owner_ref** | [**models::OwnerRef**](OwnerRef.md) |  | 
**billing_account_id** | **i64** |  | 
**language** | **String** |  | 
**original_language** | Option<**String**> |  | [optional]
**languages** | Option<**Vec<String>**> |  | [optional][default to []]
**role** | [**models::DatabaseRole**](DatabaseRole.md) |  | 
**suspended** | **bool** |  | 
**billing_plan** | Option<**String**> |  | [optional]
**storage** | **String** |  | 
**published_template** | **bool** |  | 
**resources** | [**Vec<models::Resource>**](Resource.md) |  | 
**grants** | [**Vec<models::Grant>**](Grant.md) |  | 
**locks** | Option<**Vec<serde_json::Value>**> |  | [optional][default to []]
**roles** | [**Vec<models::Role>**](Role.md) |  | 
**security_categories** | **Vec<std::collections::HashMap<String, String>>** |  | 

[[Back to Model list]](../README.md#documentation-for-models) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to README]](../README.md)


