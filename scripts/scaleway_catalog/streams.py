"""C52: make consequential choices explicit, without widening the source schema."""

# Kafka CreateCluster also requires version/node_amount/node_type in the schema.
# Require deliberate project placement, storage, network and initial user; never
# let absent input select a default billable shape or an unusable login.
# NATS credentials grant full account access. Require named credentials for
# independent rotation/revocation; nats_account_id is already source-required.
REQUIRED = {
    "kafka/v1alpha1/Api/CreateCluster": (
        "project_id name volume endpoints user_name password"
    ),
    "kafka/v1alpha1/Api/UpdateUser": "password",
    "mnq/v1beta1/NatsApi/CreateNatsAccount": "name project_id",
    "mnq/v1beta1/NatsApi/UpdateNatsAccount": "name",
    "mnq/v1beta1/NatsApi/CreateNatsCredentials": "name",
}
