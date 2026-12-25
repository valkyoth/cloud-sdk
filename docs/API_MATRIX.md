# Hetzner API Matrix

Status: source lock introduced in `v0.2.0`; all non-deprecated request models
implemented in `v0.26.0`, prepared-request coverage completed in `v0.30.0`,
checked success/error response coverage completed in `v0.31.0`, and complete
parameter-level request fidelity added in `v0.96.0`.

Sources:

- Cloud and DNS: <https://docs.hetzner.cloud/cloud.spec.json>
- Console Storage and Inference: <https://docs.hetzner.cloud/hetzner.spec.json>
- Robot Webservice: <https://robot.hetzner.com/doc/webservice/en.html>

OpenAPI sources retrieved: 2026-12-01.
Robot source retrieved: 2026-08-14.
Total OpenAPI source-locked operations: 232 (`cloud`: 190, `hetzner`: 42).
Request coverage: 219 non-deprecated operations implemented; 13 deprecated
operations deferred.
Parameter coverage: all 460 path/query declarations are inventoried; all 240
active query declarations across 52 operations are executable through the
operation-bound source query, while four deprecated Data Center query rows are
explicit exclusions. All 93 active request-body operations remain typed.

## Matrix Rules

- Pagination is `yes` when an operation exposes both `page` and `per_page` query parameters.
- Sorting is `yes` when an operation exposes a `sort` query parameter.
- Action behavior is `action-list`, `action-get`, `resource-action-get`, `starts-action`, or `none`.
- Deprecated operations are kept in the matrix for drift tracking, but implementation status is `deferred-deprecated` until the SDK has an explicit compatibility policy.
- `SourceLockedQuery` is generated from the parameter lock and provides the
  complete repeated-value fallback when a convenience request exposes only a
  common single-value shortcut. Metrics `type` is the reviewed comma-separated
  prose exception; ordinary arrays use repeated form parameters.
- Status records request-model coverage. Prepared endpoints and request bodies are independently enforced by `scripts/check_prepared_operation_coverage.py`.
- Success status, response family, root key, required fields, and checked decoder coverage are independently enforced by `scripts/check_response_operation_coverage.py` and the fetched API drift gate.
- Non-deprecated operations must have an `implemented` request status. The release gate rejects planned or deferred active operations.

## Owner Modules

| Group | Owner module |
| --- | --- |
| Actions | `cloud_sdk_hetzner::actions` |
| Certificate Actions | `cloud_sdk_hetzner::security::certificates` |
| Certificates | `cloud_sdk_hetzner::security::certificates` |
| Data Centers | `cloud_sdk_hetzner::cloud::pricing` |
| Firewall Actions | `cloud_sdk_hetzner::cloud::firewalls` |
| Firewalls | `cloud_sdk_hetzner::cloud::firewalls` |
| Floating IP Actions | `cloud_sdk_hetzner::cloud::networks` |
| Floating IPs | `cloud_sdk_hetzner::cloud::networks` |
| ISOs | `cloud_sdk_hetzner::cloud::images` |
| Image Actions | `cloud_sdk_hetzner::cloud::images` |
| Images | `cloud_sdk_hetzner::cloud::images` |
| Load Balancer Actions | `cloud_sdk_hetzner::cloud::load_balancers` |
| Load Balancer Types | `cloud_sdk_hetzner::cloud::load_balancers` |
| Load Balancers | `cloud_sdk_hetzner::cloud::load_balancers` |
| Locations | `cloud_sdk_hetzner::cloud::pricing` |
| Network Actions | `cloud_sdk_hetzner::cloud::networks` |
| Networks | `cloud_sdk_hetzner::cloud::networks` |
| Placement Groups | `cloud_sdk_hetzner::cloud::servers` |
| Pricing | `cloud_sdk_hetzner::cloud::pricing` |
| Primary IP Actions | `cloud_sdk_hetzner::cloud::networks` |
| Primary IPs | `cloud_sdk_hetzner::cloud::networks` |
| SSH Keys | `cloud_sdk_hetzner::security::ssh_keys` |
| Server Actions | `cloud_sdk_hetzner::cloud::servers` |
| Server Types | `cloud_sdk_hetzner::cloud::pricing` |
| Servers | `cloud_sdk_hetzner::cloud::servers` |
| Storage Box Actions | `cloud_sdk_hetzner::storage::storage_boxes` |
| Storage Box Snapshots | `cloud_sdk_hetzner::storage::storage_boxes` |
| Storage Box Subaccount Actions | `cloud_sdk_hetzner::storage::storage_boxes` |
| Storage Box Subaccounts | `cloud_sdk_hetzner::storage::storage_boxes` |
| Storage Box Types | `cloud_sdk_hetzner::storage::storage_boxes` |
| Storage Boxes | `cloud_sdk_hetzner::storage::storage_boxes` |
| Inference Models, Inference Token Types, Inference Tokens | `cloud_sdk_hetzner::inference` |
| Volume Actions | `cloud_sdk_hetzner::cloud::volumes` |
| Volumes | `cloud_sdk_hetzner::cloud::volumes` |
| Zone Actions | `cloud_sdk_hetzner::dns::zones` |
| Zone RRSet Actions | `cloud_sdk_hetzner::dns::rrsets` |
| Zone RRSets | `cloud_sdk_hetzner::dns::rrsets` |
| Zones | `cloud_sdk_hetzner::dns::zones` |

## Operations

