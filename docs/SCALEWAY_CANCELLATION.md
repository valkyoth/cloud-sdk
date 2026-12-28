# Scaleway rotation and cancellation qualification (C78c)

These are ordinary offline Rust tests, not live qualification. They use synthetic
material, in-memory executors and controlled suspension points. Scoped threads
exercise real shared state. Assertions depend on the reached boundary, not on
thread order, sleeps or a wall-clock timeout.

## Rotation is specific to the owner

- [Native control clients](../crates/cloud-sdk-scaleway/src/control/tests.rs):
  blocking and async clones share a named-header credential. Two writers start
  behind a barrier. They receive generations 2 and 3 in either order; both
  handles then observe 3 and a retained snapshot still reports 1. No request
  is sent. This tests generation visibility, not which writer wins.
- [Provider transfers](../crates/cloud-sdk-scaleway/src/transfer/tests/cancellation.rs):
  a queued local download does not pin dispatch authority. Another thread can
  rotate; polling the old request then yields `StaleGeneration`, `NotSent`,
  a clean abort and zero calls. A fresh snapshot uses only the replacement
  in blocking, Send and local modes. In contrast, a Send upload waiting on its
  second source read holds the generation. A worker's conditional and explicit
  rotations, revocation and competing reservation all return `DispatchBusy`.
  Dropping the upload wipes stream and response scratch and rejects the old
  generation. Conditional refresh cannot revive it; explicit replacement can.
  A delayed old revocation cannot affect the new generation.
- [Registry](SCALEWAY_REGISTRY.md) `Access::staged` consumes one scoped field.
  It is not a `Credentials` owner; the caller handles login renewal. These tests
  do not infer rotation, challenge replay or a fallback authentication scheme.
  The separate [typed login tests](../crates/cloud-sdk-scaleway/src/registry/tests/login.rs)
  cover snapshot rotation, scratch cleanup and rejection on cancellation after
  dispatch. Dropping an unpolled download leaves the generation available.

## Transfer checkpoints

Each case below covers both Send and local futures. Dropping a future does not
return a delivery error. Tests inspect the surviving buffers, sink, outcome,
generation and executor counts where exposed.

- [Ingestion](../crates/cloud-sdk-scaleway/src/ingestion/tests/http/cancellation.rs):
  one identity-encoded OTLP JSON log submission stalls before the first byte,
  inside the first partial body write, after checked EOF, or after staging a
  successful response but before the executor returns. A worker cannot rotate
  the expiring product token or revoke it at any of these points. Cancellation
  clears caller scratch, rejects the generation and blocks redispatch with
  that snapshot. There is one prepared POST and no receipt. Recovery requires
  explicit replacement with the same lifetime mode.
- [S3 producer](../crates/cloud-sdk-scaleway/src/storage/tests/producer.rs):
  an approved PUT uses identity, signed chunks or a signed SHA-256 trailer.
  Unpolled drop leaves the snapshot usable. Drop after a strict prefix of the
  wire entity or after EOF and a staged response rejects it. Stream, body
  and header scratch are cleared in every case.
- [S3 ranges](../crates/cloud-sdk-scaleway/src/storage/tests/transfers/cancellation.rs):
  two separately approved GETs share the original signing snapshot. Unpolled
  drop leaves the sink untouched. Cancelling a pending first or second
  response rejects the generation; only the second has three tentative bytes
  to roll back. After classification the reservation is released. Cancelling
  in the first write or final commit rolls back three or six bytes exactly
  once and leaves the generation open. Rotation on another thread during the
  first write succeeds: the second range is approved but fails signing before
  dispatch. There is one GET, one rollback and no switch to the new generation.
  The separate `Downloaded` publication test starts with already verified
  buffered bytes: unpolled drop clears scratch without touching the sink,
  while drop during a write or commit rolls back the transaction once.
- [Registry](../crates/cloud-sdk-scaleway/src/registry/tests/authenticated/cancellation.rs):
  a staged pull dropped before polling or after executor entry but before
  starting the driver gets one clean fallback abort (`NotStarted`). During
  a tentative write or verified commit the driver records `Cancelled` and
  one `RollbackRequired` abort; the outer guard cannot double-abort. The
  pending write has acknowledged zero bytes even though the sink has staged
  three. PATCH and final PUT are dropped unpolled, during the first read,
  after a prefix, or awaiting EOF after the declared length. No new offset or
  publication receipt is returned. The staged field and scratch are cleared.

## Existing evidence

Paths below are relative to `crates/cloud-sdk-scaleway` unless noted.

- `src/credentials/tests/dispatch.rs` covers exclusive preparation, revocation,
  stale and foreign refresh, expiry, cancellation and pair consistency.
  `src/transfer/tests/{scope,lifecycle}.rs` covers preflight, unpolled drop,
  response classification, length mismatch and cancellation during commit.
- `src/signing/tests/streaming.rs` covers a dropped signing chain.
  `src/storage/tests/{boundary,transfers}.rs` covers staged raw cancellation,
  buffered sink cancellation and range integrity or consent failure.
  `src/registry/tests/stream.rs` covers digest validation and abort on admission
  failure. `src/ingestion/tests/http/failures.rs` covers unpolled drop,
  incomplete bodies, uncertain delivery and rejected acknowledgments.
- `src/cockpit/tail/tests/cancellation.rs` covers handshake and read cancellation,
  deadlines, revocation and rotation inside an event visitor. The delivery
  tests under `tests/{cockpit,remote_read,messaging_submit}` distinguish
  pre-handoff cancellation from uncertain in-flight delivery.
- `src/workflow/tests/dispatch.rs` and `src/control/execute/tests/cancellation.rs`
  test spent authority and reconciliation even for an abandoned unpolled
  execution. Credential availability is not permission to replay.
- Separately, `cloud-sdk` streaming I/O tests cover interrupted sink writes
  and commit. Existing `cloud-sdk-reqwest` named-header and transfer tests
  use loopback to check in-flight header selection and cancellation cleanup.
  Those socket tests are outside this send-free qualification.

## Limits and reproduction

No blocking I/O preemption, remote rollback, proof of non-delivery after
handoff, exhaustive scheduling, or erasure of caller copies or network buffers
is asserted. The executor must honor the transfer contract after handoff.
A transactional sink must hide tentative bytes and roll them back synchronously.
Reconcile possible remote effects before any separately authorized new attempt.
See [credentials](SCALEWAY_CREDENTIALS.md) and [transfers](SCALEWAY_TRANSFERS.md).

From the repository root, with the locked dependencies already cached:

```sh
cargo test --locked --offline -p cloud-sdk-scaleway --all-features --lib -- \
  ::cancellation:: cancellation_clears_scratch official_clients_install_one_named_credential
cargo test --locked --offline -p cloud-sdk-scaleway --all-features --lib --tests
```
