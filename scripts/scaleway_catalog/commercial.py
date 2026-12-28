"""Commercial payload requirements missing from the locked public schemas."""

# Partner v1's examples and the three non-pointer, non-omitempty JSON fields
# in Go 38737a87 RequestAdminRoleRequest agree. Never invite with defaults.
# Lock and unlock deliberately have empty JSON bodies. RedeemCoupon has
# required query parameters only. Billing v2 is the SDK projection, which
# already records its required fields and exclusive notification channels.
REQUIRED = {
    "partner/v1/Api/RequestAdminRole": "username email password",
}
