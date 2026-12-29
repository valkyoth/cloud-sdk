use super::*;
use core::cell::Cell;

#[test]
fn bodyless_success_policy_admits_json_only_as_an_observed_error() {
    for mode in 0..3 {
        for id in [
            RequestIdPolicy::Discard,
            RequestIdPolicy::Protected,
            RequestIdPolicy::Retain,
        ] {
            for code in [400, 429, 500, 599] {
                let request = prepared(Profile { id, ..READ });
                let wire = Wire::new(code);
                let mut body = [7; 128];
                let mut headers = [7; 512];
                let mut decoded = None;
                let result = match mode {
                    0 => request.execute_blocking_observed(&wire, &mut body, &mut headers, |r| {
                        decoded = Some(decode(r));
                    }),
                    1 => {
                        send(
                            request.execute_async_observed(&wire, &mut body, &mut headers, |r| {
                                decoded = Some(decode(r));
                            }),
                        )
                    }
                    _ => {
                        let local = Cell::new(0);
                        let result = ready(request.execute_local_async_observed(
                            &wire,
                            &mut body,
                            &mut headers,
                            |r| {
                                local.set(1);
                                decoded = Some(decode(r));
                            },
                        ));
                        assert_eq!(local.get(), 1);
                        result
                    }
                };
                let Some(error) = result.err() else {
                    unreachable!("unexpected success")
                };
                assert!(
                    matches!(error, PreparedExecutionError::UnexpectedStatus(s) if s == status(code))
                );
                assert_eq!(error.delivery_phase(), DeliveryPhase::ResponseStarted);
                assert_eq!(decoded, Some(expected(code, id)));
                assert_eq!(wire.calls(), 1);
                assert!(body.iter().chain(&headers).all(|b| *b == 0));
            }
        }
    }
}

#[test]
fn checked_success_keeps_service_headers_and_separates_request_ids() {
    for mode in 0..3 {
        for id in [
            RequestIdPolicy::Discard,
            RequestIdPolicy::Protected,
            RequestIdPolicy::Retain,
        ] {
            let request = prepared(Profile {
                id,
                no_content: false,
                ..READ
            });
            let mut wire = Wire::new(200);
            wire.body = b"{}";
            let mut body = [7; 128];
            let mut headers = [7; 512];
            let mut called = false;
            {
                let mut checked = ok(match mode {
                    0 => request.execute_blocking_observed(&wire, &mut body, &mut headers, |_| {
                        called = true
                    }),
                    1 => send(request.execute_async_observed(
                        &wire,
                        &mut body,
                        &mut headers,
                        |_| called = true,
                    )),
                    _ => ready(request.execute_local_async_observed(
                        &wire,
                        &mut body,
                        &mut headers,
                        |_| called = true,
                    )),
                });
                assert_eq!(checked.status(), StatusCode::OK);
                assert_eq!(checked.with_headers(|h| field(h, "X-TOTAL-count")), 31);
                checked.with_headers(|h| {
                    assert!(h.get("x-request-id").is_none());
                    assert!(h.get("location").is_some());
                    assert!(h.get("link").is_some());
                    assert!(h.get("x-service-field").is_some());
                    assert_eq!(field(h, "retry-after"), 7);
                });
                checked.with_borrowed(|r| {
                    assert_eq!(r.body(), b"{}");
                    assert_eq!(r.request_id_policy(), id);
                    r.with_request_id(|v| assert_eq!(v.is_some(), id != RequestIdPolicy::Discard));
                });
                let mut retained = [0; 64];
                let metadata = checked.retain_metadata_into(&mut retained, 64);
                if id == RequestIdPolicy::Retain {
                    ok(metadata).with_request_id(|v| {
                        assert_eq!(v, Some(b"protected-identifier".as_slice()))
                    });
                } else {
                    assert!(metadata.is_err());
                }
            }
            assert!(!called);
            assert!(body.iter().chain(&headers).all(|b| *b == 0));
        }
    }
}

