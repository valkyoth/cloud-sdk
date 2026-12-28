# Rejected Abstractions Digest

## v1.2.0

No SDK-wide provider enum, resource-discovering client, implicit clock,
process-wide credential search, transparent mutation retry or generic
compatible-service fallback. Separate protocol features preserve the
transport-free default; local control bindings stay in the same
[provider](SCALEWAY_SERVICES.md).

## crates.io Commit 11

No new provider helper crate, mandatory HTTP dependency, archive extractor or
hash implementation is added. Existing checked JSON execution and stream
accounting are reused. Static streaming requires an explicit trusted adapter
and SHA-256 hook; a buffered raw executor is not relabeled as streaming.
Arbitrary location text never becomes an executable credential-bearing URL.
Statistics remain bounded provider metadata rather than a dependency resolver,
bulk crawler or clock-derived freshness guarantee.

This document consolidates rejected release designs. Earlier complete snapshots remain available from their signed Git tags and repository history.

Add future release sections here instead of creating another version-named file. Current policies live in the focused documents linked from each release note and in the release roadmap.

## v0.62.0

**Status:** historical reviewed snapshot  
**Topics:** Provider Enum In Core; One Generic Resource Map; A Second Response Decoder; Provider-Specific Neutral Hooks; Unprotected PEM Or Zonefile Strings  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.62.0/docs/REJECTED_ABSTRACTIONS_0.62.0.md)

## v0.63.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** One Generic Resource Model; Closed Enums For Provider Strings; Generated Rust Types From Untrusted Live Input; Untyped Serde Values In Public Results; Infallible Recursive Cloning; Payload-Bearing Diagnostics  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.63.0/docs/REJECTED_ABSTRACTIONS_0.63.0.md)

## v0.64.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** Binary Floating-Point Public Results; Flattened Composite Actions; Null As Absence; Closed Error-Code Rejection; Infallible Complete-Metrics Clone  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.64.0/docs/REJECTED_ABSTRACTIONS_0.64.0.md)

## v0.65.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** Generic DNS Resources; Unfiltered Field Trees; Closed Response RR Types; Implicit Legacy TSIG Support; New Base64 Dependency  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.65.0/docs/REJECTED_ABSTRACTIONS_0.65.0.md)

## v0.66.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** Generic Resource Identities; Public Secret-Bearing Fields; Open Certificate-State Strings; Infallible Boxing For Enum Layout; Certificate Parsing Dependency  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.66.0/docs/REJECTED_ABSTRACTIONS_0.66.0.md)

## v0.67.0

**Status:** release candidate; pentest and retest passed.  
**Topics:** Generic Console Resources; One Shape For Every Create Response; Public Dynamic Fields; Reparse Serialized Paths For Response Identity; Structural Equality For Dynamic Models; Unbounded Provider Collections; Infallible Boxing For Composite Layout; One Monolithic Storage Model File  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.67.0/docs/REJECTED_ABSTRACTIONS_0.67.0.md)

## v0.68.0

**Status:** implementation complete; pentest required.  
**Topics:** A Second Operation Registry; Runtime Reflection; Treating Rejecting Enum Variants As JSON Bodies; Reintroducing Deprecated Adapters; A New Published Crate  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.68.0/docs/REJECTED_ABSTRACTIONS_0.68.0.md)

## v0.69.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** A Separate Hetzner Client Crate; Runtime Service Selection; Executable Custom Endpoints By Policy Substitution; Hidden Storage Allocation; Internal Queue, Runtime, Or Retry Loop; Direct Mutation Convenience  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.69.0/docs/REJECTED_ABSTRACTIONS_0.69.0.md)

## v0.70.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** Hand-Written Per-Operation Methods; Direct State-Changing Convenience Calls; Client-Owned Buffers; Implicit Retry Or Runtime Selection; Executable Custom Endpoints; A Separate Hetzner Client Crate  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.70.0/docs/REJECTED_ABSTRACTIONS_0.70.0.md)

## v0.71.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** Hand-Written DNS Method Classification; One Untyped Provider Client; Direct DNS Mutation Convenience Calls; Owned Hidden Request Storage; Executable Custom Endpoints; Retaining Experimental FIPS  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.71.0/docs/REJECTED_ABSTRACTIONS_0.71.0.md)

## v0.72.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** Hand-Written Security Method Classification; One-Step SSH-Key Rotation; Owned Private-Key Request Objects; Direct Security Mutation Calls; Executable Custom Endpoints  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.72.0/docs/REJECTED_ABSTRACTIONS_0.72.0.md)

## v0.73.0

**Status:** release candidate; pentest passed with no findings.  
**Topics:** Hand-Written Storage Method Classification; Automatic Product Selection Or Cost Approval; Automatic Password Generation Or Rotation; Automatic Snapshot Rollback; Executable Custom Endpoints  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.73.0/docs/REJECTED_ABSTRACTIONS_0.73.0.md)

