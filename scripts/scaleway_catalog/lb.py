"""Zoned LB presence decisions beyond OpenAPI and the reviewed SDK supplement."""

# A route without a selector and a replacement ACL without a predicate are
# ambiguous traffic policies. CreateAcl.match and route IDs are SDK-reviewed.
# Select a commercial offer and explicitly accept or decline the default
# flexible public IPv4 allocation. Conditional alternatives stay in Rust.
REQUIRED: dict[str, str] = {
    "lb/v1/ZonedApi/CreateLb": "assign_flexible_ip type",
    "lb/v1/ZonedApi/CreateRoute": "match",
    "lb/v1/ZonedApi/UpdateRoute": "match",
    "lb/v1/ZonedApi/UpdateAcl": "match",
}
