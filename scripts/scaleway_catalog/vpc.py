"""Reviewed C31 additions to the VPC v2 and IPAM v1 body constructors."""

# Never infer the allocation set, target of a move, peering endpoints or
# destination prefix. The choice of next hop is checked separately. Do not
# silently enable Object Storage access for an unspecified network selection.
REQUIRED = {
    "ipam/v1/Api/MoveIP": "to_resource",
    "ipam/v1/Api/ReleaseIPSet": "ip_ids",
    "vpc/v2/Api/CreateRoute": "vpc_id destination",
    "vpc/v2/Api/CreateVPCConnector": "vpc_id target_vpc_id",
    "vpc/v2/Api/EnableObjectStoragePrivateAccess": "private_network_ids",
}
