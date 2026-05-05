# UpdateDatabaseRequest

## Properties

Name | Type | Description | Notes
------------ | ------------- | ------------- | -------------
**resource_updates** | Option<[**Vec<models::DatabaseResource>**](DatabaseResource.md)> | List of resources to add or update. | [optional]
**resource_deletions** | Option<**Vec<String>**> | List of resource ids to delete from the database. | [optional]
**lock_updates** | Option<[**Vec<models::DatabaseLock>**](DatabaseLock.md)> | List of locks to add or update | [optional]
**lock_deletions** | Option<**Vec<String>**> | List of lock ids to delete | [optional]
**role_updates** | Option<[**Vec<models::DatabaseRole>**](DatabaseRole.md)> | List of roles to add or update | [optional]
**role_deletions** | Option<**Vec<String>**> | List of role ids to delete | [optional]
**language_updates** | Option<**Vec<String>**> | List of languages to add or update | [optional]
**language_deletions** | Option<**Vec<String>**> | List of languages to delete | [optional]
**original_language** | Option<**String**> | Original language update | [optional]

[[Back to Model list]](../README.md#documentation-for-models) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to README]](../README.md)


