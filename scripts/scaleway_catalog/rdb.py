"""Required RDB request fields in addition to OpenAPI and SDK decisions."""

# Retain a caller-selected name to reconcile a billable create. Never guess
# the exposure of a new endpoint, request an unbounded daily log export,
# or turn a named purge into an unscoped one.
# The remaining choices and PATCH dependencies need actual values in Rust.
REQUIRED: dict[str, str] = {
    "rdb/v1/Api/CreateInstance": "name",
    "rdb/v1/Api/CreateEndpoint": "endpoint_spec",
    "rdb/v1/Api/PrepareInstanceLogs": "start_date end_date",
    "rdb/v1/Api/PurgeInstanceLogs": "log_name",
}