## v0.74.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** Generating Runtime APIs From Fetched HTML; Treating Every Deprecation As An Operation; Implementing Legacy Robot Storage Boxes; One Robot Milestone; YAML Response Support  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.74.0/docs/REJECTED_ABSTRACTIONS_0.74.0.md)

## v0.75.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** A Third-Party URL Or Form Dependency; A Map-Based Form Model; Returning A Bare Body Slice; Automatically Marking Named Fields Secret; Combining Credentials Or Network Execution; Implementing Deprecated Robot Storage Boxes  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.75.0/docs/REJECTED_ABSTRACTIONS_0.75.0.md)

## v0.76.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** Reusing Bare Basic Credentials As Robot Credentials; Automatic Retry After Authentication Rejection; Generation-Only Attempt Tokens; Hashing Owner Pointers; Reconfirming An Open Generation; A Mutex Held Across Network Execution; Public Username Or Password Accessors; Building A Robot Client Early  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.76.0/docs/REJECTED_ABSTRACTIONS_0.76.0.md)

## v0.77.0

**Status:** implementation complete; pentest required.  
**Topics:** Unknown-Code Transient Fallback; One Generic Robot Error String; Automatic Maintenance Or Quota Retry; Parsing Directly With serde_json; Heap-Boxing The Quota Variant; Building A Robot Client Early  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.77.0/docs/REJECTED_ABSTRACTIONS_0.77.0.md)

## v0.78.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** Reusing Cloud JSON Preparation; Server ID Or IP Union; Optional Update Fields; Unchecked Success Decoder; Flattening Nullable Subnets; Copyable Topology Models; Copied Duplicate Keys; Scalar-Backed Parser Models; Collapsed Protected Parse Errors; Permissive Future Fields And Statuses; High-Level Robot Client  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.78.0/docs/REJECTED_ABSTRACTIONS_0.78.0.md)

## v0.79.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** One Generic Cancellation Request; String Schedules And Addresses; Inferred Location Reservation; Automatic Retry For Revoke; One Permissive Date Field; High-Level Robot Client  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.79.0/docs/REJECTED_ABSTRACTIONS_0.79.0.md)

## v0.80.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** One Free-Form IP Request; String Addresses And MACs; Empty Or Map-Based Traffic Updates; Automatic MAC Retry; Unbound Checked Responses; High-Level Robot Client  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.80.0/docs/REJECTED_ABSTRACTIONS_0.80.0.md)

## v0.81.0

**Status:** implementation stop; pentest required.  
**Topics:** Require Host Bits To Be Clear; Reuse The Single-IP MAC Model; Implicit MAC Selection; Unbounded Map Or Generic JSON; Automatic Retry; Address-Only Default Restoration; Global Subnet Error Admission  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.81.0/docs/REJECTED_ABSTRACTIONS_0.81.0.md)

## v0.82.0

**Status:** implementation stop; pentest required.  
**Topics:** Raw-Detail Or Server-Number-Only Execute Constructor; Caller-Supplied Credential Scope As Provenance; Free-Form Reset Type; Mutation Permit For Read Requests; Exact Sensitive Fingerprint; Automatic Retry; Generic Execute Preparation Or Type Erasure; Require Action Server Number; Global Reset Error Admission  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.82.0/docs/REJECTED_ABSTRACTIONS_0.82.0.md)

## v0.83.0

**Status:** implementation stop; pentest required.  
**Topics:** Generic Address Strings; CIDR Text As Provider Identity; Treat DELETE As No Content; Retry DELETE As Idempotent; One Mutation Permit Type; Automatic Destination Health Checks  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.83.0/docs/REJECTED_ABSTRACTIONS_0.83.0.md)

## v0.84.0

**Status:** release review complete; pentest and final retest passed.  
**Topics:** Server Address Path Identity; Direct Send Constructor; Generic Prepared Mutation; Automatic Retry; Destructive Permit; Empty Success Or No-Content Policy  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.84.0/docs/REJECTED_ABSTRACTIONS_0.84.0.md)

## v0.85.0

**Status:** implementation stop; pentest required.  
**Topics:** One Generic Boot Request; Deprecated Address And Architecture Inputs; Plain Secret Strings; Status-Only Mutation Success; Automatic Retry; Provider-Specific Boot Permit Layer  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.85.0/docs/REJECTED_ABSTRACTIONS_0.85.0.md)

## v0.86.0

**Status:** implementation stop; pentest required.  
**Topics:** One Free-Form Reverse-DNS Request; Generic Unvalidated PTR Text; Resource-Wide Mutation Authorization; Automatic Set/Update Fallback Or Retry; Status-Only Mutation Success; Live DNS Resolution In The Provider Crate  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.86.0/docs/REJECTED_ABSTRACTIONS_0.86.0.md)