| API | Group | Method | Path | Operation | Owner | Pagination | Sorting | Action | Deprecated | Status |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| cloud | Actions | GET | `/actions` | `get_actions` | `cloud_sdk_hetzner::actions` | no | no | action-list | no | implemented-v0.26 |
| cloud | Actions | GET | `/actions/{id}` | `get_action` | `cloud_sdk_hetzner::actions` | no | no | action-get | no | implemented-v0.26 |
| cloud | Certificate Actions | GET | `/certificates/actions` | `list_certificates_actions` | `cloud_sdk_hetzner::security::certificates` | yes | yes | action-list | no | implemented-v0.26 |
| cloud | Certificate Actions | GET | `/certificates/actions/{id}` | `get_certificates_action` | `cloud_sdk_hetzner::security::certificates` | no | no | action-get | no | implemented-v0.26 |
| cloud | Certificate Actions | GET | `/certificates/{id}/actions` | `list_certificate_actions` | `cloud_sdk_hetzner::security::certificates` | yes | yes | action-list | no | implemented-v0.26 |
| cloud | Certificate Actions | POST | `/certificates/{id}/actions/retry` | `retry_certificate` | `cloud_sdk_hetzner::security::certificates` | no | no | starts-action | no | implemented |
| cloud | Certificate Actions | GET | `/certificates/{id}/actions/{action_id}` | `get_certificate_action` | `cloud_sdk_hetzner::security::certificates` | no | no | resource-action-get | yes | deferred-deprecated |
| cloud | Certificates | GET | `/certificates` | `list_certificates` | `cloud_sdk_hetzner::security::certificates` | yes | yes | none | no | implemented |
| cloud | Certificates | POST | `/certificates` | `create_certificate` | `cloud_sdk_hetzner::security::certificates` | no | no | none | no | implemented |
| cloud | Certificates | DELETE | `/certificates/{id}` | `delete_certificate` | `cloud_sdk_hetzner::security::certificates` | no | no | none | no | implemented |
| cloud | Certificates | GET | `/certificates/{id}` | `get_certificate` | `cloud_sdk_hetzner::security::certificates` | no | no | none | no | implemented |
| cloud | Certificates | PUT | `/certificates/{id}` | `update_certificate` | `cloud_sdk_hetzner::security::certificates` | no | no | none | no | implemented |
| cloud | Data Centers | GET | `/datacenters` | `list_datacenters` | `cloud_sdk_hetzner::cloud::pricing` | yes | yes | none | yes | deferred-deprecated |
| cloud | Data Centers | GET | `/datacenters/{id}` | `get_datacenter` | `cloud_sdk_hetzner::cloud::pricing` | no | no | none | yes | deferred-deprecated |
| cloud | Firewall Actions | GET | `/firewalls/actions` | `list_firewalls_actions` | `cloud_sdk_hetzner::cloud::firewalls` | yes | yes | action-list | no | implemented-v0.10 |
| cloud | Firewall Actions | GET | `/firewalls/actions/{id}` | `get_firewalls_action` | `cloud_sdk_hetzner::cloud::firewalls` | no | no | action-get | no | implemented-v0.10 |
| cloud | Firewall Actions | GET | `/firewalls/{id}/actions` | `list_firewall_actions` | `cloud_sdk_hetzner::cloud::firewalls` | yes | yes | action-list | no | implemented-v0.10 |
| cloud | Firewall Actions | POST | `/firewalls/{id}/actions/apply_to_resources` | `apply_firewall_to_resources` | `cloud_sdk_hetzner::cloud::firewalls` | no | no | starts-action | no | implemented-v0.10 |
| cloud | Firewall Actions | POST | `/firewalls/{id}/actions/remove_from_resources` | `remove_firewall_from_resources` | `cloud_sdk_hetzner::cloud::firewalls` | no | no | starts-action | no | implemented-v0.10 |
| cloud | Firewall Actions | POST | `/firewalls/{id}/actions/set_rules` | `set_firewall_rules` | `cloud_sdk_hetzner::cloud::firewalls` | no | no | starts-action | no | implemented-v0.10 |
| cloud | Firewall Actions | GET | `/firewalls/{id}/actions/{action_id}` | `get_firewall_action` | `cloud_sdk_hetzner::cloud::firewalls` | no | no | resource-action-get | yes | deferred-deprecated |
| cloud | Firewalls | GET | `/firewalls` | `list_firewalls` | `cloud_sdk_hetzner::cloud::firewalls` | yes | yes | none | no | implemented-v0.10 |
| cloud | Firewalls | POST | `/firewalls` | `create_firewall` | `cloud_sdk_hetzner::cloud::firewalls` | no | no | none | no | implemented-v0.10 |
| cloud | Firewalls | DELETE | `/firewalls/{id}` | `delete_firewall` | `cloud_sdk_hetzner::cloud::firewalls` | no | no | none | no | implemented-v0.10 |
| cloud | Firewalls | GET | `/firewalls/{id}` | `get_firewall` | `cloud_sdk_hetzner::cloud::firewalls` | no | no | none | no | implemented-v0.10 |
| cloud | Firewalls | PUT | `/firewalls/{id}` | `update_firewall` | `cloud_sdk_hetzner::cloud::firewalls` | no | no | none | no | implemented-v0.10 |
| cloud | Floating IP Actions | GET | `/floating_ips/actions` | `list_floating_ips_actions` | `cloud_sdk_hetzner::cloud::networks` | yes | yes | action-list | no | implemented-v0.8 |
| cloud | Floating IP Actions | GET | `/floating_ips/actions/{id}` | `get_floating_ips_action` | `cloud_sdk_hetzner::cloud::networks` | no | no | action-get | no | implemented-v0.8 |
| cloud | Floating IP Actions | GET | `/floating_ips/{id}/actions` | `list_floating_ip_actions` | `cloud_sdk_hetzner::cloud::networks` | yes | yes | action-list | no | implemented-v0.8 |
| cloud | Floating IP Actions | POST | `/floating_ips/{id}/actions/assign` | `assign_floating_ip` | `cloud_sdk_hetzner::cloud::networks` | no | no | starts-action | no | implemented-v0.8 |
| cloud | Floating IP Actions | POST | `/floating_ips/{id}/actions/change_dns_ptr` | `change_floating_ip_dns_ptr` | `cloud_sdk_hetzner::cloud::networks` | no | no | starts-action | no | implemented-v0.8 |
| cloud | Floating IP Actions | POST | `/floating_ips/{id}/actions/change_protection` | `change_floating_ip_protection` | `cloud_sdk_hetzner::cloud::networks` | no | no | starts-action | no | implemented-v0.8 |
| cloud | Floating IP Actions | POST | `/floating_ips/{id}/actions/unassign` | `unassign_floating_ip` | `cloud_sdk_hetzner::cloud::networks` | no | no | starts-action | no | implemented-v0.8 |
| cloud | Floating IP Actions | GET | `/floating_ips/{id}/actions/{action_id}` | `get_floating_ip_action` | `cloud_sdk_hetzner::cloud::networks` | no | no | resource-action-get | yes | deferred-deprecated |
| cloud | Floating IPs | GET | `/floating_ips` | `list_floating_ips` | `cloud_sdk_hetzner::cloud::networks` | yes | yes | none | no | implemented-v0.8 |
| cloud | Floating IPs | POST | `/floating_ips` | `create_floating_ip` | `cloud_sdk_hetzner::cloud::networks` | no | no | none | no | implemented-v0.8 |
| cloud | Floating IPs | DELETE | `/floating_ips/{id}` | `delete_floating_ip` | `cloud_sdk_hetzner::cloud::networks` | no | no | none | no | implemented-v0.8 |
| cloud | Floating IPs | GET | `/floating_ips/{id}` | `get_floating_ip` | `cloud_sdk_hetzner::cloud::networks` | no | no | none | no | implemented-v0.8 |
| cloud | Floating IPs | PUT | `/floating_ips/{id}` | `update_floating_ip` | `cloud_sdk_hetzner::cloud::networks` | no | no | none | no | implemented-v0.8 |
| cloud | ISOs | GET | `/isos` | `list_isos` | `cloud_sdk_hetzner::cloud::images` | yes | yes | none | no | implemented-v0.4 |
| cloud | ISOs | GET | `/isos/{id}` | `get_iso` | `cloud_sdk_hetzner::cloud::images` | no | no | none | no | implemented-v0.4 |
| cloud | Image Actions | GET | `/images/actions` | `list_images_actions` | `cloud_sdk_hetzner::cloud::images` | yes | yes | action-list | no | implemented-v0.7 |
| cloud | Image Actions | GET | `/images/actions/{id}` | `get_images_action` | `cloud_sdk_hetzner::cloud::images` | no | no | action-get | no | implemented-v0.7 |
| cloud | Image Actions | GET | `/images/{id}/actions` | `list_image_actions` | `cloud_sdk_hetzner::cloud::images` | yes | yes | action-list | no | implemented-v0.7 |
| cloud | Image Actions | POST | `/images/{id}/actions/change_protection` | `change_image_protection` | `cloud_sdk_hetzner::cloud::images` | no | no | starts-action | no | implemented-v0.7 |
| cloud | Image Actions | GET | `/images/{id}/actions/{action_id}` | `get_image_action` | `cloud_sdk_hetzner::cloud::images` | no | no | resource-action-get | yes | deferred-deprecated |
| cloud | Images | GET | `/images` | `list_images` | `cloud_sdk_hetzner::cloud::images` | yes | yes | none | no | implemented-v0.7 |
| cloud | Images | DELETE | `/images/{id}` | `delete_image` | `cloud_sdk_hetzner::cloud::images` | no | no | none | no | implemented-v0.7 |
| cloud | Images | GET | `/images/{id}` | `get_image` | `cloud_sdk_hetzner::cloud::images` | no | no | none | no | implemented-v0.7 |
| cloud | Images | PUT | `/images/{id}` | `update_image` | `cloud_sdk_hetzner::cloud::images` | no | no | none | no | implemented-v0.7 |
| cloud | Load Balancer Actions | GET | `/load_balancers/actions` | `list_load_balancers_actions` | `cloud_sdk_hetzner::cloud::load_balancers` | yes | yes | action-list | no | implemented-v0.11 |
| cloud | Load Balancer Actions | GET | `/load_balancers/actions/{id}` | `get_load_balancers_action` | `cloud_sdk_hetzner::cloud::load_balancers` | no | no | action-get | no | implemented-v0.11 |
| cloud | Load Balancer Actions | GET | `/load_balancers/{id}/actions` | `list_load_balancer_actions` | `cloud_sdk_hetzner::cloud::load_balancers` | yes | yes | action-list | no | implemented-v0.11 |
| cloud | Load Balancer Actions | POST | `/load_balancers/{id}/actions/add_service` | `add_load_balancer_service` | `cloud_sdk_hetzner::cloud::load_balancers` | no | no | starts-action | no | implemented-v0.11 |
| cloud | Load Balancer Actions | POST | `/load_balancers/{id}/actions/add_target` | `add_load_balancer_target` | `cloud_sdk_hetzner::cloud::load_balancers` | no | no | starts-action | no | implemented-v0.11 |
| cloud | Load Balancer Actions | POST | `/load_balancers/{id}/actions/attach_to_network` | `attach_load_balancer_to_network` | `cloud_sdk_hetzner::cloud::load_balancers` | no | no | starts-action | no | implemented-v0.11 |
| cloud | Load Balancer Actions | POST | `/load_balancers/{id}/actions/change_algorithm` | `change_load_balancer_algorithm` | `cloud_sdk_hetzner::cloud::load_balancers` | no | no | starts-action | no | implemented-v0.11 |
| cloud | Load Balancer Actions | POST | `/load_balancers/{id}/actions/change_dns_ptr` | `change_load_balancer_dns_ptr` | `cloud_sdk_hetzner::cloud::load_balancers` | no | no | starts-action | no | implemented-v0.11 |
| cloud | Load Balancer Actions | POST | `/load_balancers/{id}/actions/change_protection` | `change_load_balancer_protection` | `cloud_sdk_hetzner::cloud::load_balancers` | no | no | starts-action | no | implemented-v0.11 |
| cloud | Load Balancer Actions | POST | `/load_balancers/{id}/actions/change_type` | `change_load_balancer_type` | `cloud_sdk_hetzner::cloud::load_balancers` | no | no | starts-action | no | implemented-v0.11 |
| cloud | Load Balancer Actions | POST | `/load_balancers/{id}/actions/delete_service` | `delete_load_balancer_service` | `cloud_sdk_hetzner::cloud::load_balancers` | no | no | starts-action | no | implemented-v0.11 |
| cloud | Load Balancer Actions | POST | `/load_balancers/{id}/actions/detach_from_network` | `detach_load_balancer_from_network` | `cloud_sdk_hetzner::cloud::load_balancers` | no | no | starts-action | no | implemented-v0.11 |
| cloud | Load Balancer Actions | POST | `/load_balancers/{id}/actions/disable_public_interface` | `disable_load_balancer_public_interface` | `cloud_sdk_hetzner::cloud::load_balancers` | no | no | starts-action | no | implemented-v0.11 |
| cloud | Load Balancer Actions | POST | `/load_balancers/{id}/actions/enable_public_interface` | `enable_load_balancer_public_interface` | `cloud_sdk_hetzner::cloud::load_balancers` | no | no | starts-action | no | implemented-v0.11 |
| cloud | Load Balancer Actions | POST | `/load_balancers/{id}/actions/remove_target` | `remove_load_balancer_target` | `cloud_sdk_hetzner::cloud::load_balancers` | no | no | starts-action | no | implemented-v0.11 |
| cloud | Load Balancer Actions | POST | `/load_balancers/{id}/actions/update_service` | `update_load_balancer_service` | `cloud_sdk_hetzner::cloud::load_balancers` | no | no | starts-action | no | implemented-v0.11 |
| cloud | Load Balancer Actions | GET | `/load_balancers/{id}/actions/{action_id}` | `get_load_balancer_action` | `cloud_sdk_hetzner::cloud::load_balancers` | no | no | resource-action-get | yes | deferred-deprecated |
| cloud | Load Balancer Types | GET | `/load_balancer_types` | `list_load_balancer_types` | `cloud_sdk_hetzner::cloud::load_balancers` | yes | yes | none | no | implemented-v0.4 |
| cloud | Load Balancer Types | GET | `/load_balancer_types/{id}` | `get_load_balancer_type` | `cloud_sdk_hetzner::cloud::load_balancers` | no | no | none | no | implemented-v0.4 |
| cloud | Load Balancers | GET | `/load_balancers` | `list_load_balancers` | `cloud_sdk_hetzner::cloud::load_balancers` | yes | yes | none | no | implemented-v0.11 |
| cloud | Load Balancers | POST | `/load_balancers` | `create_load_balancer` | `cloud_sdk_hetzner::cloud::load_balancers` | no | no | none | no | implemented-v0.11 |
| cloud | Load Balancers | DELETE | `/load_balancers/{id}` | `delete_load_balancer` | `cloud_sdk_hetzner::cloud::load_balancers` | no | no | none | no | implemented-v0.11 |
| cloud | Load Balancers | GET | `/load_balancers/{id}` | `get_load_balancer` | `cloud_sdk_hetzner::cloud::load_balancers` | no | no | none | no | implemented-v0.11 |
| cloud | Load Balancers | PUT | `/load_balancers/{id}` | `update_load_balancer` | `cloud_sdk_hetzner::cloud::load_balancers` | no | no | none | no | implemented-v0.11 |
| cloud | Load Balancers | GET | `/load_balancers/{id}/metrics` | `get_load_balancer_metrics` | `cloud_sdk_hetzner::cloud::load_balancers` | no | no | none | no | implemented-v0.11 |
| cloud | Locations | GET | `/locations` | `list_locations` | `cloud_sdk_hetzner::cloud::pricing` | yes | yes | none | no | implemented-v0.4 |
| cloud | Locations | GET | `/locations/{id}` | `get_location` | `cloud_sdk_hetzner::cloud::pricing` | no | no | none | no | implemented-v0.4 |
| cloud | Network Actions | GET | `/networks/actions` | `list_networks_actions` | `cloud_sdk_hetzner::cloud::networks` | yes | yes | action-list | no | implemented-v0.10 |
| cloud | Network Actions | GET | `/networks/actions/{id}` | `get_networks_action` | `cloud_sdk_hetzner::cloud::networks` | no | no | action-get | no | implemented-v0.10 |
| cloud | Network Actions | GET | `/networks/{id}/actions` | `list_network_actions` | `cloud_sdk_hetzner::cloud::networks` | yes | yes | action-list | no | implemented-v0.10 |
| cloud | Network Actions | POST | `/networks/{id}/actions/add_route` | `add_network_route` | `cloud_sdk_hetzner::cloud::networks` | no | no | starts-action | no | implemented-v0.10 |
| cloud | Network Actions | POST | `/networks/{id}/actions/add_subnet` | `add_network_subnet` | `cloud_sdk_hetzner::cloud::networks` | no | no | starts-action | no | implemented-v0.10 |
| cloud | Network Actions | POST | `/networks/{id}/actions/change_ip_range` | `change_network_ip_range` | `cloud_sdk_hetzner::cloud::networks` | no | no | starts-action | no | implemented-v0.10 |
| cloud | Network Actions | POST | `/networks/{id}/actions/change_protection` | `change_network_protection` | `cloud_sdk_hetzner::cloud::networks` | no | no | starts-action | no | implemented-v0.10 |
| cloud | Network Actions | POST | `/networks/{id}/actions/delete_route` | `delete_network_route` | `cloud_sdk_hetzner::cloud::networks` | no | no | starts-action | no | implemented-v0.10 |
| cloud | Network Actions | POST | `/networks/{id}/actions/delete_subnet` | `delete_network_subnet` | `cloud_sdk_hetzner::cloud::networks` | no | no | starts-action | no | implemented-v0.10 |
| cloud | Network Actions | GET | `/networks/{id}/actions/{action_id}` | `get_network_action` | `cloud_sdk_hetzner::cloud::networks` | no | no | resource-action-get | yes | deferred-deprecated |
| cloud | Networks | GET | `/networks` | `list_networks` | `cloud_sdk_hetzner::cloud::networks` | yes | yes | none | no | implemented-v0.10 |
| cloud | Networks | POST | `/networks` | `create_network` | `cloud_sdk_hetzner::cloud::networks` | no | no | none | no | implemented-v0.10 |
| cloud | Networks | DELETE | `/networks/{id}` | `delete_network` | `cloud_sdk_hetzner::cloud::networks` | no | no | none | no | implemented-v0.10 |
| cloud | Networks | GET | `/networks/{id}` | `get_network` | `cloud_sdk_hetzner::cloud::networks` | no | no | none | no | implemented-v0.10 |
| cloud | Networks | GET | `/networks/{id}/members` | `list_network_members` | `cloud_sdk_hetzner::cloud::networks` | yes | yes | none | no | implemented-v1.1 |
| cloud | Networks | PUT | `/networks/{id}` | `update_network` | `cloud_sdk_hetzner::cloud::networks` | no | no | none | no | implemented-v0.10 |
| cloud | Placement Groups | GET | `/placement_groups` | `list_placement_groups` | `cloud_sdk_hetzner::cloud::servers` | yes | yes | none | no | implemented-v0.7 |
| cloud | Placement Groups | POST | `/placement_groups` | `create_placement_group` | `cloud_sdk_hetzner::cloud::servers` | no | no | none | no | implemented-v0.7 |
| cloud | Placement Groups | DELETE | `/placement_groups/{id}` | `delete_placement_group` | `cloud_sdk_hetzner::cloud::servers` | no | no | none | no | implemented-v0.7 |
| cloud | Placement Groups | GET | `/placement_groups/{id}` | `get_placement_group` | `cloud_sdk_hetzner::cloud::servers` | no | no | none | no | implemented-v0.7 |
| cloud | Placement Groups | PUT | `/placement_groups/{id}` | `update_placement_group` | `cloud_sdk_hetzner::cloud::servers` | no | no | none | no | implemented-v0.7 |
| cloud | Pricing | GET | `/pricing` | `get_pricing` | `cloud_sdk_hetzner::cloud::pricing` | no | no | none | no | implemented-v0.4 |
| cloud | Primary IP Actions | GET | `/primary_ips/actions` | `list_primary_ips_actions` | `cloud_sdk_hetzner::cloud::networks` | yes | yes | action-list | no | implemented-v0.7 |
| cloud | Primary IP Actions | GET | `/primary_ips/actions/{id}` | `get_primary_ips_action` | `cloud_sdk_hetzner::cloud::networks` | no | no | action-get | no | implemented-v0.7 |
| cloud | Primary IP Actions | GET | `/primary_ips/{id}/actions` | `list_primary_ip_actions` | `cloud_sdk_hetzner::cloud::networks` | yes | yes | action-list | no | implemented-v0.7 |
| cloud | Primary IP Actions | POST | `/primary_ips/{id}/actions/assign` | `assign_primary_ip` | `cloud_sdk_hetzner::cloud::networks` | no | no | starts-action | no | implemented-v0.7 |
| cloud | Primary IP Actions | POST | `/primary_ips/{id}/actions/change_dns_ptr` | `change_primary_ip_dns_ptr` | `cloud_sdk_hetzner::cloud::networks` | no | no | starts-action | no | implemented-v0.7 |
| cloud | Primary IP Actions | POST | `/primary_ips/{id}/actions/change_protection` | `change_primary_ip_protection` | `cloud_sdk_hetzner::cloud::networks` | no | no | starts-action | no | implemented-v0.7 |
| cloud | Primary IP Actions | POST | `/primary_ips/{id}/actions/unassign` | `unassign_primary_ip` | `cloud_sdk_hetzner::cloud::networks` | no | no | starts-action | no | implemented-v0.7 |
| cloud | Primary IP Actions | GET | `/primary_ips/{id}/actions/{action_id}` | `get_primary_ip_action` | `cloud_sdk_hetzner::cloud::networks` | no | no | resource-action-get | yes | deferred-deprecated |
| cloud | Primary IPs | GET | `/primary_ips` | `list_primary_ips` | `cloud_sdk_hetzner::cloud::networks` | yes | yes | none | no | implemented-v0.7 |
| cloud | Primary IPs | POST | `/primary_ips` | `create_primary_ip` | `cloud_sdk_hetzner::cloud::networks` | no | no | none | no | implemented-v0.7 |
| cloud | Primary IPs | DELETE | `/primary_ips/{id}` | `delete_primary_ip` | `cloud_sdk_hetzner::cloud::networks` | no | no | none | no | implemented-v0.7 |
| cloud | Primary IPs | GET | `/primary_ips/{id}` | `get_primary_ip` | `cloud_sdk_hetzner::cloud::networks` | no | no | none | no | implemented-v0.7 |
| cloud | Primary IPs | PUT | `/primary_ips/{id}` | `update_primary_ip` | `cloud_sdk_hetzner::cloud::networks` | no | no | none | no | implemented-v0.7 |
| cloud | SSH Keys | GET | `/ssh_keys` | `list_ssh_keys` | `cloud_sdk_hetzner::security::ssh_keys` | yes | yes | none | no | implemented |
| cloud | SSH Keys | POST | `/ssh_keys` | `create_ssh_key` | `cloud_sdk_hetzner::security::ssh_keys` | no | no | none | no | implemented |
| cloud | SSH Keys | DELETE | `/ssh_keys/{id}` | `delete_ssh_key` | `cloud_sdk_hetzner::security::ssh_keys` | no | no | none | no | implemented |
| cloud | SSH Keys | GET | `/ssh_keys/{id}` | `get_ssh_key` | `cloud_sdk_hetzner::security::ssh_keys` | no | no | none | no | implemented |
| cloud | SSH Keys | PUT | `/ssh_keys/{id}` | `update_ssh_key` | `cloud_sdk_hetzner::security::ssh_keys` | no | no | none | no | implemented |
| cloud | Server Actions | GET | `/servers/actions` | `list_servers_actions` | `cloud_sdk_hetzner::cloud::servers` | yes | yes | action-list | no | implemented |
| cloud | Server Actions | GET | `/servers/actions/{id}` | `get_servers_action` | `cloud_sdk_hetzner::cloud::servers` | no | no | action-get | no | implemented |
| cloud | Server Actions | GET | `/servers/{id}/actions` | `list_server_actions` | `cloud_sdk_hetzner::cloud::servers` | yes | yes | action-list | no | implemented |
| cloud | Server Actions | POST | `/servers/{id}/actions/add_to_placement_group` | `add_server_to_placement_group` | `cloud_sdk_hetzner::cloud::servers` | no | no | starts-action | no | implemented |
| cloud | Server Actions | POST | `/servers/{id}/actions/attach_iso` | `attach_server_iso` | `cloud_sdk_hetzner::cloud::servers` | no | no | starts-action | no | implemented |
| cloud | Server Actions | POST | `/servers/{id}/actions/attach_to_network` | `attach_server_to_network` | `cloud_sdk_hetzner::cloud::servers` | no | no | starts-action | no | implemented |
| cloud | Server Actions | POST | `/servers/{id}/actions/change_alias_ips` | `change_server_alias_ips` | `cloud_sdk_hetzner::cloud::servers` | no | no | starts-action | no | implemented |
| cloud | Server Actions | POST | `/servers/{id}/actions/change_dns_ptr` | `change_server_dns_ptr` | `cloud_sdk_hetzner::cloud::servers` | no | no | starts-action | no | implemented |
| cloud | Server Actions | POST | `/servers/{id}/actions/change_protection` | `change_server_protection` | `cloud_sdk_hetzner::cloud::servers` | no | no | starts-action | no | implemented |
| cloud | Server Actions | POST | `/servers/{id}/actions/change_type` | `change_server_type` | `cloud_sdk_hetzner::cloud::servers` | no | no | starts-action | no | implemented |
| cloud | Server Actions | POST | `/servers/{id}/actions/create_image` | `create_server_image` | `cloud_sdk_hetzner::cloud::servers` | no | no | starts-action | no | implemented |
| cloud | Server Actions | POST | `/servers/{id}/actions/detach_from_network` | `detach_server_from_network` | `cloud_sdk_hetzner::cloud::servers` | no | no | starts-action | no | implemented |
| cloud | Server Actions | POST | `/servers/{id}/actions/detach_iso` | `detach_server_iso` | `cloud_sdk_hetzner::cloud::servers` | no | no | starts-action | no | implemented |
| cloud | Server Actions | POST | `/servers/{id}/actions/disable_backup` | `disable_server_backup` | `cloud_sdk_hetzner::cloud::servers` | no | no | starts-action | no | implemented |
| cloud | Server Actions | POST | `/servers/{id}/actions/disable_rescue` | `disable_server_rescue` | `cloud_sdk_hetzner::cloud::servers` | no | no | starts-action | no | implemented |
| cloud | Server Actions | POST | `/servers/{id}/actions/enable_backup` | `enable_server_backup` | `cloud_sdk_hetzner::cloud::servers` | no | no | starts-action | no | implemented |
| cloud | Server Actions | POST | `/servers/{id}/actions/enable_rescue` | `enable_server_rescue` | `cloud_sdk_hetzner::cloud::servers` | no | no | starts-action | no | implemented |
| cloud | Server Actions | POST | `/servers/{id}/actions/poweroff` | `poweroff_server` | `cloud_sdk_hetzner::cloud::servers` | no | no | starts-action | no | implemented |
| cloud | Server Actions | POST | `/servers/{id}/actions/poweron` | `poweron_server` | `cloud_sdk_hetzner::cloud::servers` | no | no | starts-action | no | implemented |
| cloud | Server Actions | POST | `/servers/{id}/actions/reboot` | `reboot_server` | `cloud_sdk_hetzner::cloud::servers` | no | no | starts-action | no | implemented |
| cloud | Server Actions | POST | `/servers/{id}/actions/rebuild` | `rebuild_server` | `cloud_sdk_hetzner::cloud::servers` | no | no | starts-action | no | implemented |
| cloud | Server Actions | POST | `/servers/{id}/actions/remove_from_placement_group` | `remove_server_from_placement_group` | `cloud_sdk_hetzner::cloud::servers` | no | no | starts-action | no | implemented |
| cloud | Server Actions | POST | `/servers/{id}/actions/request_console` | `request_server_console` | `cloud_sdk_hetzner::cloud::servers` | no | no | starts-action | no | implemented |
| cloud | Server Actions | POST | `/servers/{id}/actions/reset` | `reset_server` | `cloud_sdk_hetzner::cloud::servers` | no | no | starts-action | no | implemented |
| cloud | Server Actions | POST | `/servers/{id}/actions/reset_password` | `reset_server_password` | `cloud_sdk_hetzner::cloud::servers` | no | no | starts-action | no | implemented |
| cloud | Server Actions | POST | `/servers/{id}/actions/shutdown` | `shutdown_server` | `cloud_sdk_hetzner::cloud::servers` | no | no | starts-action | no | implemented |
| cloud | Server Actions | GET | `/servers/{id}/actions/{action_id}` | `get_server_action` | `cloud_sdk_hetzner::cloud::servers` | no | no | resource-action-get | yes | deferred-deprecated |
| cloud | Server Types | GET | `/server_types` | `list_server_types` | `cloud_sdk_hetzner::cloud::pricing` | yes | yes | none | no | implemented-v0.4 |
| cloud | Server Types | GET | `/server_types/{id}` | `get_server_type` | `cloud_sdk_hetzner::cloud::pricing` | no | no | none | no | implemented-v0.4 |
| cloud | Servers | GET | `/servers` | `list_servers` | `cloud_sdk_hetzner::cloud::servers` | yes | yes | none | no | implemented |
| cloud | Servers | POST | `/servers` | `create_server` | `cloud_sdk_hetzner::cloud::servers` | no | no | none | no | implemented |
| cloud | Servers | DELETE | `/servers/{id}` | `delete_server` | `cloud_sdk_hetzner::cloud::servers` | no | no | none | no | implemented |
| cloud | Servers | GET | `/servers/{id}` | `get_server` | `cloud_sdk_hetzner::cloud::servers` | no | no | none | no | implemented |
| cloud | Servers | PUT | `/servers/{id}` | `update_server` | `cloud_sdk_hetzner::cloud::servers` | no | no | none | no | implemented |
| cloud | Servers | GET | `/servers/{id}/metrics` | `get_server_metrics` | `cloud_sdk_hetzner::cloud::servers` | no | no | none | no | implemented |
| cloud | Volume Actions | GET | `/volumes/actions` | `list_volumes_actions` | `cloud_sdk_hetzner::cloud::volumes` | yes | yes | action-list | no | implemented-v0.8 |
| cloud | Volume Actions | GET | `/volumes/actions/{id}` | `get_volumes_action` | `cloud_sdk_hetzner::cloud::volumes` | no | no | action-get | no | implemented-v0.8 |
| cloud | Volume Actions | GET | `/volumes/{id}/actions` | `list_volume_actions` | `cloud_sdk_hetzner::cloud::volumes` | yes | yes | action-list | no | implemented-v0.8 |
| cloud | Volume Actions | POST | `/volumes/{id}/actions/attach` | `attach_volume` | `cloud_sdk_hetzner::cloud::volumes` | no | no | starts-action | no | implemented-v0.8 |
| cloud | Volume Actions | POST | `/volumes/{id}/actions/change_protection` | `change_volume_protection` | `cloud_sdk_hetzner::cloud::volumes` | no | no | starts-action | no | implemented-v0.8 |
| cloud | Volume Actions | POST | `/volumes/{id}/actions/detach` | `detach_volume` | `cloud_sdk_hetzner::cloud::volumes` | no | no | starts-action | no | implemented-v0.8 |
| cloud | Volume Actions | POST | `/volumes/{id}/actions/resize` | `resize_volume` | `cloud_sdk_hetzner::cloud::volumes` | no | no | starts-action | no | implemented-v0.8 |
| cloud | Volume Actions | GET | `/volumes/{id}/actions/{action_id}` | `get_volume_action` | `cloud_sdk_hetzner::cloud::volumes` | no | no | resource-action-get | yes | deferred-deprecated |
| cloud | Volumes | GET | `/volumes` | `list_volumes` | `cloud_sdk_hetzner::cloud::volumes` | yes | yes | none | no | implemented-v0.8 |
| cloud | Volumes | POST | `/volumes` | `create_volume` | `cloud_sdk_hetzner::cloud::volumes` | no | no | none | no | implemented-v0.8 |
| cloud | Volumes | DELETE | `/volumes/{id}` | `delete_volume` | `cloud_sdk_hetzner::cloud::volumes` | no | no | none | no | implemented-v0.8 |
| cloud | Volumes | GET | `/volumes/{id}` | `get_volume` | `cloud_sdk_hetzner::cloud::volumes` | no | no | none | no | implemented-v0.8 |
| cloud | Volumes | PUT | `/volumes/{id}` | `update_volume` | `cloud_sdk_hetzner::cloud::volumes` | no | no | none | no | implemented-v0.8 |
| cloud | Zone Actions | GET | `/zones/actions` | `list_zones_actions` | `cloud_sdk_hetzner::dns::zones` | yes | yes | action-list | no | implemented-v0.12 |
| cloud | Zone Actions | GET | `/zones/actions/{id}` | `get_zones_action` | `cloud_sdk_hetzner::dns::zones` | no | no | action-get | no | implemented-v0.12 |
| cloud | Zone Actions | GET | `/zones/{id_or_name}/actions` | `list_zone_actions` | `cloud_sdk_hetzner::dns::zones` | yes | yes | action-list | no | implemented-v0.12 |
| cloud | Zone Actions | POST | `/zones/{id_or_name}/actions/change_primary_nameservers` | `change_zone_primary_nameservers` | `cloud_sdk_hetzner::dns::zones` | no | no | starts-action | no | implemented-v0.12 |
| cloud | Zone Actions | POST | `/zones/{id_or_name}/actions/change_protection` | `change_zone_protection` | `cloud_sdk_hetzner::dns::zones` | no | no | starts-action | no | implemented-v0.12 |
| cloud | Zone Actions | POST | `/zones/{id_or_name}/actions/change_ttl` | `change_zone_ttl` | `cloud_sdk_hetzner::dns::zones` | no | no | starts-action | no | implemented-v0.12 |
| cloud | Zone Actions | POST | `/zones/{id_or_name}/actions/import_zonefile` | `import_zone_zonefile` | `cloud_sdk_hetzner::dns::zones` | no | no | starts-action | no | implemented-v0.12 |
| cloud | Zone Actions | GET | `/zones/{id_or_name}/actions/{action_id}` | `get_zone_action` | `cloud_sdk_hetzner::dns::zones` | no | no | resource-action-get | yes | deferred-deprecated |
| cloud | Zone RRSet Actions | POST | `/zones/{id_or_name}/rrsets/{rr_name}/{rr_type}/actions/add_records` | `add_zone_rrset_records` | `cloud_sdk_hetzner::dns::rrsets` | no | no | starts-action | no | implemented-v0.13 |
| cloud | Zone RRSet Actions | POST | `/zones/{id_or_name}/rrsets/{rr_name}/{rr_type}/actions/change_protection` | `change_zone_rrset_protection` | `cloud_sdk_hetzner::dns::rrsets` | no | no | starts-action | no | implemented-v0.13 |
| cloud | Zone RRSet Actions | POST | `/zones/{id_or_name}/rrsets/{rr_name}/{rr_type}/actions/change_ttl` | `change_zone_rrset_ttl` | `cloud_sdk_hetzner::dns::rrsets` | no | no | starts-action | no | implemented-v0.13 |
| cloud | Zone RRSet Actions | POST | `/zones/{id_or_name}/rrsets/{rr_name}/{rr_type}/actions/remove_records` | `remove_zone_rrset_records` | `cloud_sdk_hetzner::dns::rrsets` | no | no | starts-action | no | implemented-v0.13 |
| cloud | Zone RRSet Actions | POST | `/zones/{id_or_name}/rrsets/{rr_name}/{rr_type}/actions/set_records` | `set_zone_rrset_records` | `cloud_sdk_hetzner::dns::rrsets` | no | no | starts-action | no | implemented-v0.13 |
| cloud | Zone RRSet Actions | POST | `/zones/{id_or_name}/rrsets/{rr_name}/{rr_type}/actions/update_records` | `update_zone_rrset_records` | `cloud_sdk_hetzner::dns::rrsets` | no | no | starts-action | no | implemented-v0.13 |
| cloud | Zone RRSets | GET | `/zones/{id_or_name}/rrsets` | `list_zone_rrsets` | `cloud_sdk_hetzner::dns::rrsets` | yes | yes | none | no | implemented-v0.13 |
| cloud | Zone RRSets | POST | `/zones/{id_or_name}/rrsets` | `create_zone_rrset` | `cloud_sdk_hetzner::dns::rrsets` | no | no | none | no | implemented-v0.13 |
| cloud | Zone RRSets | DELETE | `/zones/{id_or_name}/rrsets/{rr_name}/{rr_type}` | `delete_zone_rrset` | `cloud_sdk_hetzner::dns::rrsets` | no | no | none | no | implemented-v0.13 |
| cloud | Zone RRSets | GET | `/zones/{id_or_name}/rrsets/{rr_name}/{rr_type}` | `get_zone_rrset` | `cloud_sdk_hetzner::dns::rrsets` | no | no | none | no | implemented-v0.13 |
| cloud | Zone RRSets | PUT | `/zones/{id_or_name}/rrsets/{rr_name}/{rr_type}` | `update_zone_rrset` | `cloud_sdk_hetzner::dns::rrsets` | no | no | none | no | implemented-v0.13 |
| cloud | Zones | GET | `/zones` | `list_zones` | `cloud_sdk_hetzner::dns::zones` | yes | yes | none | no | implemented-v0.12 |
| cloud | Zones | POST | `/zones` | `create_zone` | `cloud_sdk_hetzner::dns::zones` | no | no | none | no | implemented-v0.12 |
| cloud | Zones | DELETE | `/zones/{id_or_name}` | `delete_zone` | `cloud_sdk_hetzner::dns::zones` | no | no | none | no | implemented-v0.12 |
| cloud | Zones | GET | `/zones/{id_or_name}` | `get_zone` | `cloud_sdk_hetzner::dns::zones` | no | no | none | no | implemented-v0.12 |
| cloud | Zones | PUT | `/zones/{id_or_name}` | `update_zone` | `cloud_sdk_hetzner::dns::zones` | no | no | none | no | implemented-v0.12 |
| cloud | Zones | GET | `/zones/{id_or_name}/zonefile` | `get_zone_zonefile` | `cloud_sdk_hetzner::dns::zones` | no | no | none | no | implemented-v0.12 |
| hetzner | Inference Models | GET | `/inference_models` | `list_inference_models` | `cloud_sdk_hetzner::inference` | yes | no | none | no | implemented |
| hetzner | Inference Models | GET | `/inference_models/{id}` | `get_inference_model` | `cloud_sdk_hetzner::inference` | no | no | none | no | implemented |
| hetzner | Inference Token Types | GET | `/inference_token_types` | `list_inference_token_types` | `cloud_sdk_hetzner::inference` | yes | no | none | no | implemented |
| hetzner | Inference Token Types | GET | `/inference_token_types/{id}` | `get_inference_token_type` | `cloud_sdk_hetzner::inference` | no | no | none | no | implemented |
| hetzner | Inference Tokens | GET | `/inference_tokens` | `list_inference_tokens` | `cloud_sdk_hetzner::inference` | yes | yes | none | no | implemented |
| hetzner | Inference Tokens | POST | `/inference_tokens` | `create_inference_token` | `cloud_sdk_hetzner::inference` | no | no | none | no | implemented |
| hetzner | Inference Tokens | DELETE | `/inference_tokens/{id}` | `delete_inference_token` | `cloud_sdk_hetzner::inference` | no | no | none | no | implemented |
| hetzner | Inference Tokens | GET | `/inference_tokens/{id}` | `get_inference_token` | `cloud_sdk_hetzner::inference` | no | no | none | no | implemented |
| hetzner | Inference Tokens | PUT | `/inference_tokens/{id}` | `update_inference_token` | `cloud_sdk_hetzner::inference` | no | no | none | no | implemented |
| hetzner | Inference Tokens | GET | `/inference_tokens/{id}/models` | `list_inference_token_models` | `cloud_sdk_hetzner::inference` | yes | no | none | no | implemented |
| hetzner | Storage Box Actions | GET | `/storage_boxes/actions` | `list_storage_boxes_actions` | `cloud_sdk_hetzner::storage::storage_boxes` | yes | yes | action-list | no | implemented |
| hetzner | Storage Box Actions | GET | `/storage_boxes/actions/{id}` | `get_storage_boxes_action` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | action-get | no | implemented |
| hetzner | Storage Box Actions | GET | `/storage_boxes/{id}/actions` | `list_storage_box_actions` | `cloud_sdk_hetzner::storage::storage_boxes` | yes | yes | action-list | no | implemented |
| hetzner | Storage Box Actions | POST | `/storage_boxes/{id}/actions/change_protection` | `change_storage_box_protection` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | starts-action | no | implemented |
| hetzner | Storage Box Actions | POST | `/storage_boxes/{id}/actions/change_type` | `change_storage_box_type` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | starts-action | no | implemented |
| hetzner | Storage Box Actions | POST | `/storage_boxes/{id}/actions/disable_snapshot_plan` | `disable_storage_box_snapshot_plan` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | starts-action | no | implemented |
| hetzner | Storage Box Actions | POST | `/storage_boxes/{id}/actions/enable_snapshot_plan` | `enable_storage_box_snapshot_plan` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | starts-action | no | implemented |
| hetzner | Storage Box Actions | POST | `/storage_boxes/{id}/actions/reset_password` | `reset_storage_box_password` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | starts-action | no | implemented |
| hetzner | Storage Box Actions | POST | `/storage_boxes/{id}/actions/rollback_snapshot` | `rollback_storage_box_snapshot` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | starts-action | no | implemented |
| hetzner | Storage Box Actions | POST | `/storage_boxes/{id}/actions/update_access_settings` | `update_storage_box_access_settings` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | starts-action | no | implemented |
| hetzner | Storage Box Actions | GET | `/storage_boxes/{id}/actions/{action_id}` | `get_storage_box_action` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | resource-action-get | yes | deferred-deprecated |
| hetzner | Storage Box Snapshots | GET | `/storage_boxes/{id}/snapshots` | `list_storage_box_snapshots` | `cloud_sdk_hetzner::storage::storage_boxes` | no | yes | none | no | implemented |
| hetzner | Storage Box Snapshots | POST | `/storage_boxes/{id}/snapshots` | `create_storage_box_snapshot` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | none | no | implemented |
| hetzner | Storage Box Snapshots | DELETE | `/storage_boxes/{id}/snapshots/{snapshot_id}` | `delete_storage_box_snapshot` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | none | no | implemented |
| hetzner | Storage Box Snapshots | GET | `/storage_boxes/{id}/snapshots/{snapshot_id}` | `get_storage_box_snapshot` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | none | no | implemented |
| hetzner | Storage Box Snapshots | PUT | `/storage_boxes/{id}/snapshots/{snapshot_id}` | `update_storage_box_snapshot` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | none | no | implemented |
| hetzner | Storage Box Subaccount Actions | POST | `/storage_boxes/{id}/subaccounts/{subaccount_id}/actions/change_home_directory` | `change_storage_box_subaccount_home_directory` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | starts-action | no | implemented |
| hetzner | Storage Box Subaccount Actions | POST | `/storage_boxes/{id}/subaccounts/{subaccount_id}/actions/reset_subaccount_password` | `reset_storage_box_subaccount_password` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | starts-action | no | implemented |
| hetzner | Storage Box Subaccount Actions | POST | `/storage_boxes/{id}/subaccounts/{subaccount_id}/actions/update_access_settings` | `update_storage_box_subaccount_access_settings` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | starts-action | no | implemented |
| hetzner | Storage Box Subaccounts | GET | `/storage_boxes/{id}/subaccounts` | `list_storage_box_subaccounts` | `cloud_sdk_hetzner::storage::storage_boxes` | no | yes | none | no | implemented |
| hetzner | Storage Box Subaccounts | POST | `/storage_boxes/{id}/subaccounts` | `create_storage_box_subaccount` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | none | no | implemented |
| hetzner | Storage Box Subaccounts | DELETE | `/storage_boxes/{id}/subaccounts/{subaccount_id}` | `delete_storage_box_subaccount` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | none | no | implemented |
| hetzner | Storage Box Subaccounts | GET | `/storage_boxes/{id}/subaccounts/{subaccount_id}` | `get_storage_box_subaccount` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | none | no | implemented |
| hetzner | Storage Box Subaccounts | PUT | `/storage_boxes/{id}/subaccounts/{subaccount_id}` | `update_storage_box_subaccount` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | none | no | implemented |
| hetzner | Storage Box Types | GET | `/storage_box_types` | `list_storage_box_types` | `cloud_sdk_hetzner::storage::storage_boxes` | yes | no | none | no | implemented |
| hetzner | Storage Box Types | GET | `/storage_box_types/{id}` | `get_storage_box_type` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | none | no | implemented |
| hetzner | Storage Boxes | GET | `/storage_boxes` | `list_storage_boxes` | `cloud_sdk_hetzner::storage::storage_boxes` | yes | yes | none | no | implemented |
| hetzner | Storage Boxes | POST | `/storage_boxes` | `create_storage_box` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | none | no | implemented |
| hetzner | Storage Boxes | DELETE | `/storage_boxes/{id}` | `delete_storage_box` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | none | no | implemented |
| hetzner | Storage Boxes | GET | `/storage_boxes/{id}` | `get_storage_box` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | none | no | implemented |
| hetzner | Storage Boxes | PUT | `/storage_boxes/{id}` | `update_storage_box` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | none | no | implemented |
| hetzner | Storage Boxes | GET | `/storage_boxes/{id}/folders` | `list_storage_box_folders` | `cloud_sdk_hetzner::storage::storage_boxes` | no | no | none | no | implemented |

