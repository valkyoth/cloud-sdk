# pacn admission

Reviewed 2026-12-30 for the optional Scaleway codecs only.

## Packages

| Package | Version | Scope | License | Default features |
| --- | --- | --- | --- | --- |
| `pacn` | `0.1.0` | ingestion and remote-read | MIT | disabled |

Registry SHA-256: `a4ea08160b9540732c152e08969be265af37fefaadbb59d83c8db23128ab73c4`.

The [registry artifact](https://crates.io/api/v1/crates/pacn/0.1.0) is
not yanked. The cached archive, workspace and fuzz locks agree. The library
declares Rust 1.70, uses `no_std`, forbids unsafe code and has no build
script or third-party dependencies. The CLI is not built by the SDK.

## Ownership and maintenance

The [owner list](https://crates.io/api/v1/crates/pacn/owners) contains one
user, `jpeckenpaugh`, also the publisher of the [only registry release](https://crates.io/api/v1/crates/pacn)
on 2026-12-14. The [source repository](https://github.com/jpeckenpaugh/ldlt-pacn)
was created that day, last pushed on 2026-12-16 and not archived at review.
This short history gives no evidence of sustained maintenance, independent
review or timely incident response. A single maintainer is a continuity
and account-control risk. An archive hash establishes identity, not quality.

## Decision and limits

Keep this exact artifact for its allocation-free raw Snappy and gzip
encoders over caller-bounded storage. A gzip-only replacement would not
provide Snappy; copying the codec would move maintenance to this project.
Neither feature is on by default. [Ingestion](SCALEWAY_INGESTION.md) uses
compression only in production. [Remote Read](SCALEWAY_REMOTE_READ.md)
also decodes network input. It preflights the declared raw Snappy length,
caps both sizes, checks the actual output length and clears private output
on errors. No gzip response decoding is admitted. See the Remote Read
review for stack costs, malformed blocks and partial writes. The public
error exposes a codec category, not an upstream type.

Before updating or expanding use, recheck publisher and owners, source
history, license, advisories, feature graph and archive diff. Rerun codec
fixtures, failure cases and feature-isolated builds. An ownership transfer,
unaddressed defect, yank or inactive maintenance requires a fresh decision;
disable the affected feature or replace the codec if it cannot be qualified.
Do not admit a new version solely because it is available. The offline
admission check verifies the recorded pin and locks, not live ownership.