## v0.87.0

**Status:** implementation stop; pentest required.  
**Topics:** Treat Every POST As A Mutation; Treat Every Read-Only POST As Directly Safe; Caller-Declared Read-Only POST Approval; Cached Approval Boolean; Full-Tree Traffic Decoding; Repeated Linear Target Binding; Floating-Point Traffic Values; Gregorian Date Enforcement  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.87.0/docs/REJECTED_ABSTRACTIONS_0.87.0.md)

## v0.88.0

**Status:** implementation stop; pentest required.  
**Topics:** MD5 As The SDK Identity; Unchecked Provider Metadata; One Generic Key Mutation; Public Raw Decoding  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.88.0/docs/REJECTED_ABSTRACTIONS_0.88.0.md)

## v0.89.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** Unordered Rule Collections; One Optional-Field Replacement Structure; Permissive Network Text; Generic Mutation Authority; Public Raw Decoding  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.89.0/docs/REJECTED_ABSTRACTIONS_0.89.0.md)

## v0.90.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** Optional Update Fields; Permissive Member Strings; Unbounded Membership; Generic Mutation Authority; Inferred Reconciliation; Public Raw Decoding  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.90.0/docs/REJECTED_ABSTRACTIONS_0.90.0.md)

## v0.91.0

**Status:** release candidate; pentest and final retest passed.  
**Topics:** Floating-Point Prices; Executable Catalog Plans; Generic Untyped Catalog JSON; One Universal Product Model; Automatic Retry  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.91.0/docs/REJECTED_ABSTRACTIONS_0.91.0.md)

## v0.92.0

**Status:** implementation stop; incremental pentest required.  
**Topics:** Invented Pagination; One Universal Transaction Model; Shape-Free Detail Decoding; Success From State Alone; Automatic Retry  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.92.0/docs/REJECTED_ABSTRACTIONS_0.92.0.md)

## v0.93.0

**Status:** implementation stop; incremental pentest required.  
**Topics:** Generic Mutation Permit; Automatic Retry; Caller-Asserted Reconciliation; CI Test Orders; Floating-Point Cost; Unsafe Lifetime Recovery  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.93.0/docs/REJECTED_ABSTRACTIONS_0.93.0.md)

## v0.94.0

**Status:** implementation stop; incremental pentest required.  
**Topics:** Custom Robot Endpoint; Universal Mutation Permit; Automatic Retry Or Authentication Replay; Synthetic Pager And Action APIs; Untyped Success Callback; Unsafe Borrow Extraction  
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.94.0/docs/REJECTED_ABSTRACTIONS_0.94.0.md)

## v0.95.0


Status: release candidate; pentest and final retest passed.

## Robot Live Execution In CI

GitHub secrets and automated Robot requests were rejected. Build tooling and CI
receive no credential path. The authenticated phase is an explicit local
operator action against a root-sealed reviewed artifact.

## One Combined Credential File

A username/password document, URL, JSON object, or `user:password` file was
rejected. Separate files preserve type boundaries, avoid delimiter parsing,
allow independent rotation, and make same-file mistakes detectable.

## Raw Credential Environment Variables Or Arguments

Raw secrets in command arguments or environment variables were rejected
because process listings, shell history, inherited build state, and diagnostic
tooling can retain them. Only private file paths reach the isolated runner.

## Generic Live Operation Selector

A family name, method/path, operation ID, or arbitrary test selector was
rejected. The Robot launcher selects one exact ignored test, and that test
constructs only `RobotServerListRequest`.

## Live Mutation, Ordering, Or Invalid-Login Tests

Mutations, reset, Wake-on-LAN, traffic POST queries, transactions, billable
orders, destructive calls, automatic retry, and intentional `401` testing were
rejected. They add state, cost, delivery ambiguity, or source-IP lockout risk
without being necessary to prove the read-only client path.

## Custom Robot Endpoint

Custom endpoint configuration was rejected because it could exfiltrate Basic
credentials. The provider-owned endpoint policy and `RobotClient::official`
both bind the request to `https://robot-ws.your-server.de/`.

## v0.96.0

### Unchecked Key/Value Query Builder As Coverage Evidence

The existing generic `QueryBuilder` was rejected as proof of provider support:
it cannot establish operation ownership, requiredness, cardinality, enums, or
upstream freshness. `SourceLockedQuery` retains caller-owned storage while
sealing those provider contracts.

### Automatic Inventory Refresh

Regenerating executable contracts during an OpenAPI lock refresh was rejected.
It could turn a new upstream option into an unreviewed support claim. Accepted
source drift intentionally leaves CI red until code, tests, and the inventory
are reviewed together.

### One Universal Array Encoding

