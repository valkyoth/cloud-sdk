use cloud_sdk::transport::{
    BlockingStreamSink, BlockingStreamSource, StreamExecutionError, StreamFraming, StreamKind,
    StreamLimits, StreamOutcome, StreamPartialState, StreamPolicy, StreamProgressError, StreamRead,
    StreamReplayability, StreamSinkMode, StreamSourceId, StreamState, drive_async_stream,
    drive_blocking_stream, validate_stream_replay,
};
use core::future::Future;
use core::task::{Context, Poll, Waker};

use crate::{
    StreamFixtureError, StreamFixtureSink, StreamFixtureSource, StreamPattern, StreamPatternSource,
};

#[test]
fn fixtures_support_empty_chunks_short_writes_and_commit() {
    let chunks: &[&[u8]] = &[b"ab", b"", b"cde"];
    let source = StreamFixtureSource::new(chunks);
    let mut output = [0xa5_u8; 5];
    let sink = StreamFixtureSink::new(&mut output, 2);
    let limits = StreamLimits::new(5, 3, 3, 7, 1);
    let (Ok(mut source), Ok(mut sink), Ok(limits)) = (source, sink, limits) else {
        unreachable!("testkit security fixture construction failed");
    };
    let policy = StreamPolicy::new(
        StreamKind::FiniteDownload,
        StreamFraming::Declared(5),
        StreamSinkMode::Transactional,
        limits,
    );
    let Ok(policy) = policy else {
        unreachable!("testkit security fixture construction failed");
    };
    let mut scratch = [0_u8; 3];
    let mut outcome = StreamOutcome::new();
    let result = drive_blocking_stream(policy, &mut source, &mut sink, &mut scratch, &mut outcome);
    assert!(result.is_ok());
    assert_eq!(source.observations(), 4);
    assert_eq!(sink.bytes(), b"abcde");
    assert_eq!(sink.writes(), 3);
    assert!(sink.is_committed());
    assert_eq!(sink.aborted_with(), None);
}

#[test]
fn endless_empty_source_stops_at_the_zero_progress_bound() {
    let Ok(mut source) = StreamPatternSource::new(StreamPattern::EndlessEmpty) else {
        unreachable!("testkit security fixture construction failed");
    };
    let mut output = [0xa5_u8; 1];
    let Ok(mut sink) = StreamFixtureSink::new(&mut output, 1) else {
        unreachable!("testkit security fixture construction failed");
    };
    let Ok(limits) = StreamLimits::new(1, 1, 8, 8, 2) else {
        unreachable!("testkit security fixture construction failed");
    };
    let Ok(policy) = StreamPolicy::new(
        StreamKind::FiniteDownload,
        StreamFraming::Declared(1),
        StreamSinkMode::Transactional,
        limits,
    ) else {
        unreachable!("testkit security fixture construction failed");
    };
    let mut scratch = [0_u8; 1];
    let mut outcome = StreamOutcome::new();
    let result = drive_blocking_stream(policy, &mut source, &mut sink, &mut scratch, &mut outcome);
    assert!(matches!(
        result,
        Err(StreamExecutionError::Progress(
            StreamProgressError::ZeroProgressLimitExceeded
        ))
    ));
    assert_eq!(source.observations(), 3);
    assert_eq!(sink.bytes(), b"");
}

#[test]
fn alternating_pattern_is_exact_and_checks_scratch_size() {
    let Ok(mut source) = StreamPatternSource::new(StreamPattern::AlternatingEmptyData(b"xy"))
    else {
        unreachable!("testkit security fixture construction failed");
    };
    let mut scratch = [0_u8; 2];
    assert_eq!(source.read_chunk(&mut scratch), Ok(StreamRead::Chunk(0)));
    assert_eq!(source.read_chunk(&mut scratch), Ok(StreamRead::Chunk(2)));
    assert_eq!(scratch, *b"xy");
    assert_eq!(source.read_chunk(&mut scratch), Ok(StreamRead::Chunk(0)));

    let Ok(mut source) = StreamPatternSource::new(StreamPattern::AlternatingEmptyData(b"xy"))
    else {
        unreachable!("testkit security fixture construction failed");
    };
    let mut short = [0_u8; 1];
    assert_eq!(source.read_chunk(&mut short), Ok(StreamRead::Chunk(0)));
    assert_eq!(
        source.read_chunk(&mut short),
        Err(StreamFixtureError::SourceScratchTooSmall)
    );
    assert!(matches!(
        StreamPatternSource::new(StreamPattern::AlternatingEmptyData(b"")),
        Err(StreamFixtureError::EmptyPatternData)
    ));
}

