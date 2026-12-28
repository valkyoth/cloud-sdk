use super::*;
use cloud_sdk::async_resource::{AsyncResourceId, AsyncResourceText, AsyncTaskError};

fn id(text: &'static str) -> AsyncResourceId<'static> {
    ok(AsyncResourceId::new(text))
}

#[test]
fn mixed_response_preserves_request_order_and_omissions() {
    let key = workflow("batch-a");
    let ids = [id("one"), id("two"), id("three"), id("four"), id("five")];
    let mut slots = [None; 5];
    {
        let mut batch = ok(Batch::new(key, &ids, &mut slots));
        let reason = AsyncTaskError::new(ok(AsyncResourceText::new("item rejected")));
        ok(batch.record(key, id("five"), ItemOutcome::Uncertain));
        ok(batch.record(key, id("three"), ItemOutcome::Pending(id("task"))));
        ok(batch.record(key, id("two"), ItemOutcome::Rejected(Some(reason))));
        ok(batch.record(key, id("one"), ItemOutcome::Applied));
        let report = ok(batch.finish());
        assert_eq!(report.items().len(), ids.len());
        assert!(report.items().map(|(id, _)| id).eq(ids));
        assert!(matches!(
            report.items().nth(3),
            Some((_, ItemOutcome::Missing(DeliveryPhase::ResponseStarted)))
        ));
        let summary = report.summary();
        assert_eq!(
            summary,
            BatchSummary {
                applied: 1,
                rejected: 1,
                pending: 1,
                uncertain: 2,
                not_sent: 0
            }
        );
        assert!(!summary.all_applied());
    }
    assert!(slots.iter().all(Option::is_none));
}

#[test]
fn duplicate_foreign_or_unrequested_results_poison_the_report() {
    let key = workflow("batch-a");
    let ids = [id("one")];
    let mut slots = [None; 1];
    for (owner, item, outcome, expected) in [
        (
            key,
            id("one"),
            ItemOutcome::Applied,
            BatchError::DuplicateOutcome,
        ),
        (
            key,
            id("other"),
            ItemOutcome::Applied,
            BatchError::UnknownItem,
        ),
        (
            workflow("batch-b"),
            id("one"),
            ItemOutcome::Applied,
            BatchError::WrongWorkflow,
        ),
        (
            key,
            id("one"),
            ItemOutcome::Missing(DeliveryPhase::NotSent),
            BatchError::ContradictoryDelivery,
        ),
    ] {
        let mut batch = ok(Batch::new(key, &ids, &mut slots));
        ok(batch.record(key, id("one"), ItemOutcome::Applied));
        assert_eq!(batch.record(owner, item, outcome), Err(expected));
        assert_eq!(
            batch.record(key, id("one"), ItemOutcome::Uncertain),
            Err(expected)
        );
        assert_eq!(batch.finish().err(), Some(expected));
    }
    assert!(slots.iter().all(Option::is_none));
}

#[test]
fn batch_bounds_complete_success_and_delivery_evidence() {
    let key = workflow("batch-a");
    let ids = [id("first"), id("second")];
    let mut slots = [None; 2];
    assert_eq!(
        Batch::new(key, &[], &mut slots).err(),
        Some(BatchError::InvalidSize)
    );
    let oversized = [id("one"); MAX_BATCH_ITEMS + 1];
    let duplicate = [id("one"); 2];
    assert_eq!(
        Batch::new(key, &oversized, &mut slots).err(),
        Some(BatchError::InvalidSize)
    );
    assert_eq!(
        Batch::new(key, &duplicate, &mut slots).err(),
        Some(BatchError::DuplicateRequest)
    );
    assert_eq!(
        Batch::new(key, &ids, &mut []).err(),
        Some(BatchError::StorageTooSmall)
    );
    for phase in [
        DeliveryPhase::NotSent,
        DeliveryPhase::PossiblySent,
        DeliveryPhase::ResponseStarted,
    ] {
        let batch = ok(Batch::new(key, &ids, &mut slots));
        let summary = ok(batch.finish_with_delivery(phase)).summary();
        assert!(!summary.all_applied());
        if phase == DeliveryPhase::NotSent {
            assert_eq!(summary.not_sent, 2);
            assert_eq!(summary.uncertain, 0);
        } else {
            assert_eq!(summary.uncertain, 2);
            assert_eq!(summary.not_sent, 0);
        }
    }
    let mut batch = ok(Batch::new(key, &ids, &mut slots));
    ok(batch.record(key, id("first"), ItemOutcome::Applied));
    assert_eq!(
        batch.finish_with_delivery(DeliveryPhase::NotSent).err(),
        Some(BatchError::ContradictoryDelivery)
    );
    let mut batch = ok(Batch::new(key, &ids, &mut slots));
    for id in ids {
        ok(batch.record(key, id, ItemOutcome::Applied));
    }
    assert!(ok(batch.finish()).summary().all_applied());
}
