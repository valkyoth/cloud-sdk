# cloud-sdk 1.1.4

Security-Review: PASS
Pentest: PASS
Publication: PENDING

All six crates target 1.1.4, based on v1.1.3. Development now uses Rust
1.101.0; Rust 1.92 remains the minimum. The CI matrix retains 1.100.1.
Cargo Deny moves to 0.22.3 and the fuzz harness uses nightly-2026-12-25.
The four lockfiles and SBOMs include updated TLS, HTTP, runtime, Serde,
sanitization and build dependencies. SPDX 0.13.8 supports the MSRV again.

The [independent review](../security/pentest/v1.1.4.md) found no issues through
`6e305b28`. The subsequent base64-ng 2.1.4 patch was tested separately with
default features still disabled. No SDK runtime source changed after review.

## crates.io

The [February 1, 2027 change](https://blog.rust-lang.org/2026/12/18/crates-io-api-crate-versions/)
changes defaults rather than removing routes. Metadata without an include
selector accepts both the old expanded response and the new null sections.
Request keywords, categories or the default version explicitly when needed.
Stop using `include=full` and `include=versions` on crate details: the registry
will return HTTP 400. Use the sparse index or `VersionRequest::list` with
explicit page size and follow each checked continuation until complete.
The SDK does not retry or silently issue additional requests.

Version responses now validate optional `notable_files` analysis. Paths are
untrusted metadata, never instructions to access the filesystem. The data
access policy adds a ZIP dump option; dump parsing remains out of scope.

## Hetzner

Use `FloatingIpListRequest::with_ip` to filter floating IPs. Load balancer
types support sorting by ID, name and the limits for connections, services,
targets and assigned certificates. The operation-bound query supports repeated
sort keys. Robot's route inventory is unchanged.
