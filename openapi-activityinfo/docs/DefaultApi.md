# \DefaultApi

All URIs are relative to *https://www.activityinfo.org/resources*

Method | HTTP request | Description
------------- | ------------- | -------------
[**add_database**](DefaultApi.md#add_database) | **POST** /databases | Add Database
[**add_database_user**](DefaultApi.md#add_database_user) | **POST** /databases/{database_id}/users | Add Database User
[**add_form**](DefaultApi.md#add_form) | **POST** /databases/{database_id}/forms | Add Form
[**audit_database**](DefaultApi.md#audit_database) | **POST** /databases/{database_id}/audit | Audit Database
[**delete_database**](DefaultApi.md#delete_database) | **DELETE** /databases/{database_id} | Delete Database
[**delete_database_user**](DefaultApi.md#delete_database_user) | **DELETE** /databases/{database_id}/users/{user_id} | Delete Database User
[**get_database_translations**](DefaultApi.md#get_database_translations) | **GET** /databases/{database_id}/dictionary/database/{language_code} | Get Database Translations
[**get_database_tree**](DefaultApi.md#get_database_tree) | **GET** /databases/{database_id} | Get Database Tree
[**get_database_users**](DefaultApi.md#get_database_users) | **GET** /databases/{database_id}/users | Get Database Users
[**get_form_records**](DefaultApi.md#get_form_records) | **GET** /form/{form_id}/query | Get Form Records
[**get_form_schema**](DefaultApi.md#get_form_schema) | **GET** /form/{form_id}/schema | Get Form Schema
[**get_form_translations**](DefaultApi.md#get_form_translations) | **GET** /databases/{database_id}/dictionary/form/{form_id}/{language_code} | Get Form Translations
[**get_form_tree**](DefaultApi.md#get_form_tree) | **GET** /form/{form_id}/tree | Get Form Tree
[**get_job_status**](DefaultApi.md#get_job_status) | **GET** /jobs/{job_id} | Get Job Status
[**get_user_databases**](DefaultApi.md#get_user_databases) | **GET** /databases | Get User Databases
[**preflight_database_user**](DefaultApi.md#preflight_database_user) | **POST** /databases/{database_id}/users/preflight | Preflight Database User
[**query_rows**](DefaultApi.md#query_rows) | **POST** /query/rows | Query Rows
[**stage_import_direct**](DefaultApi.md#stage_import_direct) | **POST** /imports/stage/direct | Stage Import Direct
[**start_job**](DefaultApi.md#start_job) | **POST** /jobs | Start Job
[**update_database**](DefaultApi.md#update_database) | **POST** /databases/{database_id} | Update Database
[**update_database_translations**](DefaultApi.md#update_database_translations) | **POST** /databases/{database_id}/translations/{language_code} | Update Database Translations
[**update_database_user_role**](DefaultApi.md#update_database_user_role) | **POST** /databases/{database_id}/users/{user_id}/role | Update Database User Role
[**update_form_records**](DefaultApi.md#update_form_records) | **POST** /update | Update Form Records
[**update_form_schema**](DefaultApi.md#update_form_schema) | **POST** /form/{form_id}/schema | Update Form Schema
[**update_form_schema_translations**](DefaultApi.md#update_form_schema_translations) | **POST** /form/{form_id}/schema/translations/{language_code} | Update Form Schema Translations



## add_database

> models::Database add_database(add_database_request)
Add Database

Create a new database.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**add_database_request** | Option<[**AddDatabaseRequest**](AddDatabaseRequest.md)> |  |  |

### Return type

[**models::Database**](Database.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: application/json
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## add_database_user

> models::User add_database_user(database_id, add_user_request)
Add Database User

Invite or add a new user to a database with a specific role.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | **String** |  | [required] |
**add_user_request** | Option<[**AddUserRequest**](AddUserRequest.md)> |  |  |

### Return type

[**models::User**](User.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: application/json
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## add_form

> models::AddUpdateFormResponse add_form(database_id, add_form_request)
Add Form

Add a new form to a specific database.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | **String** |  | [required] |
**add_form_request** | Option<[**AddFormRequest**](AddFormRequest.md)> |  |  |

### Return type

[**models::AddUpdateFormResponse**](AddUpdateFormResponse.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: application/json
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## audit_database

> models::DatabaseAudit audit_database(database_id, audit_database_request)
Audit Database

Gets entries from the database's audit log.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | **String** |  | [required] |
**audit_database_request** | Option<[**AuditDatabaseRequest**](AuditDatabaseRequest.md)> |  |  |

### Return type

[**models::DatabaseAudit**](DatabaseAudit.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: application/json
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## delete_database

> String delete_database(database_id)
Delete Database

Deletes a database and all the forms and records contained therein. Only the owner of a database may delete a database.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | **String** |  | [required] |

### Return type

**String**

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: Not defined
- **Accept**: text/plain, application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## delete_database_user

> String delete_database_user(database_id, user_id)
Delete Database User

Remove a user's access to a specific database.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | **String** |  | [required] |
**user_id** | **String** |  | [required] |

### Return type

**String**

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: Not defined
- **Accept**: text/plain, application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## get_database_translations

> models::TranslationDictionary get_database_translations(database_id, language_code)
Get Database Translations

Fetch all database-level translations for a specific language.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | **String** |  | [required] |
**language_code** | **String** |  | [required] |

### Return type

[**models::TranslationDictionary**](TranslationDictionary.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: Not defined
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## get_database_tree

> models::Database get_database_tree(database_id)
Get Database Tree

Fetch the full hierarchical tree structure of a database.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | **String** |  | [required] |

### Return type

[**models::Database**](Database.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: Not defined
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## get_database_users

> Vec<models::User> get_database_users(database_id)
Get Database Users

List all users who have access to the specified database.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | **String** |  | [required] |

### Return type

[**Vec<models::User>**](User.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: Not defined
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## get_form_records

> Vec<std::collections::HashMap<String, serde_json::Value>> get_form_records(form_id)
Get Form Records

Query and retrieve all records for a specific form.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**form_id** | **String** |  | [required] |

### Return type

[**Vec<std::collections::HashMap<String, serde_json::Value>>**](std::collections::HashMap.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: Not defined
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## get_form_schema

> models::FormSchema get_form_schema(form_id)
Get Form Schema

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


## get_form_translations

> models::TranslationDictionary get_form_translations(database_id, form_id, language_code)
Get Form Translations

Retrieve all translated labels for a specific form and its fields.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | **String** |  | [required] |
**form_id** | **String** |  | [required] |
**language_code** | **String** |  | [required] |

### Return type

[**models::TranslationDictionary**](TranslationDictionary.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: Not defined
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## get_form_tree

> models::FormTree get_form_tree(form_id)
Get Form Tree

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


## get_job_status

> models::JobStatus get_job_status(job_id)
Get Job Status

Retrieves the status of a long-running job

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**job_id** | **String** |  | [required] |

### Return type

[**models::JobStatus**](JobStatus.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: Not defined
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## get_user_databases

> Vec<models::GetDatabasesResponse> get_user_databases()
Get User Databases

Gets all the databases that the authenticated user owns, or that have been shared with the authenticated user.

### Parameters

This endpoint does not need any parameter.

### Return type

[**Vec<models::GetDatabasesResponse>**](GetDatabasesResponse.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: Not defined
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## preflight_database_user

> models::UserPreflightResponse preflight_database_user(database_id, add_user_request)
Preflight Database User

Check the status of a user's email before adding them to a database.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | **String** |  | [required] |
**add_user_request** | Option<[**AddUserRequest**](AddUserRequest.md)> |  |  |

### Return type

[**models::UserPreflightResponse**](UserPreflightResponse.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: application/json
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## query_rows

> Vec<std::collections::HashMap<String, serde_json::Value>> query_rows(query_rows_request)
Query Rows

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


## stage_import_direct

> models::StageImportResponse stage_import_direct()
Stage Import Direct

Creates a direct upload staging slot and returns an upload URL and import id.

### Parameters

This endpoint does not need any parameter.

### Return type

[**models::StageImportResponse**](StageImportResponse.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: Not defined
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## start_job

> models::JobStatus start_job(job_request)
Start Job

Starts a new long-running job

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**job_request** | Option<[**JobRequest**](JobRequest.md)> |  |  |

### Return type

[**models::JobStatus**](JobStatus.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: application/json, multipart/form-data
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## update_database

> models::Database update_database(database_id, update_database_request)
Update Database

Modify database-level settings (e.g., enabled languages).

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | **String** |  | [required] |
**update_database_request** | Option<[**UpdateDatabaseRequest**](UpdateDatabaseRequest.md)> |  |  |

### Return type

[**models::Database**](Database.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: application/json
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## update_database_translations

> models::MessageResponse update_database_translations(database_id, language_code, update_translations_request)
Update Database Translations

Update global translations for a specific database.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | **String** |  | [required] |
**language_code** | **String** |  | [required] |
**update_translations_request** | Option<[**UpdateTranslationsRequest**](UpdateTranslationsRequest.md)> |  |  |

### Return type

[**models::MessageResponse**](MessageResponse.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: application/json
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## update_database_user_role

> models::User update_database_user_role(database_id, user_id, update_user_request)
Update Database User Role

Modify the assigned role for an existing database user.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**database_id** | **String** |  | [required] |
**user_id** | **String** |  | [required] |
**update_user_request** | Option<[**UpdateUserRequest**](UpdateUserRequest.md)> |  |  |

### Return type

[**models::User**](User.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: application/json
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## update_form_records

> update_form_records(record_update_request)
Update Form Records

Bulk create, update, or delete records across one or more forms.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**record_update_request** | Option<[**RecordUpdateRequest**](RecordUpdateRequest.md)> |  |  |

### Return type

 (empty response body)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: application/json
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## update_form_schema

> models::AddUpdateFormResponse update_form_schema(form_id, form_schema)
Update Form Schema

Push a modified schema back to the server to update a form's design.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**form_id** | **String** |  | [required] |
**form_schema** | Option<[**FormSchema**](FormSchema.md)> |  |  |

### Return type

[**models::AddUpdateFormResponse**](AddUpdateFormResponse.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: application/json
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)


## update_form_schema_translations

> models::MessageResponse update_form_schema_translations(form_id, language_code, update_translations_request)
Update Form Schema Translations

Apply new translations to a specific form and its fields.

### Parameters


Name | Type | Description  | Required | Notes
------------- | ------------- | ------------- | ------------- | -------------
**form_id** | **String** |  | [required] |
**language_code** | **String** |  | [required] |
**update_translations_request** | Option<[**UpdateTranslationsRequest**](UpdateTranslationsRequest.md)> |  |  |

### Return type

[**models::MessageResponse**](MessageResponse.md)

### Authorization

[bearerAuth](../README.md#bearerAuth)

### HTTP request headers

- **Content-Type**: application/json
- **Accept**: application/json

[[Back to top]](#) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to Model list]](../README.md#documentation-for-models) [[Back to README]](../README.md)