## Non-OpenAPI And Adjacent Surfaces

The official reference also documents a seven-read Server Metadata surface:
the canonical `/hetzner/v1/metadata` summary and its `hostname`, `instance-id`,
`public-ipv4`, `private-networks`, `availability-zone`, and `region` children.
These link-local HTTP routes are absent from both OpenAPI documents and
therefore are not included in the 221-operation count above. They are
implemented in `v0.97.0` with a fixed link-local endpoint, forbidden
authentication, redirects, proxies, retries, and custom destinations, bounded
strict text/YAML decoding, and explicit exclusion of the removed
EC2-compatible aliases. The finite active and deprecated totals are recorded
in [`HETZNER_1_0_SCOPE.md`](HETZNER_1_0_SCOPE.md).

Hetzner Object Storage exposes the standard S3 API without Hetzner-specific
extensions. It is intentionally outside the `cloud-sdk-hetzner` 1.0 scope;
callers should use a reviewed S3 implementation. Robot domain registration is
also outside scope because the official Robot Webservice states that it is not
available through that API and instead uses a separate mail interface.

## Pre-1.0 Robot Webservice

Robot Webservice is required for the full Hetzner 1.0 SDK. It is tracked
in a separate source-locked Robot matrix because it uses a different base URL,
authentication model, request encoding, and resource set. The current official
reference documents 105 operation headings. `v0.42.0` source-locks the wire
protocol and includes credential-free read, form-mutation, error, quota,
maintenance, and empty-body fixtures. `v0.74.0` source-locks the complete
inventory: 89 active operations and 16 deprecated Robot Storage Box operations
that are explicitly excluded. In the November 2026 revision, two supported
traffic-warning updates are marked deprecated, leaving 87 active operations.

