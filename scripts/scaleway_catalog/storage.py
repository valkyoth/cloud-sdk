"""Block Storage review: do not inherit an implicit target project or default object."""

REQUIRED = {
    f"block/{version}/Api/{action}": fields
    for version in ("v1", "v1alpha1")
    for action, fields in {
        "CreateSnapshot": "volume_id project_id",
        "ImportSnapshotFromObjectStorage": "bucket key name project_id",
        "ExportSnapshotToObjectStorage": "bucket key",
    }.items()
}
REQUIRED["block/v1alpha1/Api/ImportSnapshotFromS3"] = "bucket key name project_id"
