# Grant

## Properties

Name | Type | Description | Notes
------------ | ------------- | ------------- | -------------
**resource_id** | **String** | the database, folder, form or subform being granted access to. | 
**optional** | **bool** | An optional resource is granted selectively to individual users assigned to a role. | [default to false]
**operations** | [**Vec<models::Permission>**](Permission.md) | The set of operations (add/edit/delete etc.) and their record-level conditions permitted on this resource | 
**conditions** | Option<[**Vec<models::FieldCondition>**](FieldCondition.md)> | The set of field-level conditions applied to this resource | [optional]

[[Back to Model list]](../README.md#documentation-for-models) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to README]](../README.md)


