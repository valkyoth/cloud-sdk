"""Never rely on an implicit project or ambient permissions when provisioning MNQ."""

REQUIRED = {
    f"mnq/v1beta1/{protocol}Api/{verb}{protocol}{suffix}": fields
    for protocol in ("Sns", "Sqs")
    for verb, suffix, fields in (
        ("Activate", "", "project_id"),
        ("Deactivate", "", "project_id"),
        ("Create", "Credentials", "permissions"),
    )
}
