# AuditDatabaseRequest

## Properties

Name | Type | Description | Notes
------------ | ------------- | ------------- | -------------
**resource_filter** | Option<**String**> | The id of a form, folder, or report. If provided, the result will only include events that relate to this resource. | [optional]
**type_filter** | Option<**Vec<TypeFilter>**> | Only include events of the given types. (enum: RECORD, FORM, REPORT, FOLDER, DATABASE, LOCK, USER_PERMISSION, ROLE, AUTOMATION) | [optional]
**start_time** | **i64** | The start time of the request, in milliseconds since the unix epoch. The results will include the first 100 - 150 events that occurred before this time. | 
**end_time** | Option<**i64**> | The end time of the request, in milliseconds since the unix epoch. The results will include the events that occurred after the end time and before the start time. | [optional]

[[Back to Model list]](../README.md#documentation-for-models) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to README]](../README.md)


