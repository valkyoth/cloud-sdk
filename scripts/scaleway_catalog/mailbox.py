"""C63: explicit Mailbox ownership, routing and billing operands."""

# The public document does not use a JSON required array. Require the
# entire batch and an affirmative term, not just the domain. Individual
# entries and nullable, partial updates are checked by the runtime.
# A forwarding replacement has a single operand; deletion is a separate
# operation. Unlike an alias description it cannot be cleared with null.
REQUIRED = {
    "mailbox/v1alpha1/Api/BatchCreateMailboxes": "mailboxes domain_id subscription_period",
    "mailbox/v1alpha1/Api/CreateAlias": "local_part mailbox_id",
    "mailbox/v1alpha1/Api/CreateDomain": "project_id name",
    "mailbox/v1alpha1/Api/CreateForwarding": "mailbox_id email",
    "mailbox/v1alpha1/Api/UpdateForwarding": "email",
}
