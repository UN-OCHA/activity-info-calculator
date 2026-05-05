# GetDatabasesResponse

## Properties

Name | Type | Description | Notes
------------ | ------------- | ------------- | -------------
**database_id** | **String** | The globally-unique id of this database. | 
**label** | **String** | The human-readable name of this database. | 
**description** | Option<**String**> | A longer, optional description for this database. | [optional]
**owner_id** | Option<**String**> | The id of the user who owns this database. | [optional]
**billing_account_id** | Option<**i64**> | The id of the billing account to which this database belongs | [optional]
**suspended** | Option<**bool**> | True if this database belongs to a billing account that has been suspended. | [optional]
**published_template** | Option<**bool**> | True if this database has been published as a template. | [optional]
**languages** | Option<**Vec<String>**> | The list of languages that have been defined for this database, including the original language, if set, and any translations. | [optional]

[[Back to Model list]](../README.md#documentation-for-models) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to README]](../README.md)


