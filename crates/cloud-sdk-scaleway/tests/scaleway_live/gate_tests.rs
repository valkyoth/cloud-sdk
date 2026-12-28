use super::*;
use std::cell::Cell;

const ARGS: [&str; 4] = [
    "--ignored",
    "--exact",
    "read_only_edge_nodes",
    "--test-threads=1",
];

const ENV: [(&str, &str); 3] = [
    ("HOME", "/isolated/operator"),
    ("CLOUD_SDK_SCALEWAY_LIVE", "edge-nodes-once"),
    ("CLOUD_SDK_SCALEWAY_ACK", "isolated-read-only-zero-spend"),
];

fn check(terminal: bool, args: &[&str], vars: &[(&str, &str)]) -> bool {
    check_profile(Profile::EdgeNodes, terminal, args, vars)
}

fn check_profile(profile: Profile, terminal: bool, args: &[&str], vars: &[(&str, &str)]) -> bool {
    let entered = Cell::new(false);
    let result = admit(
        profile,
        terminal,
        args.iter().map(OsString::from),
        vars.iter()
            .map(|(key, value)| ((*key).into(), (*value).into())),
        |home| {
            entered.set(true);
            assert!(home == Path::new("/isolated/operator"));
            Ok(())
        },
    );
    assert_eq!(entered.get(), result.is_ok());
    if !entered.get() {
        assert_eq!(result, Err(DENIED));
    }
    entered.get()
}

#[test]
fn explicit_invocation_only() {
    let args = [
        "--ignored",
        "--exact",
        "read_only_edge_nodes",
        "--test-threads=1",
    ];
    assert!(check(true, &args, &ENV));
    assert!(!check(false, &args, &ENV));
    assert!(!check(true, &[], &ENV));
    for index in 0..args.len() {
        let mut short = args.to_vec();
        short.remove(index);
        assert!(!check(true, &short, &ENV));
    }
    for option in [
        "--nocapture",
        "--include-ignored",
        "--token=fake",
        "--test-threads=2",
    ] {
        let mut extended = args.to_vec();
        extended.push(option);
        assert!(!check(true, &extended, &ENV));
    }
    assert!(!check(true, &args, &[]));
    for (name, value) in [
        ("CLOUD_SDK_SCALEWAY_LIVE", "anonymous"),
        ("CLOUD_SDK_SCALEWAY_LIVE", "true"),
        ("CLOUD_SDK_SCALEWAY_ACK", "false"),
        ("CLOUD_SDK_SCALEWAY_ACK", "isolated-read-only-zero-spend "),
    ] {
        let changed = ENV.map(|(key, prev)| (key, if key == name { value } else { prev }));
        assert!(!check(true, &args, &changed));
    }
    for (index, variable) in ENV.iter().enumerate() {
        let mut changed = ENV.to_vec();
        changed.remove(index);
        assert!(!check(true, &args, &changed));
        changed.push((variable.0, ""));
        assert!(!check(true, &args, &changed));
        let mut duplicate = ENV.to_vec();
        duplicate.push(*variable);
        assert!(!check(true, &args, &duplicate));
    }
}

