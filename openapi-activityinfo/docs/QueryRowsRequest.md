# QueryRowsRequest

## Properties

Name | Type | Description | Notes
------------ | ------------- | ------------- | -------------
**row_sources** | [**Vec<models::QuerySource>**](QuerySource.md) | Exactly one RowSource is required. | 
**form_id** | Option<**String**> | CUID of the root form to query. This is deprecated in favour of rowSources | [optional]
**columns** | [**Vec<models::QueryColumn>**](QueryColumn.md) | The list of columns to retrieve | 
**filter** | Option<**String**> | A boolean-valued ActivityInfo formula to filter the records included in this query. Resulting rows must match both the filter formula, if provided, and all the provided filterSets. Filter sets are more efficient than formulas when you have a large number of values. | [optional]
**filter_sets** | Option<[**Vec<models::QueryFilterSet>**](QueryFilterSet.md)> | Set-based filters to apply to records returned by the query, each of which is a pair of a formula and a set of values to include. Resulting rows must match both the filter formula, if provided, and all the provided filterSets. Filter sets are more efficient than formulas when you have a large number of values. | [optional]
**sort** | Option<[**Vec<models::QuerySort>**](QuerySort.md)> | Sort instructions specified with a formula and a direction. Only one sort instruction can be specified, so sorting on multiple columns must be done with a single formula expression. | [optional]
**truncate_strings** | Option<**bool**> |  | [optional]
**validation** | Option<**std::collections::HashMap<String, serde_json::Value>**> |  | [optional]
**drafts** | Option<**String**> |  | [optional]
**tags** | Option<**Vec<String>**> |  | [optional]

[[Back to Model list]](../README.md#documentation-for-models) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to README]](../README.md)


