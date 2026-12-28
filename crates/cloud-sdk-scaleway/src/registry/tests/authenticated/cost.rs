use super::*;
use crate::cost::tests::{Clock, review};
use cloud_sdk::operation::ExecutionPermitError::{self, Expired, NotYetValid, ScopeMismatch};

fn rejected<R>(result: Result<R, Failure>, expected: ExecutionPermitError) {
    let failure = invalid(result);
    assert_eq!(failure.phase(), DeliveryPhase::NotSent);
    assert_eq!(failure.observed_status(), None);
    assert_eq!(*failure.error(), Error::Cost(expected));
}

#[test]
fn all_write_shapes_need_current_cost_approval_before_handoff() {
    let blob = valid(Blob::of(b"abc"));
    let path = format!("/v2/team/app/blobs/uploads/{ID}");
    let upload = || valid(Upload::start(repository(), blob, &path, None));
    let manifest = valid(Manifest::parse(ManifestType::Oci, MANIFEST.as_bytes()));
    let tag = valid(Reference::tag("test"));
    for mode in MODES {
        for (now, error) in [(9, NotYetValid), (20, Expired)] {
            let fixture = Fixture::new(&[]);
            let client = fixture.client();
            let clock = Clock::default();
            clock.time.store(now, Ordering::Relaxed);
            let approve = || review(&clock);
            let start = valid(client.start_upload(blob));
            rejected(mode.run(start.confirm_mutation_and_cost(approve())), error);
            let patch = valid(client.append_chunk(upload(), b"a"));
            rejected(mode.run(patch.confirm_mutation_and_cost(approve())), error);
            let close = valid(client.finish_upload(upload(), b"abc"));
            rejected(mode.run(close.confirm_mutation_and_cost(approve())), error);
            let publish = valid(client.put_manifest(tag, &manifest));
            rejected(
                mode.run(publish.confirm_mutation_and_cost(approve())),
                error,
            );

            let mut first = Source(Some(b"a"));
            let chunk = valid(client.append_stream(upload(), 1, &mut first, limits()));
            rejected(
                mode.stream(chunk.confirm_mutation_and_cost(approve())),
                error,
            );
            let mut last = Source(Some(b"abc"));
            let finish = valid(client.finish_stream(upload(), &mut last, limits()));
            rejected(
                mode.stream(finish.confirm_mutation_and_cost(approve())),
                error,
            );
            assert!(first.0.is_some() && last.0.is_some());
            assert_eq!(clock.samples.load(Ordering::Relaxed), 6);
            assert_eq!(fixture.transfers.load(Ordering::Relaxed), 0);
            fixture.complete();
        }
    }
}

fn pending<R>(future: impl Future<Output = Result<R, Failure>>, clock: &Clock, cancel: bool) {
    assert_eq!(clock.samples.load(Ordering::Relaxed), 0);
    clock.time.store(20, Ordering::Relaxed);
    if !cancel {
        rejected(ready(future), Expired);
    }
}

#[test]
fn unpolled_writes_do_not_sample_time_and_delayed_writes_cannot_outlive_approval() {
    let fixture = Fixture::new(&[]);
    let client = fixture.client();
    let blob = valid(Blob::of(b"abc"));
    let path = format!("/v2/team/app/blobs/uploads/{ID}");
    for local in [false, true] {
        for cancel in [false, true] {
            let clock = Clock::default();
            clock.time.store(10, Ordering::Relaxed);
            let mut audience = [0; 512];
            let mut field = *b"Bearer fixture";
            let auth = access(&mut audience, &mut field);
            let call = valid(client.start_upload(blob)).confirm_mutation_and_cost(review(&clock));
            if local {
                pending(call.execute_local_async(auth), &clock, cancel);
            } else {
                pending(call.execute_async(auth), &clock, cancel);
            }
            assert_eq!(clock.samples.load(Ordering::Relaxed), usize::from(!cancel));
            assert_eq!(field, [0; 14]);

            let clock = Clock::default();
            clock.time.store(19, Ordering::Relaxed);
            let upload = valid(Upload::start(repository(), blob, &path, None));
            let mut last = Source(Some(b"abc"));
            let write = valid(client.finish_stream(upload, &mut last, limits()));
            let call = write.confirm_mutation_and_cost(review(&clock));
            let mut scratch = [7; 8];
            let mut field = *b"Bearer fixture";
            let auth = access(&mut audience, &mut field);
            if local {
                pending(call.execute_local_async(auth, &mut scratch), &clock, cancel);
            } else {
                pending(call.execute_async(auth, &mut scratch), &clock, cancel);
            }
            assert_eq!(clock.samples.load(Ordering::Relaxed), usize::from(!cancel));
            assert_eq!(scratch, [0; 8]);
            assert_eq!(field, [0; 14]);
            assert!(last.0.is_some());
        }
    }
    assert_eq!(fixture.transfers.load(Ordering::Relaxed), 0);
    fixture.complete();
}

#[test]
fn absent_write_review_and_unexpected_read_review_do_not_dispatch() {
    let fixture = Fixture::new(&[]);
    let client = fixture.client();
    let blob = valid(Blob::of(b"abc"));
    let mut write = valid(client.start_upload(blob)).confirm_mutation_and_cost(approval());
    let mut read = valid(client.check());
    read.approval = write.approval.take();
    let failure = invalid(Mode::Blocking.run(write));
    assert_eq!(failure.phase(), DeliveryPhase::NotSent);
    assert_eq!(*failure.error(), Error::Policy);
    rejected(Mode::Blocking.run(read), ScopeMismatch);
    fixture.complete();
}

#[test]
fn mismatched_final_operation_or_tenant_is_not_a_billable_review() {
    use crate::workflow::OperationPolicy;

    let fixture = Fixture::new(&[]);
    let blob = valid(Blob::of(b"abc"));
    let call = valid(fixture.client().start_upload(blob)).confirm_mutation_and_cost(approval());
    let headers = valid(call.plan.headers());
    let mut scratch = [0; 512];
    let prepared = valid(call.plan.prepare(call.body, &headers, &mut scratch));
    let other = valid(Repository::new(
        valid(ProjectId::new(OTHER)),
        Region::FrPar,
        NAME,
    ));
    let clock = Clock::default();
    clock.time.store(10, Ordering::Relaxed);
    for (repo, op) in [
        (other, Operation::StartUpload),
        (repository(), Operation::FinishUpload),
    ] {
        let dst = repo.destination();
        let policy =
            OperationPolicy::new(dst.service(), op.id(), op.method(), valid(op.metadata()));
        assert_eq!(
            review(&clock).spend(policy, dst, prepared),
            Err(ScopeMismatch)
        );
    }
    assert_eq!(clock.samples.load(Ordering::Relaxed), 0);
    fixture.complete();
}