`v0.75.0` implements the shared bounded Robot form codec used by later active
POST operations. This is protocol support, not endpoint coverage: no active
Robot operation row becomes implemented until its assigned endpoint-family
milestone.

`v0.76.0` implements protected Robot credentials, exact official scope, and
lockout-aware attempt generations. Authentication rejection closes a
generation until replacement or explicit caller reconfirmation. Robot attempts
own a non-hashable opaque lineage so they can cross task boundaries without
borrowing credentials; rotation makes older responses stale. This also is
protocol support rather than endpoint coverage and performs no live request.

`v0.77.0` implements strict bounded decoding for authentication rejection,
invalid input, quota exhaustion, maintenance, and the source-locked general
provider error. Unknown status or code values fail closed and cannot become
transient transport failures. This remains protocol support rather than an
implemented Robot operation row.

`v0.78.0` implements the first endpoint family: canonical server-number list,
get, and rename requests, complete bounded summary/detail models, capability
flags, finite statuses, checked response decoding, and explicit preservation
of `null` versus empty subnets. The two deprecated server-IP route aliases are
excluded and cannot be constructed.

`v0.79.0` implements all nine cancellation operations across server, IP, and
subnet identities. It adds protected canonical targets and dates, explicit
scheduling and reservation intent, destructive retry-denied metadata, exact
JSON/empty response policy, request-bound destructive permit execution,
identity binding, exact reservation acknowledgement, and strict conflict
decoding.