#[cfg(unix)]
#[test]
fn live_profiles_require_distinct_approval() {
    let args = [
        "--ignored",
        "--exact",
        "catalog::read_public_catalogs",
        "--test-threads=1",
    ];
    let vars = ENV.map(|(key, value)| {
        (
            key,
            if key == "CLOUD_SDK_SCALEWAY_LIVE" {
                "public-catalogs-once"
            } else {
                value
            },
        )
    });
    assert!(check_profile(Profile::Catalogs, true, &args, &vars));
    assert!(!check_profile(Profile::Catalogs, false, &args, &vars));
    assert!(!check_profile(Profile::Catalogs, true, &ARGS, &vars));
    assert!(!check_profile(Profile::Catalogs, true, &args, &ENV));
    assert!(!check(true, &ARGS, &vars));
    assert!(!check(true, &args, &ENV));
    let other = [
        "--ignored",
        "--exact",
        "catalog::read_extended_catalogs",
        "--test-threads=1",
    ];
    let alt = vars.map(|(key, value)| {
        (
            key,
            if key == "CLOUD_SDK_SCALEWAY_LIVE" {
                "extended-catalogs-once"
            } else {
                value
            },
        )
    });
    assert!(check_profile(Profile::ExtendedCatalogs, true, &other, &alt));
    assert!(!check_profile(Profile::ExtendedCatalogs, true, &args, &alt));
    assert!(!check_profile(
        Profile::ExtendedCatalogs,
        true,
        &other,
        &vars
    ));
    assert!(!check_profile(Profile::Catalogs, true, &args, &alt));
    let mut recheck = args;
    recheck[2] = "catalog::recheck_public_schemas";
    let reviewed = vars.map(|(key, value)| {
        (
            key,
            if key == "CLOUD_SDK_SCALEWAY_LIVE" {
                "recheck-schemas-once"
            } else {
                value
            },
        )
    });
    assert!(check_profile(
        Profile::RecheckCatalogs,
        true,
        &recheck,
        &reviewed
    ));
    for (profile, name, environment) in [
        (Profile::EdgeNodes, ARGS, ENV),
        (Profile::Catalogs, args, vars),
        (Profile::ExtendedCatalogs, other, alt),
    ] {
        assert!(!check_profile(profile, true, &name, &reviewed));
        assert!(!check_profile(
            Profile::RecheckCatalogs,
            true,
            &recheck,
            &environment
        ));
        assert!(!check_profile(
            Profile::RecheckCatalogs,
            true,
            &name,
            &reviewed
        ));
    }
    let mut extra = vars.to_vec();
    extra.push(("CI", "true"));
    assert!(!check_profile(Profile::Catalogs, true, &args, &extra));
}

#[test]
fn ambient_authority_is_rejected_before_io() {
    for name in [
        "CI",
        "GITHUB_ACTIONS",
        "SCW_SECRET_KEY",
        "SCW_ACCESS_KEY",
        "SCW_DEFAULT_PROJECT_ID",
        "SCW_API_URL",
        "CLOUD_SDK_SCALEWAY_TOKEN",
        "CLOUD_SDK_SCALEWAY_MUTATE",
        "HTTP_PROXY",
        "https_proxy",
        "ALL_PROXY",
        "NO_PROXY",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
        "SSLKEYLOGFILE",
        "RUST_LOG",
        "RUST_BACKTRACE",
        "UNEXPECTED",
    ] {
        for value in ["", "false", "inert"] {
            let mut vars = ENV.to_vec();
            vars.push((name, value));
            assert!(!check(true, &ARGS, &vars));
        }
    }
}

#[test]
fn malformed_home_is_rejected_before_io() {
    for path in [
        "/",
        ".",
        "../foo",
        "/a/..",
        "/a/./b",
        "//a",
        "/a//b",
        "/a/",
        "/a\nb",
        "/a\0b",
        &format!("/{}", "a".repeat(4096)),
    ] {
        let mut vars = ENV.to_vec();
        vars.remove(0);
        vars.push(("HOME", path));
        assert!(!check(true, &ARGS, &vars));
    }
}

#[test]
fn outer_deadline_and_failure_are_terminal() {
    let (release, stalled) = mpsc::channel();
    let result = bounded(
        Duration::ZERO,
        move || {
            let _ = release.send(());
        },
        || {
            stalled
                .recv_timeout(Duration::from_secs(2))
                .map_err(|_| "fixture timeout")
        },
    );
    assert_eq!(result, Err(DEADLINE));
    let (signal, observed) = mpsc::channel();
    let error = bounded(
        Duration::from_secs(5),
        move || {
            let _ = signal.send(());
        },
        || Err("static failure"),
    );
    assert_eq!(error, Err("static failure"));
    assert!(observed.try_recv().is_err());
    assert_eq!(bounded(Duration::from_secs(5), || {}, || Ok(())), Ok(()));
}
