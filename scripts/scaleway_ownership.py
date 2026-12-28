"""Unique implementation owners. Source disposition is independent of SDK progress."""

from scaleway_source_fetch import InventoryError


def owner(entry: dict, op: dict) -> int | None:
    if entry["disposition"] != "supported":
        return None
    family, interface = entry["family"], entry["interface"]
    action = op["operation_id"]
    read = op["method"] in {"GET", "HEAD"}
    candidates = op["owner_candidates"]
    # The catalog groups NATS with MNQ. The reviewed implementation split
    # assigns the NATS interface to Kafka/NATS, not the SQS/SNS checkpoint.
    if family == "mnq":
        result = 52 if interface == "NatsApi" else 54
    elif len(candidates) == 1:
        result = candidates[0]
    elif family == "iam":
        identities = ("Group", "Application", "SSHKey", "User")
        result = 15 if any(element in action for element in identities) else 16
    elif family == "instance":
        result = 18 if read else (19 if entry["version"] == "v1" else 20)
    elif family in {"vpc", "ipam", "lb", "dedibox", "rdb"}:
        result = {"vpc": 30, "ipam": 30, "lb": 35, "dedibox": 39, "rdb": 46}[family] + int(not read)
    elif family == "baremetal":
        result = 38 if interface == "PrivateNetworkApi" or action == "UpdateIP" else 37
    elif family == "webhosting":
        result = 60 if interface in {"BackupApi", "HostingApi", "OfferApi"} else 61
    elif family in {"secret_manager", "key_manager"}:
        protected = {"AccessSecretVersion", "AccessSecretVersionByPath", "CreateSecretVersion",
                     "Decrypt", "Encrypt", "GenerateDataKey", "Sign", "UnwrapKey", "Verify", "WrapKey"}
        result = 69 if action in protected else 68
    elif family == "generative_apis" and interface == "Api":
        result = 71
    elif family == "generative_apis" and interface == "OpenaiApi":
        result = 73 if "/audio/" in op["path"] or "/batches" in op["path"] else 72
    else:
        raise InventoryError(f"unassigned checkpoint: {family}/{action}")
    if result not in candidates or not 14 <= result <= 74:
        raise InventoryError(f"invalid checkpoint assignment: {family}/{action}")
    return result


def operation_key(entry: dict, op: dict) -> str:
    return "/".join((entry["family"], entry["version"], entry["interface"], op["operation_id"]))


def locality(path: str) -> str:
    if "{region}" in path and "{zone}" in path:
        raise InventoryError("unreviewed mixed locality")
    return "region" if "{region}" in path else "zone" if "{zone}" in path else "global"