`v0.80.0` implements all six single-IP and separate-MAC operations. It adds an
optional canonical server filter, exact partial traffic-warning forms,
canonical protected lowercase EUI-48 values, bounded assignment/network/MAC
models, request-bound mutation and destructive permits, and strict identity,
network, update-acknowledgement, and nullable-MAC conflict checks.

`v0.81.0` implements all six subnet and subnet-MAC operations. It adds the
optional IPv4 server filter, nullable assignment metadata, non-empty traffic
updates, explicit selected-MAC forms, bounded selectable MAC maps, exact
request association, and direct/shared mutation and destructive permits.
Canonical route identities may retain host bits because the official examples
do; family-specific masks and gateway membership remain mandatory, and the
mathematical network and IPv4 broadcast values are derived from the response.

`v0.82.0` implements all three reset operations. Reset execution can only be
constructed from a 30-second authenticated detail snapshot tied to the
transport credential lineage and one capability advertised by that snapshot.
Raw decoding is non-authorizing. Its sensitive form is destructive,
non-idempotent, never automatically retried, and executable only through an
exact request-bound strong-digest permit with dispatch-time credential and
freshness revalidation. Action responses bind both address families, any
returned server number, and the exact requested reset type.

`v0.83.0` implements all four failover operations. Failover route identities
are canonical protected addresses paired with contiguous masks; host bits,
cross-family masks or destinations, duplicate list routes, unknown fields, and
response identity substitutions are rejected. Reroute and route deletion are
non-idempotent and never automatically retried. Reroute requires a mutation
permit and exact destination acknowledgement; deletion requires a destructive
permit and the official JSON acknowledgement with `active_server_ip: null`.

