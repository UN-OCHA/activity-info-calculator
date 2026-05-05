# JobStatus

## Properties

Name | Type | Description | Notes
------------ | ------------- | ------------- | -------------
**id** | Option<**String**> | The job's id | [optional]
**user_id** | Option<**String**> | The id of the user who started the job | [optional]
**descriptor** | Option<**std::collections::HashMap<String, serde_json::Value>**> | The job descriptor used to start this job | [optional]
**state** | Option<**State**> | The job's current state (enum: started, completed, failed) | [optional]
**job_result** | Option<**std::collections::HashMap<String, serde_json::Value>**> |  | [optional]
**percent_complete** | Option<**f32**> |  | [optional]
**error** | Option<[**models::MessageResponse**](MessageResponse.md)> | If the job state is FAILED, the reason for the failure. | [optional]

[[Back to Model list]](../README.md#documentation-for-models) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to README]](../README.md)


