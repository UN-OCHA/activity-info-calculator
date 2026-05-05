# AddUserRequest

## Properties

Name | Type | Description | Notes
------------ | ------------- | ------------- | -------------
**email** | **String** | The email of the user to add | 
**name** | **String** | The name of the user to add. This is only used in the email invitation to the user if there is no existing ActivityInfo account with this email address. | 
**locale** | **String** | The locale to use when sending an email invite to the user, expressed as the two-letter ISO 639-1 code for the language, e.g. 'en' for English. | 
**role** | [**models::UserRole**](UserRole.md) | The role to assign to the user. | 
**grants** | Option<[**Vec<models::Grant>**](Grant.md)> | Additional permissions to grant to the user. | [optional]

[[Back to Model list]](../README.md#documentation-for-models) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to README]](../README.md)