`v0.84.0` implements both Wake-on-LAN operations using canonical positive
server numbers only. Sending a packet has no direct number-only constructor:
an authenticated `GET /wol/{server-number}` must first prove provider
availability for the same credential lineage. That evidence expires after 30
seconds and is rechecked at dispatch. Sending is a non-idempotent mutation,
requires an exact request-bound strong-digest permit, and is never
automatically retried. Both success paths require the exact three-field server
identity and independently cap the JSON body at 16 KiB. Send acknowledgement
must match all three fields from authenticated discovery. Request types expose
the documented 500 discovery/hour and 10 send/hour allowances without
performing implicit throttling. Deprecated IPv4 path aliases are intentionally
absent.

`v0.85.0` implements all 15 active boot-configuration operations for the
overview, Rescue, Linux, VNC, and Windows families. Requests use canonical
server-number paths, bounded selectors and key fingerprints, atomic sensitive
forms, exact operation metadata, and the documented 500-request/hour quota.
All mutations are non-idempotent and never automatically retried; Linux, VNC,
and Windows activation is destructive. Strict checked decoding binds identity,
family, selector, language, and final state to the exact request while retaining
generated passwords and keys only in protected redacted storage. Deprecated
request fields remain unavailable, and source-locked deprecated response
fields are validated then discarded.

