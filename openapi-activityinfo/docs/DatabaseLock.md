# DatabaseLock

## Properties

Name | Type | Description | Notes
------------ | ------------- | ------------- | -------------
**id** | **String** | This lock's id. | 
**label** | **String** | A human-readable label for this lock | 
**resource_id** | **String** | The resource (database, folder, form, or subform) to which this lock applies. | 
**date_range** | Option<[**models::DatabaseLockDateRange**](DatabaseLockDateRange.md)> | The date range to which this lock applies, if it is a date-range lock. | [optional]
**formula** | Option<**String**> | The formula to which this lock applies, if it is a rule-based lock. | [optional]
**message** | Option<**String**> | user description of the rule-based lock. | [optional]
**deactivated** | **bool** | Whether or not this lock is active. True when deactivated | [default to false]

[[Back to Model list]](../README.md#documentation-for-models) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to README]](../README.md)


