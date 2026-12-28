# Scaleway C78b: allocation failures

Offline unit tests only. Run the six focused cases from the workspace root:

```sh
cargo test --locked --offline -p cloud-sdk-scaleway --no-default-features \
  --features control --lib -- allocation:: allocation_failure_preserves_http_evidence
```

The [one-shot fault](../crates/cloud-sdk-scaleway/src/allocation.rs) is
compiled only for unit tests with `alloc`. It selects a growth site and
ordinal on the current thread. A selected `Vec::try_reserve` or
`try_reserve_exact` receives `usize::MAX` for non-zero-sized elements.
The real reservation returns a capacity error before allocating. The normal
provider code maps that error. An unreached fault fails the test; scope exit
clears the hook. No allocator replacement, network, or external credentials.

- Protected JSON: fail stack creation and insertion of a decoded key/value.
  No partial tree escapes; `CodecError::Allocation` remains distinct from
  `Limit`. Parsing recovers, and other threads do not inherit the fault.
- [Control requests and responses](../crates/cloud-sdk-scaleway/src/control/api/tests/allocation.rs):
  target and body failures return `ContractError::Allocation` before send;
  fingerprint scratch failure returns `PlanError::Allocation` without a permit.
  The original request and prepared bytes remain reusable. Failed reads clear
  caller buffers. After checked HTTP, decode failure clears both buffers and
  returns no response. Delivery stays checked, the error is `ResponseStarted`,
  and a second matching mock exchange remains unused.
- [HTTP 429](../crates/cloud-sdk-scaleway/src/control/execute/tests/failures.rs):
  error document allocation failure preserves status, retry delay and
  request-ID presence without exposing payload or parsed error details.

Blocking, Send and local mock futures run on the injecting thread. This is
representative coverage of fallible reserve paths, not physical OOM, hidden
allocations in dependencies, allocator aborts, or inspection of freed memory.
No live operation, retry or new successful contract evidence is recorded.