`v0.86.0` implements all five active reverse-DNS operations. Canonical
addresses and bounded lowercase DNS names feed exact list/get/set/update/delete
requests. Set and update require request-bound mutation permits; delete
requires a request-bound destructive permit. Strict decoding rejects duplicate
list identities and binds mutation acknowledgements to the exact requested IP
and PTR. Delete accepts only the documented empty `200` response.

`v0.87.0` implements the active Robot traffic query. Exact protected intervals,
distinct repeated IP/subnet targets, and optional single-value mode feed an
explicitly admitted read-only `POST`. Incremental strict decoding preserves
non-negative decimal tokens and binds every returned target, interval, and
granularity to the request.

`v0.88.0` implements all five active Robot SSH-key operations. Protected names
and canonical MD5 path fingerprints feed exact list/create/get/rename/delete
requests. Checked responses parse normalized OpenSSH key wire, reconcile
algorithm and size, verify provider MD5, compute SHA-256, reject duplicate
lists, and bind mutations to the exact requested name and key identity.

`v0.89.0` implements all eight active Robot firewall and firewall-template
operations. Bounded ordered rules preserve provider evaluation order, canonical
IPv4 selectors and port ranges reject ambiguous input, and distinct inline and
template replacement intents make the provider field conflict unrepresentable.
Checked responses retain exact server/template request identity and mutation
outcomes, while account metadata remains protected and redacted.

