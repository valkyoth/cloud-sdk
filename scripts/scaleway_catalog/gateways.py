"""Required Public Gateway v2 bodies, in addition to schema declarations."""

# Compare vpcgw/v2 at 12bf62ae with the OpenAPI examples. The concrete
# network and access booleans must not silently acquire service defaults.
# Omitted IPAM/public IP choices allow allocation. Upgrade {} updates
# software only; refresh is also an intentional empty JSON object.
REQUIRED = {
    "vpc_gw/v2/Api/CreateGateway": "project_id name type enable_smtp enable_bastion",
    "vpc_gw/v2/Api/CreateGatewayNetwork": (
        "gateway_id private_network_id enable_masquerade push_default_route"
    ),
    "vpc_gw/v2/Api/CreateIP": "project_id",
    "vpc_gw/v2/Api/AddBastionAllowedIPs": "ip_range",
    "vpc_gw/v2/Api/SetBastionAllowedIPs": "ip_ranges",
    "vpc_gw/v2/Api/CreatePatRule": "gateway_id public_port private_ip private_port protocol",
    "vpc_gw/v2/Api/SetPatRules": "gateway_id",
}
