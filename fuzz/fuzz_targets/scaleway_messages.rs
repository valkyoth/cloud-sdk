#![no_main]
#![forbid(unsafe_code)]

#[path = "../support/scaleway/replay.rs"]
mod replay;
#[path = "../support/scaleway/messages.rs"]
mod support;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    replay::run(data, support::exercise);
});