#[test]
fn no_observer_on_uncommitted_or_failed_transport_even_after_a_commit() {
    for behavior in [
        Behavior::Fault,
        Behavior::Uncommitted,
        Behavior::FaultAfterCommit,
    ] {
        let mut wire = Wire::new(429);
        wire.behavior = behavior;
        let mut body = [8; 128];
        let mut headers = [8; 512];
        let mut called = false;
        let result =
            prepared(READ)
                .execute_blocking_observed(&wire, &mut body, &mut headers, |_| called = true);
        let error = result.err();
        if matches!(behavior, Behavior::Uncommitted) {
            assert!(matches!(
                error,
                Some(PreparedExecutionError::ResponseWriter(
                    ResponseWriterError::NotCommitted
                ))
            ));
        } else {
            assert!(matches!(error, Some(PreparedExecutionError::Transport(_))));
        }
        assert!(!called);
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
    }
}

#[test]
fn observed_reads_cannot_bypass_authorization_in_any_mode() {
    let request = prepared(CHANGE);
    let wire = Wire::new(429);
    for mode in 0..3 {
        let mut body = [1; 128];
        let mut headers = [1; 512];
        let mut called = false;
        let result = match mode {
            0 => {
                request.execute_blocking_observed(&wire, &mut body, &mut headers, |_| called = true)
            }
            1 => send(
                request.execute_async_observed(&wire, &mut body, &mut headers, |_| called = true),
            ),
            _ => ready(request.execute_local_async_observed(
                &wire,
                &mut body,
                &mut headers,
                |_| called = true,
            )),
        };
        assert!(matches!(
            result,
            Err(PreparedExecutionError::AuthorizationRequired)
        ));
        drop(result);
        assert!(!called);
        assert_eq!(wire.calls(), 0);
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
    }
}

#[test]
fn unpolled_direct_reads_clear_both_buffers_without_dispatch() {
    let request = prepared(READ);
    for local in [false, true] {
        let mut wire = Wire::new(204);
        wire.fields = &[];
        wire.body = b"";
        let mut body = [1; 128];
        let mut headers = [2; 512];
        if local {
            drop(request.execute_local_async(&wire, &mut body, &mut headers));
        } else {
            drop(request.execute_async(&wire, &mut body, &mut headers));
        }
        assert_eq!(wire.calls(), 0);
        assert!(body.iter().chain(&headers).all(|b| *b == 0));

        let result = if local {
            ready(request.execute_local_async(&wire, &mut body, &mut headers))
        } else {
            send(request.execute_async(&wire, &mut body, &mut headers))
        };
        assert!(result.is_ok_and(|response| response.status() == StatusCode::NO_CONTENT));
        assert_eq!(wire.calls(), 1);
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
    }
}

#[test]
fn read_cancellation_clears_queued_and_staged_data_without_observing_it() {
    let request = prepared(READ);
    for local in [false, true] {
        for poll in [false, true] {
            let mut wire = Wire::new(503);
            wire.behavior = Behavior::Pending;
            let mut body = [1; 128];
            let mut headers = [1; 512];
            let mut called = false;
            let mut cx = Context::from_waker(Waker::noop());
            if local {
                let mut future = core::pin::pin!(request.execute_local_async_observed(
                    &wire,
                    &mut body,
                    &mut headers,
                    |_| called = true
                ));
                if poll {
                    assert!(future.as_mut().poll(&mut cx).is_pending());
                }
            } else {
                let mut future = core::pin::pin!(request.execute_async_observed(
                    &wire,
                    &mut body,
                    &mut headers,
                    |_| called = true
                ));
                if poll {
                    assert!(future.as_mut().poll(&mut cx).is_pending());
                }
            }
            assert!(!called);
            assert_eq!(wire.calls(), usize::from(poll));
            assert!(body.iter().chain(&headers).all(|b| *b == 0));
        }
    }
}
