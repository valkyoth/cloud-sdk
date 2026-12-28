//! Match only three-mode, checked exchanges against the pinned source rows.
use super::*;
use core::cell::RefCell;

thread_local! {
    static HITS: RefCell<Vec<Action>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn check_wire<T: Operation>(request: &Prepared<'_, T>) {
    assert_eq!(request.target(), "/");
    assert_eq!(request.method(), cloud_sdk::Method::Post);
    let mut fields = request.body().split(|byte| *byte == b'&');
    let action = format!("Action={}", T::ACTION.name());
    let version = format!("Version={}", T::ACTION.service().version());
    assert_eq!(fields.next(), Some(action.as_bytes()));
    assert_eq!(fields.next(), Some(version.as_bytes()));
}

pub(super) fn verified(action: Action) {
    HITS.with_borrow_mut(|hits| hits.push(action));
}

pub(super) fn confirm(table: &str) {
    let mut hits = HITS.with_borrow_mut(core::mem::take);
    assert!(!hits.is_empty());
    for line in table.lines() {
        let mut fields = line.split('\t');
        let (Some(key), Some("POST"), Some(identifier), Some(digest), None) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) else {
            unreachable!("malformed messaging evidence")
        };
        assert_eq!(digest.len(), 64);
        let index = hits
            .iter()
            .position(|a| {
                let service = a.service();
                let protocol = match service {
                    Service::Sqs => "sqs",
                    Service::Sns => "sns",
                };
                key == format!("{protocol}/{}/{}", service.version(), a.name())
                    && identifier == a.name().to_ascii_lowercase()
            })
            .unwrap_or_else(|| unreachable!("missing three-mode exchange: {key}"));
        hits.swap_remove(index);
    }
    assert!(hits.is_empty());
}
