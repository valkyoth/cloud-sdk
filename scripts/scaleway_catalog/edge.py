"""C34: require complete Edge controls where the wire schema omits required."""

REQUIRED = {
    "edge_services/v1beta1/Api/AddRouteRules": "route_rules",
    "edge_services/v1beta1/Api/CheckLBOrigin": "lb",
    "edge_services/v1beta1/Api/CreateCacheStage": "fallback_ttl",
    "edge_services/v1beta1/Api/CreateWafStage": "mode paranoia_level backend_stage_id",
    "edge_services/v1beta1/Api/SelectPlan": "project_id plan_name",
    "edge_services/v1beta1/Api/SetRouteRules": "route_rules",
}
