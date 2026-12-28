"""Additional reviewed serverless constructor operands, keyed by wire identity."""

REQUIRED = {
    # C43. Bind the namespace to the selected project, make exposure explicit
    # instead of accepting the public default, and disallow perpetual tokens.
    "functions/v1beta1/Api/CreateNamespace": "name project_id",
    "functions/v1beta1/Api/CreateFunction": "privacy",
    "functions/v1beta1/Api/CreateToken": "expires_at",
    # C44. Image provenance and exposure are explicit. The beta API uses
    # registry_image, while v1 already requires image in its public schema.
    "containers/v1beta1/Api/CreateNamespace": "name project_id",
    "containers/v1beta1/Api/CreateContainer": "registry_image privacy",
    "containers/v1beta1/Api/CreateToken": "expires_at",
    "containers/v1/Api/CreateContainer": "privacy",
    "containers/v1/Api/CreateTrigger": "destination_config",
    # C45. Bound duration and repetitions explicitly. Alpha2 has a
    # separate recurring trigger resource in addition to definition cron.
    "serverless_jobs/v1alpha1/Api/CreateJobDefinition": "job_timeout",
    "serverless_jobs/v1alpha2/Api/CreateJobDefinition": "job_timeout",
    "serverless_jobs/v1alpha1/Api/StartJobDefinition": "replicas",
    "serverless_jobs/v1alpha2/Api/StartJobDefinition": "replicas",
    "serverless_jobs/v1alpha2/Api/CreateTrigger": "cron_config",
}
