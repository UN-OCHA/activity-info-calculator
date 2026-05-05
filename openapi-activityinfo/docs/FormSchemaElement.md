# FormSchemaElement

## Properties

Name | Type | Description | Notes
------------ | ------------- | ------------- | -------------
**id** | **String** | An immutable CUID for this field that is unique within the form | 
**code** | Option<**String**> | A developer-friendly code for this field that can be used in formulas and in the API. Must match the pattern ^[A-Za-z][A-Za-z0-9_]* | [optional]
**label** | **String** | A short human-friendly label for this field | 
**description** | Option<**String**> | An optional more detailed sub-label for this field | [optional]
**relevance_condition** | Option<**String**> | A boolean-valued ActivityInfo formula that determines when this field is 'relevant'. Fields that are not relevant are not displayed during data entry and must be blank. | [optional]
**validation_condition** | Option<**String**> | A boolean-valued ActivityInfo formula that determines when this field's value is valid. | [optional]
**data_entry_visible** | Option<**bool**> | If false, this field is not shown in data entry | [optional][default to true]
**table_visible** | Option<**bool**> | If false, this field is not shown by default in the table view | [optional][default to true]
**required** | **bool** | If true, a value for this field must be provided | [default to false]
**key** | Option<**bool**> | If true, this field is part of the form's natural key fields whose combination must be unique within the form | [optional][default to false]
**unique** | Option<**bool**> | If true, the value for this field must be unique across the form's records | [optional][default to false]
**read_only** | Option<**bool**> | If true, the value for this field cannot be modified by any user (but it can be set by default on record add). | [optional][default to false]
**default_value** | Option<**String**> | The default value for this field, set on record add | [optional]
**default_value_formula** | Option<**String**> | An ActivityInfo formula that generates the default value for this field, set on record add | [optional]
**r#type** | **Type** | The field type. (enum: serial, month, attachment, geopoint, FREE_TEXT, quantity, enumerated, multiselectreference, epiweek, subform, date, calculated, reversereference, reference, fortnight, section, NARRATIVE) | 
**security_category_id** | Option<**String**> |  | [optional]
**type_parameters** | Option<[**models::FormSchemaElementParameter**](FormSchemaElementParameter.md)> | Additional type-specific properties of this field. | [optional]

[[Back to Model list]](../README.md#documentation-for-models) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to README]](../README.md)


