use super::{
    ClientKernel, ClientWorkspacePool, ExampleOperation, FakeTransport, assert_cleared,
    assert_send, endpoint, ready, workspace,
};
use crate::client::ClientOperation;

#[test]
fn borrowed_operation_works_with_custom_hooks_in_every_mode() {
    let kernel = ClientKernel::new(FakeTransport::success(require_some!(endpoint())));
    let pool = require_ok!(ClientWorkspacePool::<1>::new());
    let operation: &(dyn ClientOperation<Error = _, Output = _, DecodeError = _> + Sync) =
        &ExampleOperation::read_only();
    let mut storage = [[0xa5; 128]; 4];

    let lease = require_ok!(pool.try_acquire(workspace(&mut storage)));
    let decoded = require_ok!(kernel.execute_blocking_with(
        operation,
        lease,
        |op, guard| guard.prepare(op),
        ClientOperation::decode_response,
    ));
    assert_eq!(decoded.status, 200);
    assert_cleared(&storage);

    let lease = require_ok!(pool.try_acquire(workspace(&mut storage)));
    let future = kernel.execute_async_with(
        operation,
        lease,
        |op, guard| guard.prepare(op),
        ClientOperation::decode_response,
    );
    assert_send(&future);
    assert_eq!(require_ok!(require_some!(ready(future))), decoded);
    assert_cleared(&storage);

    let lease = require_ok!(pool.try_acquire(workspace(&mut storage)));
    let future = kernel.execute_local_async_with(
        operation,
        lease,
        |op, guard| guard.prepare(op),
        ClientOperation::decode_response,
    );
    assert_eq!(require_ok!(require_some!(ready(future))), decoded);
    assert_cleared(&storage);
    assert_eq!(kernel.transport().calls(), 3);
    assert_eq!(pool.active_leases(), 0);
}
