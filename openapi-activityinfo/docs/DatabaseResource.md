# DatabaseResource

## Properties

Name | Type | Description | Notes
------------ | ------------- | ------------- | -------------
**id** | **String** | The resource's id. Form and subform resources must have globally-unique ids (across all of ActivityInfo) but folder ids are only guaranteed to be unique within a single database. | 
**r#type** | Option<**Type**> | The resource type. Values: DATABASE, FOLDER, REPORT, FORM, SUB_FORM (enum: DATABASE, FOLDER, REPORT, FORM, SUB_FORM) | [optional]
**parent_id** | Option<**String**> | The id of this resource's parent, for example, a folder id. If this is a top-level folder or form, then the parentId will be the id of the database itself. | [optional]
**label** | Option<**String**> | The resource's human-readable label. | [optional]
**visibility** | Option<**Visibility**> | The resource's visibility. Values: PUBLIC, PRIVATE, REFERENCE (enum: PUBLIC, PRIVATE, REFERENCE) | [optional]
**icon** | Option<**String**> | Icon for the resource. | [optional]

[[Back to Model list]](../README.md#documentation-for-models) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to README]](../README.md)


