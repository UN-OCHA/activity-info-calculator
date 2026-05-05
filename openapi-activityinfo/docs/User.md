# User

## Properties

Name | Type | Description | Notes
------------ | ------------- | ------------- | -------------
**database_id** | **String** |  | 
**user_id** | **String** |  | 
**name** | **String** | The user's name, provided either when invited or by the user themselves after activating their account. | 
**email** | **String** | This user's email address. | 
**role** | [**models::UserRole**](UserRole.md) | This user's assigned role in the database. | 
**version** | Option<**i32**> | A monotonically-increasing version number. This version is incremented each time a change is made to the users permissions. | [optional]
**invite_date** | Option<**chrono::NaiveDate**> | The date on which the user was invited to this database. | [optional]
**invite_time** | Option<**f64**> |  | [optional]
**delivery_status** | Option<**DeliveryStatus**> |  (enum: UNKNOWN, OK, HARD_BOUNCE, SPAM_COMPLAINT, MANUAL_SUPPRESSION) | [optional]
**invite_accepted** | Option<**bool**> | True if the user has accepted the invitation to create an ActivityInfo account. | [optional]
**locked** | Option<**bool**> | True if this user's account has been locked following too many failed authentication attempts. | [optional]
**user_license_type** | Option<**UserLicenseType**> | The type of user license required for this user, in this database. (enum: NONE, BASIC, FULL) | [optional]
**last_login_date** | Option<**chrono::NaiveDate**> | Date of last login on the platform. | [optional]
**last_login_time** | Option<**f64**> |  | [optional]
**activation_status** | Option<**ActivationStatus**> | The user's current account status. (enum: NO_ACCOUNT, PENDING, ACTIVE, INACTIVE, CLOSED) | [optional]

[[Back to Model list]](../README.md#documentation-for-models) [[Back to API list]](../README.md#documentation-for-api-endpoints) [[Back to README]](../README.md)


