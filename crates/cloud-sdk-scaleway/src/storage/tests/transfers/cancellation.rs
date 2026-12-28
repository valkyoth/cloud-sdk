use super::*;
use crate::{
    credentials::{CredentialError, Credentials},
    std as test_std,
};
use cloud_sdk::authentication::{
    CredentialAttemptError::{DispatchBusy, StaleGeneration},
    CredentialAttemptStatus::{Open, Rejected},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pause {
    Unpolled,
    FirstResponse,
    FirstWrite,
    Rotate,
    SecondResponse,
    Commit,
}

struct Transaction {
    pause: Pause,
    expected: &'static [u8],
    bytes: alloc::vec::Vec<u8>,
    rollback: Option<usize>,
    committing: bool,
}

impl Transaction {
    fn new(pause: Pause, expected: &'static [u8]) -> Self {
        Self {
            pause,
            expected,
            bytes: vec![],
            rollback: None,
            committing: false,
        }
    }
}

impl AsyncStreamSink for Transaction {
    type Error = ();

    async fn write_chunk<'a>(&'a mut self, bytes: &'a [u8]) -> core::result::Result<usize, ()> {
        assert_eq!(bytes, b"abc");
        self.bytes.extend_from_slice(bytes);
        if matches!(self.pause, Pause::FirstWrite | Pause::Rotate) {
            // Suspend after tentative storage, before the write count is acknowledged.
            let mut first = true;
            core::future::poll_fn(|cx| {
                if core::mem::take(&mut first) {
                    cx.waker().wake_by_ref();
                    Poll::Pending
                } else {
                    Poll::Ready(())
                }
            })
            .await;
        }
        Ok(bytes.len())
    }

    async fn commit(&mut self) -> core::result::Result<(), ()> {
        assert!(self.pause == Pause::Commit);
        assert_eq!(self.bytes, self.expected);
        self.committing = true;
        core::future::pending().await
    }

    fn abort(&mut self, partial: StreamPartialState) {
        assert_eq!(partial, StreamPartialState::RollbackRequired);
        assert!(self.rollback.replace(self.bytes.len()).is_none());
        self.bytes.clear();
    }
}

fn suspend(
    future: impl Future<Output = Result<StreamCompletion>>,
    pause: Pause,
    while_pending: impl FnOnce(),
) {
    if pause == Pause::Unpolled {
        return;
    }
    let mut future = pin!(future);
    assert!(
        future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    );
    while_pending();
    if pause == Pause::Rotate {
        assert_eq!(ready(future).err(), Some(Error::Signing));
    }
}

fn exercise_pause(pause: Pause, local: bool) {
    let mut buffer = EndpointStorage::new();
    let client = storage(&mut buffer);
    let scope = ok(client.credential_scope());
    let now = producer::CLOCK.credential_time();
    let mut owner = ok(Credentials::new(scope, authority::pair(), None, now));
    let held = ok(owner.snapshot(scope, now));
    let mut mock = Mock::new(
        client,
        206,
        &[
            ("etag", "v1"),
            ("content-length", "3"),
            ("content-type", "application/octet-stream"),
        ],
        b"abc",
    );
    mock.ranges = true;
    mock.pending_on = match pause {
        Pause::FirstResponse => Some(1),
        Pause::SecondResponse => Some(2),
        _ => None,
    };
    let download = RangedDownload {
        client,
        object: ok(Object::current("report")),
        etag: ok(ETag::new("v1")),
        length: 6,
        chunk: 3,
        expected: &Checksum::of(b"abcabc"),
        media: &[],
    };
    let mut sink = Transaction::new(pause, b"abcabc");
    let mut approved = vec![];
    let authorize = |range: Range| {
        approved.push((range.first, range.last));
        Ok(budget())
    };
    let mut body = [1; ERROR_LIMIT];
    let mut headers = [1; MAX_RESPONSE_HEADER_BYTES];
    let scratch = Scratch {
        body: &mut body,
        headers: &mut headers,
    };
    let access = producer::access(&held);
    let while_pending = || {
        if pause == Pause::Rotate {
            test_std::thread::scope(|threads| {
                threads.spawn(|| {
                    ok(owner.rotate_if_current(&held, authority::pair(), None, now));
                });
            });
        } else if mock.pending_on.is_some() {
            assert_eq!(
                owner.rotate(authority::pair(), None, now),
                Err(CredentialError::Attempt(DispatchBusy))
            );
        } else {
            // The signed response is classified before the sink is allowed to see it.
            ok(held.reserve_dispatch(scope, now)).complete();
        }
    };
    if local {
        suspend(
            download.download_local_async(&mock, access, authorize, &mut sink, scratch),
            pause,
            while_pending,
        );
    } else {
        suspend(
            download.download_async(&mock, access, authorize, &mut sink, scratch),
            pause,
            while_pending,
        );
    }

    let (calls, rollback) = match pause {
        Pause::Unpolled => (0, None),
        Pause::FirstResponse => (1, None),
        Pause::FirstWrite | Pause::Rotate => (1, Some(3)),
        Pause::SecondResponse => (2, Some(3)),
        Pause::Commit => (2, Some(6)),
    };
    let ranges = [(0, 2), (3, 5)];
    let count = if pause == Pause::Rotate { 2 } else { calls };
    assert_eq!(ranges.get(..count), Some(approved.as_slice()));
    assert_eq!(mock.calls.load(Ordering::SeqCst), calls);
    assert_eq!(sink.rollback, rollback);
    assert_eq!(sink.committing, pause == Pause::Commit);
    assert!(sink.bytes.is_empty());
    assert!(body.iter().chain(&headers).all(|b| *b == 0));
    if pause == Pause::Rotate {
        assert_ne!(owner.status().0, held.generation());
        assert_eq!(
            held.revoke(),
            Err(CredentialError::Attempt(StaleGeneration))
        );
        assert_eq!(owner.status().1, Open);
    } else {
        let status = if mock.pending_on.is_some() {
            Rejected
        } else {
            Open
        };
        assert_eq!(owner.status(), (held.generation(), status));
    }
}

#[test]
fn publishing_buffered_bytes_only_aborts_a_started_transaction() {
    let mut buffer = EndpointStorage::new();
    let client = storage(&mut buffer);
    let checksum = Checksum::of(b"abc");
    for local in [false, true] {
        for pause in [Pause::Unpolled, Pause::FirstWrite, Pause::Commit] {
            let got = buffered(client);
            let mut sink = Transaction::new(pause, b"abc");
            let mut scratch = [1; 3];
            if local {
                suspend(
                    got.commit_local_async(&checksum, &mut sink, &mut scratch),
                    pause,
                    || {},
                );
            } else {
                suspend(
                    got.commit_async(&checksum, &mut sink, &mut scratch),
                    pause,
                    || {},
                );
            }
            assert_eq!(sink.rollback, (pause != Pause::Unpolled).then_some(3));
            assert_eq!(sink.committing, pause == Pause::Commit);
            assert!(sink.bytes.is_empty());
            assert_eq!(scratch, [0; 3]);
        }
    }
}

#[test]
fn ranged_download_cancellation_distinguishes_pending_response_and_pending_sink() {
    for local in [false, true] {
        for pause in [
            Pause::Unpolled,
            Pause::FirstResponse,
            Pause::FirstWrite,
            Pause::SecondResponse,
            Pause::Commit,
        ] {
            exercise_pause(pause, local);
        }
    }
}

#[test]
fn rotation_during_first_write_blocks_second_range_and_rolls_back() {
    for local in [false, true] {
        exercise_pause(Pause::Rotate, local);
    }
}
