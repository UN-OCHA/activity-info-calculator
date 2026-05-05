# DatabaseAudit

## Properties

Name | Type | Description | Notes
------------ | ------------- | ------------- | -------------
**events** | Option<[**Vec<models::DatabaseAuditEvents>**](DatabaseAuditEvents.md)> | List of matching auditable events. | [optional]
**start_time** | **i64** | The start time of the request, in milliseconds since the unix epoch. The results will include the first 100 - 150 events that occurred before this time. | 
**end_time** | **i64** | The end time of the request, in milliseconds since the unix epoch. The results will include the events that occurred after the end time and before the start time. | 
**more_events** | **bool** | True if there are more events earlier than endTime available, but not included in this response. Submit a new request with a startTime equal to the endTime to fetch the next batch. | 

[[Back to Model list]](../README.md#documentation-for-models) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to README]](../README.md)


