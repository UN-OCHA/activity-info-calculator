# QueryRowsRequest

## Properties

Name | Type | Description | Notes
------------ | ------------- | ------------- | -------------
**row_sources** | Option<[**Vec<models::QueryRowsRowSource>**](QueryRowsRowSource.md)> |  | [optional]
**form_id** | Option<**String**> |  | [optional]
**columns** | [**Vec<models::QueryRowsColumn>**](QueryRowsColumn.md) |  | 
**filter** | Option<**String**> |  | [optional]
**filter_sets** | Option<[**Vec<models::QueryRowsFilterSet>**](QueryRowsFilterSet.md)> |  | [optional]
**sort** | Option<[**Vec<models::QueryRowsSort>**](QueryRowsSort.md)> |  | [optional]
**truncate_strings** | Option<**bool**> |  | [optional]
**validation** | Option<**std::collections::HashMap<String, serde_json::Value>**> |  | [optional]
**drafts** | Option<**String**> |  | [optional]

[[Back to Model list]](../README.md#documentation-for-models) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to README]](../README.md)