`v0.90.0` implements all seven active Robot vSwitch operations with bounded
VLAN/name/member models, exact repeated membership forms, strict list/detail
and creation decoding, request-bound mutation/destructive permits, and an
explicit detail-read reconciliation boundary after bodyless acknowledgements.

`v0.91.0` implements all six active read-only Robot ordering-catalog
operations. Standard products, Server Auction products, per-server addons, and
account currency use exact source-locked paths, bounded protected values,
strict request-associated responses, and non-floating-point prices. Typed
catalog plans carry a mandatory current-price warning and cannot prepare a
purchase request.

`v0.92.0` implements all six active read-only Robot transaction operations.
Standard-server, Server Auction, and per-server addon list/detail requests use
exact source-locked paths and bounded strict response models. Lists represent
Robot's fixed 30-day window without invented pagination. Detail responses are
bound to the requested protected transaction ID, and server-result nullability
must agree with finite transaction state.

`v0.93.0` implements all three active billable Robot ordering mutations.
Standard-server, Server Auction, and per-server addon orders require
catalog-derived cost authority, exact request fingerprints, bounded sensitive
form preparation, no automatic retry, and transaction reconciliation after
uncertain delivery. CI and live smoke cannot invoke these routes.

`v0.94.0` exposes all 89 active operations through the exact-official-endpoint
typed Robot client. All 45 read-only operations execute directly; every state
change remains permit-gated. One credential generation admits one in-flight
request and closes after authentication rejection, cancellation, or
indeterminate post-dispatch failure.

`v0.95.0` adds ignored live evidence for the sole bodyless `GET /server`
inventory request. Credential-free staging, separate private Basic credential
files, Unix no-follow descriptor validation, a fixed root-owned launcher,
static output, and an exact-match transport test over the shared execution
function keep mutations, orders, invalid-login tests, retries, and GitHub
execution absent. Substring source inspection remains a secondary tripwire.

Robot implementation schedule:

| Group | Active | Deprecated | Planned Module | Milestone | Status |
| --- | ---: | ---: | --- | --- | --- |
| server | 3 | 0 | `cloud_sdk_hetzner::robot::server` | `v0.78.0` | implemented |
| cancellation | 9 | 0 | `cloud_sdk_hetzner::robot::cancellation` | `v0.79.0` | implemented |
| IP | 6 | 0 | `cloud_sdk_hetzner::robot::ip` | `v0.80.0` | implemented |
| subnet | 6 | 0 | `cloud_sdk_hetzner::robot::subnet` | `v0.81.0` | implemented |
| reset | 3 | 0 | `cloud_sdk_hetzner::robot::reset` | `v0.82.0` | implemented |
| failover | 4 | 0 | `cloud_sdk_hetzner::robot::failover` | `v0.83.0` | implemented |
| wake on LAN | 2 | 0 | `cloud_sdk_hetzner::robot::wol` | `v0.84.0` | implemented |
| boot configuration | 15 | 0 | `cloud_sdk_hetzner::robot::boot` | `v0.85.0` | implemented |
| reverse DNS | 5 | 0 | `cloud_sdk_hetzner::robot::rdns` | `v0.86.0` | implemented |
| traffic | 1 | 0 | `cloud_sdk_hetzner::robot::traffic` | `v0.87.0` | implemented |
| SSH keys | 5 | 0 | `cloud_sdk_hetzner::robot::ssh_keys` | `v0.88.0` | implemented |
| firewall | 8 | 0 | `cloud_sdk_hetzner::robot::firewall` | `v0.89.0` | implemented |
| vSwitch | 7 | 0 | `cloud_sdk_hetzner::robot::vswitch` | `v0.90.0` | implemented |
| ordering catalogs | 6 | 0 | `cloud_sdk_hetzner::robot::ordering` | `v0.91.0` | implemented |
| transactions | 6 | 0 | `cloud_sdk_hetzner::robot::ordering` | `v0.92.0` | implemented |
| ordering mutations | 3 | 0 | `cloud_sdk_hetzner::robot::ordering` | `v0.93.0` | implemented |
| legacy Storage Box | 0 | 16 | existing Console Storage Box modules | excluded | excluded |
| **Total** | **89** | **16** | | | |

All 89 active operations are request-, response-, error-, association-, and
client-complete. Live evidence intentionally covers one representative
read-only server inventory operation rather than claiming live execution of
every route.