#[test]
fn source_and_sink_faults_are_injected_at_exact_one_based_attempts() {
    let chunks: &[&[u8]] = &[b"a", b"b"];
    let Ok(source) = StreamFixtureSource::new(chunks) else {
        unreachable!("testkit security fixture construction failed");
    };
    assert!(matches!(
        source.with_fault_at_observation(0),
        Err(StreamFixtureError::ZeroFaultIndex)
    ));
    let Ok(mut source) =
        StreamFixtureSource::new(chunks).and_then(|source| source.with_fault_at_observation(2))
    else {
        unreachable!("testkit security fixture construction failed");
    };
    let mut scratch = [0_u8; 1];
    assert_eq!(source.read_chunk(&mut scratch), Ok(StreamRead::Chunk(1)));
    assert_eq!(
        source.read_chunk(&mut scratch),
        Err(StreamFixtureError::InjectedSourceFault)
    );

    let mut output = [0xa5_u8; 2];
    let Ok(sink) = StreamFixtureSink::new(&mut output, 1) else {
        unreachable!("testkit security fixture construction failed");
    };
    assert!(matches!(
        sink.with_fault_at_write(0),
        Err(StreamFixtureError::ZeroFaultIndex)
    ));
    let Ok(mut sink) =
        StreamFixtureSink::new(&mut output, 1).and_then(|sink| sink.with_fault_at_write(2))
    else {
        unreachable!("testkit security fixture construction failed");
    };
    assert_eq!(sink.write_chunk(b"a"), Ok(1));
    assert_eq!(
        sink.write_chunk(b"b"),
        Err(StreamFixtureError::InjectedSinkFault)
    );
    assert_eq!(sink.bytes(), b"a");
    assert_eq!(sink.writes(), 1);
    assert_eq!(sink.write_chunk(b"b"), Ok(1));
    assert_eq!(sink.bytes(), b"ab");
    assert_eq!(sink.writes(), 2);
}

#[test]
fn storage_errors_count_toward_the_configured_sink_fault_attempt() {
    let mut output = [0; 1];
    let Ok(mut sink) =
        StreamFixtureSink::new(&mut output, 2).and_then(|sink| sink.with_fault_at_write(2))
    else {
        unreachable!("invalid sink fixture");
    };
    assert_eq!(
        sink.write_chunk(b"ab"),
        Err(StreamFixtureError::SinkStorageTooSmall)
    );
    assert_eq!(
        sink.write_chunk(b"a"),
        Err(StreamFixtureError::InjectedSinkFault)
    );
    assert!(sink.bytes().is_empty());
    assert_eq!(sink.write_chunk(b"a"), Ok(1));
}

#[test]
fn replay_after_short_write_fault_restarts_progress_and_commits_exact_length() {
    let chunks: &[&[u8]] = &[b"abc"];
    let mut output = [0; 3];
    let (Ok(id), Ok(limits), Ok(mut sink)) = (
        StreamSourceId::new(b"v1"),
        StreamLimits::new(3, 3, 1, 4, 0),
        StreamFixtureSink::new(&mut output, 2).and_then(|sink| sink.with_fault_at_write(2)),
    ) else {
        unreachable!("invalid replay fixture");
    };
    let version = StreamReplayability::Replayable(id);
    let (Ok(policy), Ok(mut source), Ok(mut replay)) = (
        StreamPolicy::new(
            StreamKind::FiniteUpload,
            StreamFraming::Declared(3),
            StreamSinkMode::Transactional,
            limits,
        ),
        StreamFixtureSource::with_replayability(chunks, version),
        StreamFixtureSource::with_replayability(chunks, version),
    ) else {
        unreachable!("invalid replay policy or source");
    };
    let mut scratch = [0; 3];
    let mut outcome = StreamOutcome::new();
    assert_eq!(
        drive_blocking_stream(policy, &mut source, &mut sink, &mut scratch, &mut outcome),
        Err(StreamExecutionError::Sink(
            StreamFixtureError::InjectedSinkFault
        ))
    );
    assert_eq!(outcome.state(), StreamState::Failed);
    assert_eq!(outcome.progress().bytes(), 2);
    assert_eq!(outcome.progress().pending_bytes(), 1);
    assert_eq!(outcome.progress().observations(), 3);
    assert_eq!(
        sink.aborted_with(),
        Some(StreamPartialState::RollbackRequired)
    );
    assert!(sink.bytes().is_empty());
    assert!(!sink.is_committed());

    assert_eq!(
        validate_stream_replay(source.replayability(), replay.replayability()),
        Ok(())
    );
    let result = {
        let future = drive_async_stream(policy, &mut replay, &mut sink, &mut scratch, &mut outcome);
        core::pin::pin!(future).poll(&mut Context::from_waker(Waker::noop()))
    };
    assert_eq!(
        result.map_ok(|completion| completion.progress()),
        Poll::Ready(Ok(outcome.progress()))
    );
    assert_eq!(outcome.state(), StreamState::Complete);
    assert_eq!(outcome.progress().bytes(), 3);
    assert_eq!(outcome.progress().pending_bytes(), 0);
    assert_eq!(outcome.progress().observations(), 4);
    assert_eq!(sink.writes(), 3);
    assert_eq!(sink.bytes(), b"abc");
    assert!(sink.is_committed());
}
