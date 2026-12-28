"""C70: explicit local limits in addition to the public and SDK requirements."""

# No implicit project or empty model upload. Do not rely on provider timing
# defaults for a paid job or session. Other updates and alternatives depend
# on the selected action and independently observed state.
REQUIRED: dict[str, str] = {
    "qaas/v1alpha1/Api/CreateJob": "max_duration",
    "qaas/v1alpha1/Api/CreateModel": "project_id payload",
    "qaas/v1alpha1/Api/CreateSession": "max_duration",
}
