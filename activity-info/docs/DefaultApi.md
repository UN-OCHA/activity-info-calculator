# \DefaultApi

All URIs are relative to *https://www.activityinfo.org/resources*

Method | HTTP request | Description
------------- | ------------- | -------------
[**add_database_post**](DefaultApi.md#add_database_post) | **POST** /databases | Create a new database.
[**add_database_user_post**](DefaultApi.md#add_database_user_post) | **POST** /databases/{database_id}/users | Invite or add a new user to a database with a specific role.
[**add_form_post**](DefaultApi.md#add_form_post) | **POST** /databases/{database_id}/forms | Add a new form to a specific database.
[**delete_database_user_delete**](DefaultApi.md#delete_database_user_delete) | **DELETE** /databases/{database_id}/users/{user_id} | Remove a user's access to a specific database.
[**get_database_translations_get**](DefaultApi.md#get_database_translations_get) | **GET** /databases/{database_id}/dictionary/database/{language_code} | Fetch all database-level translations for a specific language.
[**get_database_tree_get**](DefaultApi.md#get_database_tree_get) | **GET** /databases/{database_id} | Fetch the full hierarchical tree structure of a database.
[**get_database_users_get**](DefaultApi.md#get_database_users_get) | **GET** /databases/{database_id}/users | List all users who have access to the specified database.
[**get_form_get**](DefaultApi.md#get_form_get) | **GET** /form/{form_id}/query | Query and retrieve all records for a specific form.
[**get_form_schema_get**](DefaultApi.md#get_form_schema_get) | **GET** /form/{form_id}/schema | Retrieve the design/schema (fields, types, formulas) for a specific form.
[**get_form_translations_get**](DefaultApi.md#get_form_translations_get) | **GET** /databases/{database_id}/dictionary/form/{form_id}/{language_code} | Retrieve all translated labels for a specific form and its fields.
[**get_form_tree_get**](DefaultApi.md#get_form_tree_get) | **GET** /form/{form_id}/tree | Fetch the form and all its related forms (references).
[**get_user_databases_get**](DefaultApi.md#get_user_databases_get) | **GET** /databases | List all databases the authenticated user has access to.
[**query_rows_post**](DefaultApi.md#query_rows_post) | **POST** /query/rows | Query form rows with formulas, filters, and sorting.
[**update_database_post**](DefaultApi.md#update_database_post) | **POST** /databases/{database_id} | Modify database-level settings (e.g., enabled languages).
[**update_database_translations_post**](DefaultApi.md#update_database_translations_post) | **POST** /databases/{database_id}/translations/{language_code} | Update global translations for a specific database.
[**update_database_user_role_post**](DefaultApi.md#update_database_user_role_post) | **POST** /databases/{database_id}/users/{user_id}/role | Modify the assigned role for an existing database user.
[**update_form_records_post**](DefaultApi.md#update_form_records_post) | **POST** /update | Bulk create, update, or delete records across one or more forms.
[**update_form_schema_post**](DefaultApi.md#update_form_schema_post) | **POST** /form/{form_id}/schema | Push a modified schema back to the server to update a form's design.
[**update_form_translations_post**](DefaultApi.md#update_form_translations_post) | **POST** /databases/translations/{database_id}/form/{form_id}/{language_code} | Apply new translations to a specific form and its fields.
[**user_preflight_post**](DefaultApi.md#user_preflight_post) | **POST** /databases/{database_id}/users/preflight | Check the status of a user's email before adding them to a database.



## add_database_post

> serde_json::Value add_database_post(add_database_dto)
Create a new database.

Create a new database.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**add_database_dto** | Option<[**AddDatabaseDto**](AddDatabaseDto.md)> |  |  |

### Return type

[**serde_json::Value**](serde_json::Value.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: application/json
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## add_database_user_post

> serde_json::Value add_database_user_post(database_id, add_database_user_dto)
Invite or add a new user to a database with a specific role.

Invite or add a new user to a database with a specific role.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | **String** |  | [required] |
**add_database_user_dto** | Option<[**AddDatabaseUserDto**](AddDatabaseUserDto.md)> |  |  |

### Return type

[**serde_json::Value**](serde_json::Value.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: application/json
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## add_form_post

> serde_json::Value add_form_post(database_id, add_form_dto)
Add a new form to a specific database.

Add a new form to a specific database.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | **String** |  | [required] |
**add_form_dto** | Option<[**AddFormDto**](AddFormDto.md)> |  |  |

### Return type

[**serde_json::Value**](serde_json::Value.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: application/json
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## delete_database_user_delete

> serde_json::Value delete_database_user_delete(database_id, user_id)
Remove a user's access to a specific database.

Remove a user's access to a specific database.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | **String** |  | [required] |
**user_id** | Option<**String**> |  | [required] |

### Return type

[**serde_json::Value**](serde_json::Value.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: Not defined
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## get_database_translations_get

> models::DatabaseTranslations get_database_translations_get(database_id, language_code)
Fetch all database-level translations for a specific language.

Fetch all database-level translations for a specific language.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | **String** |  | [required] |
**language_code** | **String** |  | [required] |

### Return type

[**models::DatabaseTranslations**](DatabaseTranslations.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: Not defined
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## get_database_tree_get

> models::DatabaseTree get_database_tree_get(database_id)
Fetch the full hierarchical tree structure of a database.

Fetch the full hierarchical tree structure of a database.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | **String** |  | [required] |

### Return type

[**models::DatabaseTree**](DatabaseTree.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: Not defined
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## get_database_users_get

> serde_json::Value get_database_users_get(database_id)
List all users who have access to the specified database.

List all users who have access to the specified database.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | **String** |  | [required] |

### Return type

[**serde_json::Value**](serde_json::Value.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: Not defined
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## get_form_get

> Vec<serde_json::Value> get_form_get(form_id)
Query and retrieve all records for a specific form.

Query and retrieve all records for a specific form.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**form_id** | **String** |  | [required] |

### Return type

[**Vec<serde_json::Value>**](serde_json::Value.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: Not defined
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## get_form_schema_get

> models::FormSchema get_form_schema_get(form_id)
Retrieve the design/schema (fields, types, formulas) for a specific form.

Retrieve the design/schema (fields, types, formulas) for a specific form.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**form_id** | **String** |  | [required] |

### Return type

[**models::FormSchema**](FormSchema.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: Not defined
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## get_form_translations_get

> serde_json::Value get_form_translations_get(database_id, form_id, language_code)
Retrieve all translated labels for a specific form and its fields.

Retrieve all translated labels for a specific form and its fields.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | **String** |  | [required] |
**form_id** | **String** |  | [required] |
**language_code** | **String** |  | [required] |

### Return type

[**serde_json::Value**](serde_json::Value.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: Not defined
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## get_form_tree_get

> models::FormTree get_form_tree_get(form_id)
Fetch the form and all its related forms (references).

Fetch the form and all its related forms (references).

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**form_id** | **String** |  | [required] |

### Return type

[**models::FormTree**](FormTree.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: Not defined
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## get_user_databases_get

> Vec<models::Database> get_user_databases_get()
List all databases the authenticated user has access to.

List all databases the authenticated user has access to.

### Parameters

This endpoint does not need any parameter.

### Return type

[**Vec<models::Database>**](Database.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: Not defined
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## query_rows_post

> Vec<std::collections::HashMap<String, serde_json::Value>> query_rows_post(query_rows_request)
Query form rows with formulas, filters, and sorting.

Queries records as rows using column expressions, optional filter formula, filter sets, and sorting.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**query_rows_request** | [**QueryRowsRequest**](QueryRowsRequest.md) |  | [required] |

### Return type

[**Vec<std::collections::HashMap<String, serde_json::Value>>**](std::collections::HashMap.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: application/json
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## update_database_post

> serde_json::Value update_database_post(database_id, update_database_dto)
Modify database-level settings (e.g., enabled languages).

Modify database-level settings (e.g., enabled languages).

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | **String** |  | [required] |
**update_database_dto** | Option<[**UpdateDatabaseDto**](UpdateDatabaseDto.md)> |  |  |

### Return type

[**serde_json::Value**](serde_json::Value.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: application/json
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## update_database_translations_post

> serde_json::Value update_database_translations_post(database_id, language_code, update_database_translations_dto)
Update global translations for a specific database.

Update global translations for a specific database.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | **String** |  | [required] |
**language_code** | **String** |  | [required] |
**update_database_translations_dto** | Option<[**UpdateDatabaseTranslationsDto**](UpdateDatabaseTranslationsDto.md)> |  |  |

### Return type

[**serde_json::Value**](serde_json::Value.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: application/json
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## update_database_user_role_post

> serde_json::Value update_database_user_role_post(database_id, user_id, update_database_user_role_dto)
Modify the assigned role for an existing database user.

Modify the assigned role for an existing database user.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | **String** |  | [required] |
**user_id** | **String** |  | [required] |
**update_database_user_role_dto** | Option<[**UpdateDatabaseUserRoleDto**](UpdateDatabaseUserRoleDto.md)> |  |  |

### Return type

[**serde_json::Value**](serde_json::Value.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: application/json
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## update_form_records_post

> update_form_records_post(update_form_records_dto)
Bulk create, update, or delete records across one or more forms.

Bulk create, update, or delete records across one or more forms.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**update_form_records_dto** | Option<[**UpdateFormRecordsDto**](UpdateFormRecordsDto.md)> |  |  |

### Return type

 (empty response body)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: application/json
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## update_form_schema_post

> serde_json::Value update_form_schema_post(form_id, form_schema)
Push a modified schema back to the server to update a form's design.

Push a modified schema back to the server to update a form's design.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**form_id** | **String** |  | [required] |
**form_schema** | Option<[**FormSchema**](FormSchema.md)> |  |  |

### Return type

[**serde_json::Value**](serde_json::Value.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: application/json
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## update_form_translations_post

> serde_json::Value update_form_translations_post(database_id, form_id, language_code, update_database_translations_dto)
Apply new translations to a specific form and its fields.

Apply new translations to a specific form and its fields.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | Option<**String**> |  | [required] |
**form_id** | Option<**String**> |  | [required] |
**language_code** | Option<**String**> |  | [required] |
**update_database_translations_dto** | Option<[**UpdateDatabaseTranslationsDto**](UpdateDatabaseTranslationsDto.md)> |  |  |

### Return type

[**serde_json::Value**](serde_json::Value.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: application/json
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## user_preflight_post

> models::UserPreflightResponse user_preflight_post(database_id, user_preflight_dto)
Check the status of a user's email before adding them to a database.

Check the status of a user's email before adding them to a database.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | **String** |  | [required] |
**user_preflight_dto** | Option<[**UserPreflightDto**](UserPreflightDto.md)> |  |  |

### Return type

[**models::UserPreflightResponse**](UserPreflightResponse.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: application/json
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)

