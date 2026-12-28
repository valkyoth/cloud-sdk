#![no_main]
#![forbid(unsafe_code)]

#[path = "../support/scaleway/binary.rs"]
mod binary;
#[path = "../support/scaleway/source.rs"]
mod fixture;
#[path = "../support/scaleway/replay.rs"]
mod replay;
#[path = "../support/scaleway/remote_read.rs"]
mod support;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    replay::run(data, support::exercise);
});
