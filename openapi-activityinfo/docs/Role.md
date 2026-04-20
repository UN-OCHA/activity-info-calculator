# Role

## Properties

Name | Type | Description | Notes
------------ | ------------- | ------------- | -------------
**id** | **String** |  | 
**label** | **String** |  | 
**permissions** | Option<[**Vec<models::FilteredPermission>**](FilteredPermission.md)> |  | [optional]
**parameters** | Option<**Vec<std::collections::HashMap<String, serde_json::Value>>**> |  | [optional]
**filters** | Option<**Vec<serde_json::Value>**> |  | [optional]
**grants** | Option<[**Vec<models::Grant>**](Grant.md)> |  | [optional]
**version** | Option<**i32**> |  | [optional][default to 0]
**grant_based** | Option<**bool**> |  | [optional][default to true]

[[Back to Model list]](../README.md#documentation-for-models) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to README]](../README.md)


