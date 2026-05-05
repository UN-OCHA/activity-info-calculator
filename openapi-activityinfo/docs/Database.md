# Database

## Properties

Name | Type | Description | Notes
------------ | ------------- | ------------- | -------------
**database_id** | **String** | This database's id | 
**user_id** | **String** | The id of the requesting user. The contents of the tree depends on the permissions of the requesting user. | 
**version** | **String** | The monotonically-increasing version of the database tree. The version number is incremented whenever a change is made that affects the database tree. | 
**label** | **String** | This database's human-readable label. | 
**description** | Option<**String**> |  | [optional]
**owner_ref** | [**models::UserRef**](UserRef.md) |  | 
**language** | Option<**String**> | Current database language | [optional]
**original_language** | Option<**String**> | Original database language | [optional]
**languages** | Option<**Vec<String>**> | The list of languages that have been defined for this database, including the original language, if set, and any translations. | [optional]
**suspended** | **bool** | True if this database is suspended for billing reasons | 
**role** | [**models::UserRole**](UserRole.md) | The requesting user's assigned role in this database. | 
**roles** | [**Vec<models::DatabaseRole>**](DatabaseRole.md) | The roles that have been defined for this database. | 
**storage** | **String** |  | 
**published_template** | **bool** | True if this database has been published as a template. | 
**security_categories** | [**Vec<models::SecurityCategory>**](SecurityCategory.md) | The security categories that have been defined for this database. | 
**resources** | [**Vec<models::DatabaseResource>**](DatabaseResource.md) | The set of resources (folders, forms, and subforms) that belong to this database. | 
**locks** | Option<[**Vec<models::DatabaseLock>**](DatabaseLock.md)> | The record locks that have been defined on this database. | [optional]
**grants** | Option<[**Vec<models::Grant>**](Grant.md)> | The direct (non-role) permission grants that have been made to the requesting user for this database. | [optional]
**billing_account_id** | **i32** |  | 
**billing_plan** | **String** | The billing plan name under which this database falls. The billing plan can have an affect on which features are avialable within this database. | 

[[Back to Model list]](../README.md#documentation-for-models) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to README]](../README.md)


