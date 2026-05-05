# FormSchemaElementParameter

## Properties

Name | Type | Description | Notes
------------ | ------------- | ------------- | -------------
**prefix_formula** | Option<**String**> | For fields of type 'serial', provides a formula that will be used to compute the prefix of the generated serial number. | [optional]
**digits** | Option<**i32**> | For fields of type 'serial', indicates how many digits long the generated serial number will be | [optional]
**units** | Option<**String**> | For fields of type 'quantity', describes the units of the quantity | [optional]
**aggregation** | Option<**String**> | For fields of type 'quantity', describes the aggregation method e.g. 'sum'. Not currently used(?) | [optional]
**input_mask** | Option<**String**> | For fields of type 'FREE_TEXT' (user type 'Text' or 'Barcode'), provides a pattern-based input mask | [optional]
**barcode** | Option<**bool**> | For fields of type 'FREE_TEXT' (user type 'Text' or 'Barcode'), true when field is barcode | [optional]
**formula** | Option<**String**> | For fields of type 'calculated', provides the formula for the field's value | [optional]
**cardinality** | Option<**Cardinality**> | For fields of type 'enumerated' (user type 'Single selection' or 'Multiple selection'), indicates whether single or multiple select (enum: single, multiple) | [optional]
**values** | Option<[**Vec<models::FormSchemaElementParameterValue>**](FormSchemaElementParameterValue.md)> | For fields of type 'enumerated' (user type 'Single selection' or 'Multiple selection'), provided the list of valid choices | [optional]
**presentation** | Option<**Presentation**> | For fields of type 'enumerated' (user type 'Single selection' or 'Multiple selection'), indicate whether shown as dropdown or not. Only relevant for multiple selection, i.e. where cardinality: multiple (enum: automatic, dropdown) | [optional]
**range** | Option<[**Vec<models::RangeInner>**](RangeInner.md)> | For fields of type 'reference' or 'multiselectreference' (user type 'Reference', 'User', or 'Multiple Reference'), provides the id of the form that this field references. For 'User', this reference is '{dbid}@users'. | [optional]
**lookup_configs** | Option<[**Vec<models::FormSchemaElementParameterLookup>**](FormSchemaElementParameterLookup.md)> | For fields of type 'reference', specifies the lookup configuration for the field. | [optional]
**form_id** | Option<**String**> | For fields of type 'subform' and 'reversereference', provides the id of the form/subform that this field references | [optional]
**field_id** | Option<**String**> | For fields of type 'reversereference', provides the id of the reference field on the form that this field references | [optional]
**capture_methods** | Option<**Vec<CaptureMethods>**> | For fields of type 'attachment', indicates which types of attachments can be added. (enum: CAMERA, SIGNATURE, FILE) | [optional]
**required_accuracy** | Option<**i32**> | For fields of type 'geopoint', indicates the accuracy required when automatically specifying location. | [optional]
**manual_entry_allowed** | Option<**bool**> | For fields of type 'geopoint', true when manual entry of location is allowed. | [optional]
**indentation_level** | Option<**i32**> | For fields of type 'section', indicates the level of indentation of the heading. | [optional]
**translation_config** | Option<[**models::FormSchemaElementParameterTranslation**](FormSchemaElementParameterTranslation.md)> | For fields of type 'FREE_TEXT', 'NARRATIVE' or 'calculated', the translation config specifies which other field this is a translation of, and into which language. | [optional]

[[Back to Model list]](../README.md#documentation-for-models) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to README]](../README.md)


