//! C77: separate ignored, interactive, fixed-origin profiles. All other tests are offline.
#![forbid(unsafe_code)]

#[cfg(unix)]
mod catalog;
mod fixtures;
mod gate;
mod probe;
#[cfg(unix)]
mod source;

type Check<T = ()> = Result<T, &'static str>;

#[test]
#[ignore = "operator only: read docs/SCALEWAY_LIVE.md first"]
fn read_only_edge_nodes() -> Check {
    #[cfg(not(unix))]
    {
        Err("unsupported platform")
    }

    #[cfg(unix)]
    {
        use cloud_sdk_scaleway::control::{ControlClient, RequestTimeouts};
        use cloud_sdk_scaleway::identity::AccountScope;
        use std::io::IsTerminal;
        use std::time::Duration;

        let terminal = std::io::stdin().is_terminal()
            && std::io::stdout().is_terminal()
            && std::io::stderr().is_terminal();
        gate::admit(
            gate::Profile::EdgeNodes,
            terminal,
            std::env::args_os().skip(1),
            std::env::vars_os(),
            |home| {
                // Only a dedicated, exact, single-test invocation reaches this process-wide hook.
                std::panic::set_hook(Box::new(|_| {}));
                gate::bounded(
                    Duration::from_secs(15),
                    || std::process::exit(124),
                    || {
                        let route = probe::approved_route()?;
                        let timeouts =
                            RequestTimeouts::new(Duration::from_secs(10), Duration::from_secs(3))
                                .map_err(|_| probe::POLICY)?;
                        let token = source::load(home)?.into_token()?;
                        let client =
                            ControlClient::blocking(route, AccountScope::Unscoped, token, timeouts)
                                .map_err(|_| "native adapter unavailable")?;
                        probe::once(&client)
                    },
                )
            },
        )
    }
}
