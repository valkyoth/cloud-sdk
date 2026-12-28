"""Reviewed InterLink v1beta1 and Site-to-Site VPN v1alpha1 bodies."""

# Concrete booleans in public examples and SDK 12bf62ae: never inherit
# an IP family or a propagation decision. Require a project even where
# the SDK can fall back to a configured default. Runtime checks enforce
# the choices of provider, tunnel family, BGP peer and policy.
REQUIRED = {
    "interlink/v1beta1/Api/CreateLink": "project_id name pop_id bandwidth_mbps",
    "interlink/v1beta1/Api/CreateRoutingPolicy": "project_id name is_ipv6",
    "s2s_vpn/v1alpha1/Api/CreateRoutingPolicy": "project_id name is_ipv6",
    "s2s_vpn/v1alpha1/Api/CreateConnection": (
        "project_id name is_ipv6 initiation_policy ikev2_ciphers esp_ciphers "
        "enable_route_propagation vpn_gateway_id customer_gateway_id"
    ),
    "s2s_vpn/v1alpha1/Api/CreateCustomerGateway": "project_id name asn",
    "s2s_vpn/v1alpha1/Api/CreateVpnGateway": (
        "project_id name gateway_type private_network_id"
    ),
    "s2s_vpn/v1alpha1/Api/ChangeConnectionPsk": "secret",
}
