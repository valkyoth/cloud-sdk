"""C41 Apple silicon fields in addition to OpenAPI and SDK-backed operands."""

# No implicit profile, random name or unbounded order. The server type and
# diagnostic server_id already come from the SDK-backed presence review.
# An omitted OS, bandwidth or commitment is resolved against reviewed evidence
# at preparation, not by inserting guessed values into the JSON body.
REQUIRED: dict[str, str] = {
    "apple_silicon/v1alpha1/Api/CreateServer": "name project_id",
    "apple_silicon/v1alpha1/Api/BatchCreateServers": "project_id requests",
    "apple_silicon/v1alpha1/Api/UpdateRunnerConfigurationStatus": "runner_errors",
}
