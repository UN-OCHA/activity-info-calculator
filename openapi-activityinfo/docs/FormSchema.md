# FormSchema

## Properties

Name | Type | Description | Notes
------------ | ------------- | ------------- | -------------
**id** | **String** | The immutable CUID for this form. Must be globally unique within an ActivityInfo server | 
**label** | **String** | A human-readable label for this form | 
**schema_version** | **i32** | A monotonically increasing version number of this schema assigned by the server upon updates | 
**database_id** | **String** | The id of the database to which this form belongs | 
**parent_form_id** | Option<**String**> | The id of this form's parent, if this form is a subform. Note that subforms can only be created by adding a subform field to the parent form. | [optional]
**record_label_field_id** | Option<**String**> |  | [optional]
**elements** | [**Vec<models::FormSchemaElement>**](FormSchemaElement.md) | This form's fields, section headers, and other elements. | 

[[Back to Model list]](../README.md#documentation-for-models) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to README]](../README.md)


