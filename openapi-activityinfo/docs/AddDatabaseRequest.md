# AddDatabaseRequest

## Properties

Name | Type | Description | Notes
------------ | ------------- | ------------- | -------------
**id** | **String** | The id of the new database. | 
**label** | **String** | Human readable name of the database. | 
**template_id** | Option<**String**> | The id of the template to use in creating the new database. The the two templates currently supported are \"reporting\" (Multi-partner reporting) and \"casemanagement.\" If ommitted, a blank database with three simple roles will be added. | [optional]
**description** | Option<**String**> | An optional, longer description for the database. | [optional]

[[Back to Model list]](../README.md#documentation-for-models) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to README]](../README.md)


