//! No flag expansion, inferred account, ambient configuration or CI opt-in.

use super::Check;
use std::ffi::OsString;
use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

const DENIED: &str = "operator opt-in rejected";
const DEADLINE: &str = "qualification deadline unavailable or expired";
#[derive(Clone, Copy)]
pub(super) enum Profile {
    EdgeNodes,
    #[cfg(unix)]
    Catalogs,
    #[cfg(unix)]
    ExtendedCatalogs,
    #[cfg(unix)]
    RecheckCatalogs,
}

pub(super) fn admit(
    profile: Profile,
    terminal: bool,
    args: impl Iterator<Item = OsString>,
    vars: impl Iterator<Item = (OsString, OsString)>,
    run: impl FnOnce(&Path) -> Check,
) -> Check {
    let (name, opt_in) = match profile {
        Profile::EdgeNodes => ("read_only_edge_nodes", "edge-nodes-once"),
        #[cfg(unix)]
        Profile::Catalogs => ("catalog::read_public_catalogs", "public-catalogs-once"),
        #[cfg(unix)]
        Profile::ExtendedCatalogs => ("catalog::read_extended_catalogs", "extended-catalogs-once"),
        #[cfg(unix)]
        Profile::RecheckCatalogs => ("catalog::recheck_public_schemas", "recheck-schemas-once"),
    };
    if !terminal || !args.eq(["--ignored", "--exact", name, "--test-threads=1"]) {
        return Err(DENIED);
    }
    let mut home = None;
    let mut enabled = false;
    let mut ack = false;
    for (name, value) in vars {
        match name.to_str() {
            Some("HOME") if home.is_none() => home = Some(value),
            Some("CLOUD_SDK_SCALEWAY_LIVE") if !enabled && value == opt_in => {
                enabled = true;
            }
            Some("CLOUD_SDK_SCALEWAY_ACK") if !ack && value == "isolated-read-only-zero-spend" => {
                ack = true;
            }
            _ => return Err(DENIED),
        }
    }
    let path = home.as_deref().and_then(|v| v.to_str()).ok_or(DENIED)?;
    if !enabled || !ack || !safe_home(path) {
        return Err(DENIED);
    }
    run(Path::new(path))
}

fn safe_home(path: &str) -> bool {
    path.len() <= 4096
        && path.strip_prefix('/').is_some_and(|tail| {
            tail.split('/').all(|segment| {
                !matches!(segment, "" | "." | "..") && !segment.chars().any(char::is_control)
            })
        })
}

// Transport deadlines include DNS. This outer deadline also bounds local I/O,
// initialization and teardown. It never lets an in-flight job outlive the process.
pub(super) fn bounded(
    limit: Duration,
    expire: impl FnOnce() + Send + 'static,
    job: impl FnOnce() -> Check,
) -> Check {
    let start = Instant::now();
    let (done, watch) = mpsc::channel::<()>();
    let watchdog = std::thread::Builder::new()
        .spawn(move || {
            let remaining = limit.saturating_sub(start.elapsed());
            if watch.recv_timeout(remaining) == Err(RecvTimeoutError::Timeout) {
                expire();
                return Err(DEADLINE);
            }
            Ok(())
        })
        .map_err(|_| DEADLINE)?;
    let result = job();
    drop(done);
    watchdog.join().map_err(|_| DEADLINE)??;
    if start.elapsed() >= limit {
        return Err(DEADLINE);
    }
    result
}

#[cfg(test)]
#[path = "gate_tests.rs"]
mod tests;
