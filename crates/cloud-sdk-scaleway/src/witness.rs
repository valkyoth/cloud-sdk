//! Collect successful protocol handoffs on the thread driving the offline fixtures.

use crate::std as test_std;
use alloc::collections::BTreeSet;
use cloud_sdk::{Method, operation::OperationId};
use core::cell::RefCell;

type Review = Option<(alloc::string::String, bool)>;
type Hit = (&'static str, &'static str, &'static str, Review);

test_std::thread_local! {
    static HITS: RefCell<BTreeSet<Hit>> = const { RefCell::new(BTreeSet::new()) };
}

fn hit(operation: OperationId, method: Method, mode: &'static str, review: Review) {
    HITS.with_borrow_mut(|hits| {
        hits.insert((operation.as_str(), method.as_str(), mode, review));
    });
}

#[cfg(feature = "registry")]
pub(crate) fn record(operation: OperationId, method: Method, mode: &'static str) {
    hit(operation, method, mode, None);
}

#[cfg(feature = "generative")]
pub(crate) fn reviewed(policy: crate::workflow::OperationPolicy, mode: &'static str) {
    use cloud_sdk::operation::RetryEligibility;
    assert_eq!(
        policy.metadata().retry_eligibility(),
        RetryEligibility::Never
    );
    let remote = policy == policy.require_remote_check();
    hit(
        policy.operation(),
        policy.method(),
        mode,
        Some((alloc::format!("{:?}", policy.risk()), remote)),
    );
}

pub(crate) fn verify(table: &'static str, run: impl FnOnce()) {
    let mut expected = BTreeSet::new();
    for line in table.lines() {
        let mut columns = line.split('\t');
        let (Some(key), Some(method), Some(operation), Some(_digest)) = (
            columns.next(),
            columns.next(),
            columns.next(),
            columns.next(),
        ) else {
            unreachable!("malformed data-plane evidence")
        };
        let review = match (columns.next(), columns.next(), columns.next()) {
            (Some(effect), Some(flag), None) if key.starts_with("generative_apis/") => {
                let Ok(required) = flag.parse::<bool>() else {
                    unreachable!("malformed precondition")
                };
                Some((effect.into(), required))
            }
            (None, None, None) if key.starts_with("registry/") => None,
            _ => unreachable!("missing or unexpected review information"),
        };
        for mode in ["blocking", "send", "local"] {
            assert!(
                expected.insert((operation, method, mode, review.clone())),
                "duplicate fixture"
            );
        }
    }
    assert!(!expected.is_empty());
    HITS.with_borrow_mut(BTreeSet::clear);
    run();
    HITS.with_borrow(|hits| assert_eq!(&expected, hits));
}
