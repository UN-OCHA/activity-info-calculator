# TranslationDictionary

## Properties

Name | Type | Description | Notes
------------ | ------------- | ------------- | -------------
**id** | [**models::TranslationDictionaryId**](TranslationDictionaryId.md) | The id of the dictionary | 
**version** | **i32** | The current version number of the dictionary. The version number is incremented each time the dictionary is updated. | 
**language** | **String** | The two-letter ISO 639-1 code for the language, e.g. 'en' for English. | 
**translated_strings** | [**Vec<models::TranslationString>**](TranslationString.md) | The list of translated strings. | 

[[Back to Model list]](../README.md#documentation-for-models) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to README]](../README.md)


