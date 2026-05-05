# DatabaseRole

## Properties

Name | Type | Description | Notes
------------ | ------------- | ------------- | -------------
**id** | **String** | This role's id | 
**label** | **String** | This role's human-readable label | 
**permissions** | Option<[**Vec<models::Permission>**](Permission.md)> | Permissions granted this role. Applicable for legacy roles, for grant based roles it will be limited to permissions that are NOT related to resources, like MANAGE_USERS, MANAGE_ROLES | [optional]
**parameters** | Option<[**Vec<models::DatabaseRoleParameter>**](DatabaseRoleParameter.md)> | Parameters defined for this role. Parameters can be referenced in filtering formulas. | [optional]
**filters** | Option<[**Vec<models::DatabaseRoleFilter>**](DatabaseRoleFilter.md)> | Pre-defined filters. Role filters allow other users to choose filters for permissions without having to write formulas themselves. -- NOTEWORTHY - only used by legacy roles | [optional]
**grants** | Option<[**Vec<models::Grant>**](Grant.md)> |  | [optional]
**version** | Option<**i32**> |  | [optional][default to 0]
**grant_based** | Option<**bool**> |  | [optional][default to true]

[[Back to Model list]](../README.md#documentation-for-models) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to README]](../README.md)


