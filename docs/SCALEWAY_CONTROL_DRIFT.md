# Scaleway Control-Plane Drift

This is the control-plane component of the Scaleway drift gate, not a release
qualification or a support claim. It never writes an accepted lock, changes
the [September follow-ups](../provider-drift/scaleway/followups.json),
reads cloud credentials, or calls a cloud resource API.

## Commands

The existing read-only [Provider API Drift workflow](../.github/workflows/hetzner-api-drift.yml)
compares Scaleway separately from Hetzner on its weekly or manual run.
It cannot apply a change. For a fresh checkout, first run
`cargo fetch --locked --manifest-path tools/prepared-coverage-check/Cargo.toml`
to cache the dependencies for the offline parser build.

From the repository root, run `python3 scripts/check_scaleway_drift.py` for
the combined offline gate. Add `--fetch` to observe both the live control
plane and the [data planes](SCALEWAY_PROTOCOL_INVENTORY.md). Use `--release`
to additionally require execution coverage. Public developer documents use
the system curl (8.4 or newer) with its configuration disabled, exact HTTPS
origins, no redirects/proxies, an enforced byte cap and an outer deadline.
The data-plane observer resolves the official docs-content revision once,
compares the Markdown and MDX pages in complete Git trees and reprojects
the reviewed provider support tables. New, removed or modified pages need
review regardless of filename. Whitespace-only changes still count.

