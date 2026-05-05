# DatabaseAuditEvents

## Properties

Name | Type | Description | Notes
------------ | ------------- | ------------- | -------------
**id** | **String** | An opaque, id uniquely identifying this event within this result set. | 
**time** | **i32** | The time of this event, in seconds since 1970-01-01. | 
**user** | Option<[**models::UserRef**](UserRef.md)> | The user who initiated this event. | [optional]
**record_ref** | Option<[**models::RecordRef**](RecordRef.md)> | The record ref, if this event concerns a record. | [optional]
**form_id** | Option<**String**> | The form id, if this event concerns a form. | [optional]
**version** | Option<**i32**> | The version number of the affected resource. | [optional]
**database_user_id** | Option<**String**> | For user permission events, this is the id of the user who was affected. | [optional]
**description** | **String** | A human-readable description of the event. | 
**r#type** | **Vec<RHashType>** | The type of event. Values: DATABASE_TREE, USER, RECORD, FORM, AUTOMATION (enum: DATABASE_TREE, USER, RECORD, FORM, AUTOMATION) | 
**resource_types** | **Vec<ResourceTypes>** | One or more type(s) of the resource(s) affected (enum: RECORD, FORM, REPORT, FOLDER, DATABASE, LOCK, USER_PERMISSION, ROLE, AUTOMATION) | 
**resource_id** | **String** | Id of the affected resource OR id of the database if more than one resource type is present | 
**added** | **bool** | True if this event concerns an addition. | 
**updated** | **bool** | True if this event concerns an update. | 
**deleted** | **bool** | True if this event concerns an deletion. | 
**recovered** | **bool** | True if this event concerns a recovery of data. | 
**reverted** | **bool** | True if this event has been reverted by an administrator. | 
**automation** | Option<[**models::DatabaseAutomation**](DatabaseAutomation.md)> | The automation, if this event concerns an automation. | [optional]
**merge_id** | Option<**String**> | The merge id, if this event concerns a merge of records. | [optional]

[[Back to Model list]](../README.md#documentation-for-models) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to README]](../README.md)


