//! Collect successful protocol handoffs on the thread driving the offline fixtures.

use crate::std as test_std;
use alloc::collections::BTreeSet;
use cloud_sdk::{Method, operation::OperationId};
use core::cell::RefCell;

type Hit = (&'static str, &'static str, &'static str);

test_std::thread_local! {
    static HITS: RefCell<BTreeSet<Hit>> = const { RefCell::new(BTreeSet::new()) };
}

pub(crate) fn record(operation: OperationId, method: Method, mode: &'static str) {
    HITS.with_borrow_mut(|hits| {
        hits.insert((operation.as_str(), method.as_str(), mode));
    });
}

pub(crate) fn verify(table: &'static str, run: impl FnOnce()) {
    let mut expected = BTreeSet::new();
    for line in table.lines() {
        let mut columns = line.split('\t');
        let (Some(_key), Some(method), Some(operation), Some(_digest), None) = (
            columns.next(),
            columns.next(),
            columns.next(),
            columns.next(),
            columns.next(),
        ) else {
            unreachable!("malformed data-plane evidence")
        };
        for mode in ["blocking", "send", "local"] {
            assert!(
                expected.insert((operation, method, mode)),
                "duplicate fixture"
            );
        }
    }
    assert!(!expected.is_empty());
    HITS.with_borrow_mut(BTreeSet::clear);
    run();
    HITS.with_borrow(|hits| assert_eq!(&expected, hits));
}
