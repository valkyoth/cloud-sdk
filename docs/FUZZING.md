# Fuzzing

The repository has a non-published `cargo-fuzz` package under `fuzz/`. It is
excluded from the production workspace so nightly Rust, libFuzzer, sanitizers,
and fuzz-only dependencies cannot enter a published crate or its `no_std`
dependency graph.

## Pinned Tooling

| Component | Version |
| --- | --- |
| Rust nightly | `nightly-2026-12-25` |
| `cargo-fuzz` | `0.13.2` |
| `libfuzzer-sys` | `0.4.13` |

Install the exact tools:

```sh
rustup toolchain install nightly-2026-12-25 --profile minimal
cargo install --locked cargo-fuzz --version 0.13.2
```

The normal stable gate validates target layout, formatting, the locked
dependency graph, complete ordered TOML binary name/path inventory, all-target
warning-denied Clippy, and named seeds. Cargo automatic binary discovery is
disabled; the structurally checked inventory also supplies the smoke runner:

```sh
scripts/check_fuzz_harness.sh --metadata
```

The dedicated CI job and release gate build every target and replay 64 bounded
runs from temporary copies of the committed seeds:

```sh
scripts/check_fuzz_harness.sh --build
scripts/check_fuzz_harness.sh --smoke
```

## Targets

The 16 Scaleway targets, selector formats, generated boundaries and offline
coverage limits are listed in [Scaleway fuzz qualification](SCALEWAY_FUZZ.md).

| Target | Security boundary |
| --- | --- |
| `buffer_writers` | decimal, percent, and atomic JSON fixed-buffer writers |
| `request_targets` | origin-form paths, query validation, ordering, and encoding |
| `action_requests` | global and certificate action path/query buffer boundaries |
| `labels_dns` | labels, selectors, DNS names, endpoint paths, and record JSON |
| `pagination` | metadata coherence, entry bounds, traversal locks, and non-mutation |
| `quota_retry` | quota headers, Retry-After values, and bounded provider retry decisions |
| `retry_policy` | retry ownership, budgets, attempt state, and ambiguous delivery |
| `pagination_opaque` | protected cursor and marker history, cycles, and cleanup |
| `provider_links` | provider-link endpoint, method, operation, and target identity |
| `action_polling` | progress, policy, terminal state, and non-mutation |
| `response_envelopes` | bounded action, error, and pagination JSON envelopes |
| `response_content_type` | media-type essence, parameters, quoted strings, escapes, and bounded owned response metadata |
| `checked_response` | prepared-policy binding, source-locked operation decoding, typed success/error envelopes, invalid UTF-8, oversized integers, deep nesting, and malformed payload rejection |
| `cloud_special_responses` | metrics, zonefiles, and no-content operation response boundaries |
| `raw_response_parser` | incremental raw status/header/body parsing and exact limits |
| `raw_http1_wire` | complete HTTP/1 response-head and body boundary handling |
| `incremental_json` | chunk-invariant bounded decoding, early stop, duplicate keys, and independent JSON-validity admission |
| `robot_form` | Robot form ordering, repeated fields, HTML-form byte grammar, capacity atomicity, and complete output cleanup |
| `robot_error_protocol` | Robot status/code allowlists, quota, maintenance, and lockout classification |
| `robot_server_response` | Robot server list/detail/rename identity and protected model decoding |
| `robot_ip_parser` | differential canonical IPv4/IPv6 parsing and network policy |
| `robot_cancellation_response` | cancellation state, date, identity, and acknowledgement decoding |
| `robot_ip_response` | checked Robot IP list/detail/MAC/delete envelopes, bounded assignment state, canonical addresses/MACs, network consistency, and mutation outcome binding |
| `robot_subnet_response` | checked Robot subnet list/detail/MAC/set/delete envelopes, nullable assignments, prefix/gateway consistency, bounded selectable MAC maps, and mutation outcome binding |
| `robot_reset_response` | reset capability/detail bounds and request-bound execution evidence |
| `robot_failover_response` | failover route/state identity and mutation outcomes |
| `robot_boot_response` | Rescue, Linux, VNC, and Windows configuration variants |
| `robot_rdns_response` | reverse-DNS inventory, canonical addresses, and PTR identity |
| `robot_traffic_response` | bounded sparse traffic periods, exact decimals, and echoed query identity |
| `robot_ssh_key_response` | normalized public-key wire, fingerprint, size, and algorithm coherence |
| `robot_firewall_response` | ordered rules, templates, protected metadata, and reconciliation |
| `robot_vswitch_response` | VLAN, membership, route, gateway, and acknowledgement boundaries |
| `robot_ordering_response` | standard, auction, addon, currency, exact-price, and catalog identity boundaries |
| `cratesio_targets` | identifier/path/query encoding, independent percent-encoding oracle, atomic short-buffer rejection, credential input erasure |
| `cratesio_metadata` | bounded publish JSON, independent JSON admission, archive/framing length arithmetic and no-retry policy |
| `cratesio_continuation` | immutable origin/filter binding, continuation progress, numbered-page limits |
| `cratesio_redirect` | executed-response provenance, exact anonymous archive destination, rejection cleanup |