Blindly applying OpenAPI default repetition was rejected because official
metrics prose requires comma separation. Only the two metrics `type` arrays
receive that explicit exception; ordinary arrays remain repeated parameters.

## v0.97.0

### Generic Metadata URL Or Authenticated Client

Arbitrary metadata URLs, HTTPS substitution, Cloud or Robot credentials,
redirects, proxies, retries, and ambient endpoint configuration were rejected.
The canonical service is an unauthenticated fixed IPv4 link-local HTTP origin;
generalizing it would create an SSRF and credential-exfiltration boundary.

### General YAML Dependency

A general YAML parser was rejected for the small fixed upstream subset. The
allocation-free decoder accepts only the exact summary and private-network
shape, bounded collections, canonical scalars, and reviewed cross-field rules.

### Automatic Scope Expansion

Treating new source operations as implicitly supported was rejected. OpenAPI,
Robot, metadata, and changelog drift remains a review stop until models,
execution, security evidence, and the finite scope statement change together.

## v0.98.0

### One Unified Feature Build As Complete Evidence

An all-feature build was rejected as the only feature proof because unification
can hide missing optional edges. Public portable and transport features are
checked independently before their combined graphs.

### Pretending Reqwest Is Portable Everywhere

Compiling provider models on Android, iOS, WASM, or bare metal does not make a
native reqwest/rustls transport available there. Optional transport dependencies
are target-qualified and unsupported selection fails with a crate-owned
diagnostic. Those targets use the provider-neutral transport traits.

### Platform Qualification As FIPS Evidence

Successful AWS-LC builds do not establish FIPS validation. FIPS features and
dependencies remain forbidden until the separately reviewed Brynja migration.

## v0.99.0

### Automated CI Publication

A GitHub release workflow, write-scoped token, and OIDC trusted-publisher path
were rejected for the pre-1.0 train. The reviewed process keeps publication as
an explicit local action after pentest, signed tag, local gates, CI, and CodeQL.
Any future trusted-publishing migration must remove the superseded credential
path and receive a separate security review.

### Repository-Pinned Signer As Authorization

A committed public key can verify a signature but cannot prove that its holder
remains an authorized maintainer. The release host and GitHub account own signer
authorization and rotation; the repository records exact procedures and signed
objects without storing private keys or adding a separate pentest-signing flow.

### Mutable Rollback

Moving tags, replacing releases, or attempting to overwrite crates was rejected.
Published evidence remains immutable; incidents use advisories, yanks where
needed, and a newly reviewed corrective version.

## v0.100.0

### CI Or General-Purpose Mutation Runner

A credentialed CI job and repository command accepting arbitrary operations,
endpoints, or resource IDs were rejected. They would turn test tooling into
standing infrastructure authority. Automated checks use exact mocked typed
paths; live mutation qualification is deferred to a separately reviewed future
boundary.

### Billable Robot Order As Release Proof

Purchasing a server was rejected as unnecessary cost and irreversible release
coupling. The exact catalog price, ceiling, permit, delivery, and reconciliation
path is qualified without dispatch; evidence must record that the order was
withheld and confirmed not applied.

### Mandatory Live Attestation For v0.100.0

A repository-required live mutation record was rejected after review because
the workspace provides no approved operator runner and ordinary release hosts
do not necessarily own disposable Cloud, DNS, Storage, and Robot resources.
Invented or self-attested evidence would weaken the release. v0.100.0 claims
only credential-free mutation safety coverage; any future live attestation must
arrive with its own executable boundary, cleanup model, and pentest.

## v1.0.0

### Compatibility Shim Or Feature Addition During Promotion

Adding convenience APIs, dependency changes, feature aliases, or corrective
behavior during the stable version promotion was rejected. v1.0.0 must remain
runtime- and dependency-equivalent to the published v0.100.0 candidate; later
additions use ordinary reviewed releases.

## v1.1.0 Candidate - crates.io Commit 9

### Catalog Runtime And Unrestricted Token Client

A provider-specific HTTP runtime, permissive Authorization override and bulk
crawler were rejected. Catalog reuses the existing private checked GET runner
and rate gate. Optional tokens have an explicit trusted blocking adapter
boundary; async authenticated clients remain later work. A separate Cargo
search profile avoids weakening full web-response validation. Included-version
schema projection preserves checked fields without implementing the later
version endpoint graph early. See [the catalog contract](CRATESIO_CATALOG_POLICY.md).

## crates.io Commit 10

Version execution reuses the private checked GET runner and schema engine,
not a new transport or provider crate. Requirements and target expressions
remain bounded metadata rather than introducing a resolver or execution
engine. The README JSON location does not become an automatic HTML fetcher,
renderer or credential destination. Explicit PerPage avoids exposing the
upstream legacy unpaginated default; see [the version contract](CRATESIO_VERSION_POLICY.md).
