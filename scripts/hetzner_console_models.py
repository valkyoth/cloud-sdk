"""Reviewed Console operation roots and ID constraints missing from upstream properties."""

from typing import Any


CONSOLE_MODEL_OPERATIONS = {
    "list_inference_models": ("inference_models", "inference_model"),
    "get_inference_model": ("inference_model", "inference_model"),
    "list_inference_token_types": ("inference_token_types", "inference_token_type"),
    "get_inference_token_type": ("inference_token_type", "inference_token_type"),
    "list_inference_token_models": ("models", "inference_token_model"),
    "list_inference_tokens": ("inference_tokens", "inference_token"),
    "get_inference_token": ("inference_token", "inference_token"),
    "create_inference_token": ("inference_token", "inference_token"),
    "update_inference_token": ("inference_token", "inference_token"),
    "list_storage_boxes": ("storage_boxes", "storage_box"),
    "create_storage_box": ("storage_box", "storage_box"),
    "get_storage_box": ("storage_box", "storage_box"),
    "update_storage_box": ("storage_box", "storage_box"),
    "list_storage_box_types": ("storage_box_types", "storage_box_type"),
    "get_storage_box_type": ("storage_box_type", "storage_box_type"),
    "list_storage_box_snapshots": ("snapshots", "storage_box_snapshot"),
    "get_storage_box_snapshot": ("snapshot", "storage_box_snapshot"),
    "update_storage_box_snapshot": ("snapshot", "storage_box_snapshot"),
    "create_storage_box_snapshot": (
        "snapshot",
        "storage_box_snapshot_reference",
    ),
    "list_storage_box_subaccounts": ("subaccounts", "storage_box_subaccount"),
    "get_storage_box_subaccount": ("subaccount", "storage_box_subaccount"),
    "update_storage_box_subaccount": ("subaccount", "storage_box_subaccount"),
    "create_storage_box_subaccount": (
        "subaccount",
        "storage_box_subaccount_reference",
    ),
}


def complete_inference_ids(schema: dict[str, Any]) -> None:
    """Console requires id without declaring its property; examples use resource IDs."""
    properties = schema.get("properties", {})
    for key in set(schema.get("required", [])) - properties.keys():
        if key not in {"id", "inference_token"}:
            raise ValueError(f"unknown inference required property without a schema: {key}")
        properties[key] = {"type": "integer", "minimum": 1, "maximum": 9007199254740991}
        schema["properties"] = properties
    for child in (*properties.values(), *schema.get("allOf", [])):
        complete_inference_ids(child)
