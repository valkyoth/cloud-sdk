use super::*;

// Record only checked replies, never planning, rejection or early completion.
// Run this test in isolation for the coverage gate so the counters begin empty.
static MODES: [AtomicUsize; Action::ALL.len()] = [const { AtomicUsize::new(0) }; Action::ALL.len()];

pub(super) fn record(action: Action, mode: u8) {
    let bit = match mode {
        0 => 1,
        1 => 2,
        2 => 4,
        _ => unreachable!(),
    };
    MODES
        .get(action as usize)
        .unwrap_or_else(|| unreachable!())
        .fetch_or(bit, Ordering::Relaxed);
}

#[test]
fn every_supported_contract_executes() {
    buckets::exercise();
    pages::exercise();
    objects::exercise();
    multipart::exercise();
    access::exercise();
    policy::exercise();
    for (&action, modes) in Action::ALL.iter().zip(&MODES) {
        assert_eq!(modes.load(Ordering::Relaxed), 7, "{}", action.contract_id());
    }
}
