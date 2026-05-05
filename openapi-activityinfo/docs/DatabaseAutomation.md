# DatabaseAutomation

## Properties

Name | Type | Description | Notes
------------ | ------------- | ------------- | -------------
**automation_id** | **String** | The automation's id | 
**label** | Option<**String**> | A human-readable label for this automation | [optional]
**resource_id** | Option<**String**> | The resource (form, or subform) to which this automation applies. | [optional]
**trigger** | Option<**Trigger**> | The trigger that applies to this automation. Values: RECORD_ADDED, RECORD_EDITED, RECORD_DELETED (enum: RECORD_ADDED, RECORD_EDITED, RECORD_DELETED) | [optional]
**trigger_formula** | Option<**String**> | The formula to which this automation applies. currently not supported | [optional]
**action** | Option<[**models::DatabaseAutomationAction**](DatabaseAutomationAction.md)> | The action to be performed by this automation | [optional]
**active** | Option<**bool**> | Determines whether this automation is active or not | [optional]

[[Back to Model list]](../README.md#documentation-for-models) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to README]](../README.md)