Crates.io deterministic tests share the fuzz exercise functions and explicitly
drive valid and rejected cases, including oversized metadata and continuation
inputs. Text targets exercise both raw bytes and a second variant without one
terminal LF, allowing readable corpus seeds to reach valid paths; deterministic
tests verify those exact committed seeds. The metadata target uses a
131,073-byte ceiling. Actual upload byte
framing, cancellation and transactional artifact streaming additionally have
provider unit/transport tests; the length-arithmetic fuzz target does not replace
those tests. The Python OpenAPI boundary has a separate deterministic campaign:

```sh
python3 scripts/test-cratesio-drift-campaign.py
```

That campaign checks 128 reproducible parameter, status, authentication and
schema mutations. A 64-run fuzz smoke is bounded smoke evidence, not exhaustive
path coverage or a long-running campaign.

Named seeds under `fuzz/seeds/` are synthetic valid and invalid cases derived
from source-locked API examples and SDK policy boundaries. Generated corpora
belong under ignored `fuzz/corpus/`; crashes belong under ignored
`fuzz/artifacts/`. Never seed from production responses, credentials, private
DNS data, request bodies, or logs.

The `incremental_json` corpus uses `.seed` files with the wire format
`[chunk_seed, stop_control, JSON payload...]`. Its deterministic integration
test verifies that the valid seed reaches `Complete` and the duplicate seed
reaches `DuplicateKey` before release fuzz smoke begins.

## Longer Runs

Use a temporary writable corpus so libFuzzer cannot add generated entries to
the reviewed seed directories:

```sh
target=response_envelopes
corpus="$(mktemp -d)"
trap 'rm -rf "$corpus"' EXIT
cp -R "fuzz/seeds/${target}/." "$corpus"
cargo +nightly-2026-12-25 fuzz run "$target" "$corpus" -- \
    -max_total_time=3600 -max_len=16384 -timeout=10
```

Targets perform no network, filesystem, environment, credential, or provider
operations. Most targets use a 16 KiB input ceiling. `raw_http1_wire` uses
`-max_len=66560` so mutations can cross the 64 KiB encoded response-head
boundary. Deterministic tests cover its below/exact/plus-one cases, the 8 MiB
body boundaries, and exact oversized model fields. `robot_reset_response` uses
a 1 MiB ceiling so mutations can reach realistic near-limit reset lists;
deterministic tests separately cover the exact 4,095/4,096/4,097 item boundary.
`robot_ordering_response` uses a 4 MiB ceiling plus one byte so mutations can
reach both the admitted list limit and its rejection boundary.

## Crash Reproduction

`cargo-fuzz` writes a crashing input under `fuzz/artifacts/TARGET/`. Preserve
the original file privately while investigating and replay it exactly:

```sh
cargo +nightly-2026-12-25 fuzz run response_envelopes \
    fuzz/artifacts/response_envelopes/crash-HASH
```

Minimize only after exact replay succeeds:

```sh
cargo +nightly-2026-12-25 fuzz tmin response_envelopes \
    fuzz/artifacts/response_envelopes/crash-HASH
```

Turn every confirmed SDK defect into a deterministic regression test in the
owning published crate. A sanitized minimal input may become a named seed only
after checking that it contains no secret, customer, production, or billable
resource data. Do not commit generated hash-named corpus files or artifacts.

For a release finding, record the target, exact command, sanitizer result,
root cause, remediation commit, and deterministic regression in temporary
`PENTEST.md`. Remove that scratch file after remediation and retest.
