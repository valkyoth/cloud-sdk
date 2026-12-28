"""C15: require explicit IAM organization and connection/MFA evidence."""

REQUIRED = {
    "iam/v1alpha1/Api/CreateApplication": "organization_id",
    "iam/v1alpha1/Api/JoinUserConnection": "token",
    "iam/v1alpha1/Api/RemoveUserConnection": "target_user_id",
    "iam/v1alpha1/Api/ValidateUserMFAOTP": "one_time_password",
}
