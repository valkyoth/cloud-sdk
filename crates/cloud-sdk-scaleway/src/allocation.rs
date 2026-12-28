//! Thread-local, one-shot failures at real fallible Vec growth sites in unit tests.

use crate::std as test_std;
use core::cell::Cell;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Site {
    Json,
    #[cfg(feature = "control")]
    Snapshot,
    #[cfg(feature = "control")]
    Fingerprint,
}

type Fault = Option<(Site, usize)>;

test_std::thread_local! {
    static NEXT: Cell<Fault> = const { Cell::new(None) };
}

struct Reset<'a>(&'a Cell<Fault>);

impl Drop for Reset<'_> {
    fn drop(&mut self) {
        self.0.set(None);
    }
}

impl Site {
    /// Fail after `skip` matching growths on the thread driving the fixture.
    pub(crate) fn fail_after<T>(self, skip: usize, run: impl FnOnce() -> T) -> T {
        NEXT.with(|slot| {
            assert!(slot.get().is_none(), "nested allocation fault");
            let _reset = Reset(slot);
            slot.set(Some((self, skip)));
            let result = run();
            assert!(slot.get().is_none(), "allocation site was not reached");
            result
        })
    }

    /// Count only growth. Vec rejects the injected capacity before allocating.
    pub(crate) fn additional<T>(self, buffer: &alloc::vec::Vec<T>, requested: usize) -> usize {
        if requested <= buffer.capacity().saturating_sub(buffer.len()) {
            return requested;
        }
        NEXT.with(|slot| match slot.get() {
            Some((site, left)) if site == self => {
                if let Some(next) = left.checked_sub(1) {
                    slot.set(Some((site, next)));
                    requested
                } else {
                    slot.set(None);
                    usize::MAX
                }
            }
            _ => requested,
        })
    }
}

#[test]
fn protected_json_never_publishes_a_partial_document() {
    use crate::wire::{CodecError, json};

    let input = br#"{"label":"private\u0020text"}"#;
    let parse = || json::decode(input, input.len());
    // First grow the stack; then reserve an object entry holding both protected strings.
    for skip in [0, 1] {
        Site::Json.fail_after(skip, || {
            assert_eq!(json::decode(input, 1).err(), Some(CodecError::Limit));
            assert_eq!(parse().err(), Some(CodecError::Allocation));
            assert_eq!(
                parse().and_then(|root| root.required("label")?.with_text(|v| v == "private text")),
                Ok(true)
            );
        });
    }
}

#[test]
fn allocation_fault_does_not_cross_test_threads() {
    use crate::wire::{CodecError, json};

    Site::Json.fail_after(0, || {
        let other = test_std::thread::spawn(|| json::decode(b"[]", 2).is_ok());
        assert!(matches!(other.join(), Ok(true)));
        assert_eq!(json::decode(b"[]", 2).err(), Some(CodecError::Allocation));
    });
}