The [reviewed discovery tree](https://github.com/scaleway/docs-content/tree/15bd128a8379aaa4a54e604183aa4b94c824de5d)
is independent of the immutable [compatibility references](SCALEWAY_PROTOCOL_INVENTORY.md).
The [December 30 comparison](https://github.com/scaleway/docs-content/compare/87dcf1a167d811bacd52a6585a6e18d4735a3ba8...15bd128a8379aaa4a54e604183aa4b94c824de5d)
covered the same 1,844 pages. Two account help pages changed their
login and support guidance. The Elastic Metal guide updated guest network
configuration for cloud-init. No remote API, protocol source or SDK
permission changed, so only the discovery tree moved.

The December 29 comparison covered 1,844 pages. Data Orchestrator split
out its task documentation and clarified workflow retries. That retry
count belongs to the submitted workflow, not the SDK transport. The other
edits concern serverless concepts, email privacy and web hosting setup.
No locked protocol source changed. The separate [control refresh](SCALEWAY_SOURCE_INVENTORY.md#december-29-source-refresh)
changed four schemas without changing the route set.

When a tree changes, inspect the complete diff before moving `TREE_REV`.
Compute `TREE_SHA256` over `canonical_bytes(pages(get, revision))` with
`scripts/scaleway_protocol_drift.py`. Both fields are review inputs,
not auto-updates. Only move `DOC_REV` after recapturing and reviewing the
protocol sources themselves. A tree update cannot waive a byte or
permission-projection mismatch in one of those sources.

Both modes validate the exact reference tables for [Remote Read](SCALEWAY_REMOTE_READ.md)
and [ingestion](SCALEWAY_INGESTION.md). A live comparison additionally
retrieves all 33 pinned public codec files. This checks the selected
protocol revisions, not whether an upstream project made a newer release.
Run `python3 scripts/check_scaleway_codec_pins.py --fetch` to isolate these
comparisons. Review these pins again before broadening codec support.

To isolate the control-plane component and run offline tests:

~~~sh
python3 scripts/scaleway_control_drift.py
python3 scripts/test-scaleway-control-drift.py
python3 scripts/test-scaleway-inventory.py
~~~

The only live mode is explicit:

~~~sh
python3 scripts/scaleway_control_drift.py --fetch
~~~

To retain a review candidate, add a new directory to that command. Replay
uses only the candidate archives and the current checkout's accepted evidence:

~~~sh
python3 scripts/scaleway_control_drift.py --fetch --capture /tmp/scw-control-candidate
python3 scripts/scaleway_control_drift.py --compare /tmp/scw-control-candidate
~~~

- Exit 0: offline reconstruction and exact scope review succeeded,
  or a complete comparison found neither changes nor unresolved candidates.
- Exit 1: a complete comparison requires review. This includes raw byte changes,
  build churn and unresolved baseline candidates.
- Exit 2: evidence, parsing, retrieval, reporting or arguments are incomplete
  or invalid. A partial report is not a successful observation.

The December 2026 lock has 95 sources, 91 schemas and 1,544 operations.
The [December scope decisions](SCALEWAY_SOURCE_INVENTORY.md#december-scope-decision)
classify the 17 raw discrepancies by exact source digest. JavaScript and
Python SDK head changes also require review. The previous September waiver
does not apply. The effective baseline has **zero** unresolved candidates.
An identical, complete comparison exits 0; the raw discovery count alone
does not trigger exit 1. Offline success establishes neither freshness nor
complete execution coverage.

## How To Read Drift

The [C1 inventory](SCALEWAY_SOURCE_INVENTORY.md) is rebuilt through its
original observer and checked against the exact lock before any live request.
The preview uses the same bounded sources, non-executing index and catalog
discovery, Rust YAML bridge, reference checks and operation validation. It
derives schema URLs from the approved index, route and version. Links, JS
asset names inside the processed registry, SDK metadata URLs and schema
references never select a download destination. The source-file registry
must agree with the catalog, and the processed download registry, when
present, must also agree. Discovery changes outside the reviewed literal
grammar require a parser review.

The [neutral drift engine](PROVIDER_DRIFT.md) validates and compares in-memory
models. The actual index is the neutral source root. The C1 source list exceeds
the neutral 32-source limit and includes a query-bearing SDK tree URL, so
member evidence uses rows with URL digest, byte count and raw SHA-256 under
the C1 retrieval policy. No global limit or URL policy is relaxed. The SDK
comparison uses the locked index as its stable context so it can report
independently when documentation fails.

- Index words and links are compared separately from the documentation build,
  index bytes and JS bundle. A change to visible prose is policy evidence,
  not proof that a particular runtime rule changed.
- Family, catalog route/version, visibility, metadata and separate-document
  entries are compared. A new family can be inspected with no owners in drift
  mode only. C1 still rejects it. A linked data-plane entry is never fetched
  as a control-plane schema.
- Operations are keyed by documentation route, version, method and path.
  Moving an operation produces removal and addition. Each operation has a
  direct fingerprint; shared components and inherited settings are compared
  at their definition sites, not expanded into every consumer.
- A full typed schema fingerprint includes compositions, defaults, required
  and nullable fields, bounds, statuses, media, headers, auth, servers,
  extensions and descriptions. Mapping order does not matter. Array order
  and exact decimal representations are retained. The whole-document
  comparison includes unused components and policies outside named neutral
  categories; it does not guess retry, cost or idempotency semantics.
- Nested changes include RFC 6901 pointers. For example, a new optional field
  appears at `/components/schemas/Result/properties/optional`. A changed
  description or summary is marked as prose. Unprintable or noncanonical
  keys and operation identifiers are represented by a digest. Values,
  document bodies, release prose and worker diagnostics are not printed.
  A raw schema change without a parsed change is marked as bytes only;
  it still needs review.

## SDK And Changelog

The pinned recursive Go SDK tree and the original Billing source remain
independent evidence. The live comparison also resolves the official
[Go SDK main ref](https://api.github.com/repos/scaleway/scaleway-sdk-go/git/ref/heads/main)
once and checks the complete recursive tree at that exact commit. Generated
file blob identities, normalized family/version pairs, SDK-only conflicts,
the revision and the legacy `CHANGELOG.md` blob are compared. These are not a
Go type checker or proof of public availability.

The [official SDK release notes](https://github.com/scaleway/scaleway-sdk-go/releases)
are separate from the legacy file. The observer fingerprints notes published
after the accepted observation time, including prereleases. The single bounded
30-release window must reach a release on or before that time; a gap requires
review, not implicit pagination. C1 does not lock historical release bodies,
so edits to older notes cannot be reconstructed this way. This is not a mirror
of the [product changelog](https://www.scaleway.com/en/docs/changelog/).

If documentation fails, SDK results are explicitly compared with the locked
catalog and the overall run fails. An unavailable source, redirect, bot
challenge, 404, timeout, malformed tree or partial registry is never interpreted
as a removal. Do not retry with credentials or work around a challenge.

## Review And Refresh

A candidate shares C1's limits across the two source groups: 256 sources,
10 MiB each, 128 MiB total, 60 seconds per fetch and 30 minutes for retrieval.
Discovery and YAML parsing keep their own 30-second worker deadlines. Each
neutral model and report is limited to 2 MiB and 4,096 rows per category.
The human review has a shared 2 MiB, 8,192-line and 2,048-character line
budget. An exceeded bound fails instead of producing a clean truncated diff.

1. Choose a new private directory outside `provider-drift`. Capture creates
   `sources/<sha256>.gz` archives and writes `control-observation.json` last.
   The manifest is a replay plan, not `inventory.json` or an approval. A failed
   run may leave partial archives. Never reuse that directory for capture.
2. Replay the candidate offline. Inspect raw differences, changed pointers,
   SDK releases and catalog visibility. Reconcile documentation and SDK
   conflicts against official public evidence. Do not infer exclusion from
   absence, deprecation or an SDK removal.
3. Review any new product, version, field or policy with its implementation
   owner. Update assignments, ledger and fixtures separately. A new family
   needs an explicit owner before a new C1 lock can be generated.
4. Stage a separate reviewed C1 capture following the
   [inventory instructions](SCALEWAY_SOURCE_INVENTORY.md). Reconcile any
   intervening source changes. Replace accepted evidence only in an explicit
   review; never rename the preview manifest into a lock or copy approval to a
   different digest. Re-run offline and live gates. Release still requires
   the C1 release check with zero unresolved candidates.
