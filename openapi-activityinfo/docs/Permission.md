# Permission

## Properties

Name | Type | Description | Notes
------------ | ------------- | ------------- | -------------
**operation** | **Operation** | One of a number of predetermined values (enum: VIEW, DISCOVER, ADD_RECORD, EDIT_RECORD, MANAGE_REFERENCE_DATA, DELETE_RECORD, BULK_DELETE, EXPORT_RECORDS, MANAGE_USERS, LOCK_RECORDS, ADD_RESOURCE, EDIT_RESOURCE, DELETE_RESOURCE, MANAGE_COLLECTION_LINKS, AUDIT, SHARE_REPORTS, PUBLISH_REPORTS, MANAGE_ROLES, MANAGE_AUTOMATIONS, MANAGE_TRANSLATIONS, RESOLVE_DUPLICATES, SHARE_VIEWS, MANAGE_IMPORT_CONFIGS, VIEW_FIELD, EDIT_FIELD) | 
**filter** | Option<**String**> | A formula which restricts a permission to specific records. Only record-level permissions can be filtered. | [optional]
**security_categories** | Option<**Vec<String>**> | The security categories that have been defined for this permission. | [optional]

[[Back to Model list]](../README.md#documentation-for-models) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to README]](../README.md)


