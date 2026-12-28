#!/usr/bin/env python3
"""Build standalone Scaleway consumers from the installation and example fences.

Run from the checkout with the usual offline Cargo cache. --self-test also
mutates the setup instructions and verifies a missing direct import with rustc.
No documented shell commands or example binaries are executed.
"""

import argparse
import json
import os
from pathlib import Path
import shlex
import subprocess
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
PROVIDER = "cloud-sdk-scaleway"
CORE = "cloud-sdk"
README = ROOT / "crates" / PROVIDER / "README.md"
GUIDE = ROOT / "docs/SCALEWAY_CLIENT.md"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def fences(text):
    """Only the guide's documented, top-level Markdown fences are accepted."""
    lines = iter(text.splitlines())
    for line in lines:
        if not line.startswith("```"):
            continue
        language = line[3:].strip()
        body = []
        for line in lines:
            if line.strip() == "```":
                break
            body.append(line)
        else:
            raise ValueError(f"unclosed {language} fence")
        yield language, "\n".join(body) + "\n"


def install(block, mode, *, checkout=False):
    """Parse the two user commands as data, never pass them to a shell."""
    dependencies = {}
    for line in block.replace("\\\n", " ").splitlines():
        words = shlex.split(line, comments=True)
        if not words:
            continue
        require(words[:2] == ["cargo", "add"] and len(words) >= 3, "expected cargo add")
        name = words[2]
        require(name in (CORE, PROVIDER) and name not in dependencies,
                f"unexpected or duplicate direct dependency: {name}")
        options = {}
        path = None
        flags = iter(words[3:])
        for flag in flags:
            if flag == "--no-default-features":
                require("default-features" not in options, f"duplicate {flag}")
                options["default-features"] = False
                continue
            key, equals, features = flag.partition("=")
            if key == "--path":
                require(checkout and path is None, f"unexpected --path for {name}")
                path = features if equals else next(flags, "")
                continue
            require(key in ("--features", "-F") and "features" not in options,
                    f"unsupported cargo add option: {flag}")
            if not equals:
                features = next(flags, "")
            options["features"] = sorted(features.replace(",", " ").split())
        if checkout:
            require(path == f"/path/to/cloud-sdk/crates/{name}", f"wrong checkout path for {name}")
        dependencies[name] = options
    require(set(dependencies) == {PROVIDER, CORE}, "add cloud-sdk-scaleway and cloud-sdk directly")
    require(dependencies[CORE] == {"default-features": False},
            "expected cargo add cloud-sdk --no-default-features")
    require(dependencies[PROVIDER].get("features") == sorted(["control", mode]),
            f"expected only control,{mode} on cloud-sdk-scaleway")
    return dependencies


def examples(text, title):
    shell, rust = [], []
    for language, body in fences(text):
        if language in {"sh", "bash", "shell"} and "cargo add" in body:
            shell.append(body)
        if language in {"rust", "no_run", "rust,no_run"}:
            # The consumer has no features of its own. Never compile away
            # README functions behind rustdoc's provider-only cfg guards.
            rust.append("\n".join(
                line.removeprefix("# ") for line in body.splitlines()
                if not line.startswith("# #[cfg(")
            ) + "\n")
    require(all(r.strip() for r in rust), f"{title}: empty Rust example")
    return shell, rust


def plans(readme, guide):
    setup, provider = examples(readme, "README")
    installs, client = examples(guide, "client guide")
    require(len(setup) == 2, "expected README checkout and publication cargo add fences")
    require(len(provider) == 3, "expected README identities, projects and Edge examples")
    require(len(installs) == 2 and len(client) == 4,
            "expected blocking and async setup and all four client examples")
    local = install(setup[0], "blocking-rustls", checkout=True)
    blocking = install(setup[1], "blocking-rustls")
    require(local == blocking == install(installs[0], "blocking-rustls"),
            "README and blocking guide installation disagree")
    asynchronous = install(installs[1], "async-rustls")
    return blocking, asynchronous, provider, client


def alternatives(asynchronous):
    """Compile the alternate execution methods named in prose against the actual adapter."""
    constructor = "asynchronous" if asynchronous else "blocking"
    bounds = ("auth::AsyncAuthenticatedTransport<Error: DeliveryClassified> + "
              "auth::LocalAsyncAuthenticatedTransport<Error: DeliveryClassified> + Sync"
              if asynchronous else "auth::BlockingAuthenticatedTransport<Error: DeliveryClassified>")
    modes = ("async", "local_async") if asynchronous else ("blocking",)
    methods = []
    for mode in modes:
        edge = "local" if mode == "local_async" else mode
        methods.extend([
            f"let _ = ControlClient::<T>::read_{mode}::<ListProjects>;",
            f"let _ = ReadPager::<T, ListProjects>::next_{mode};",
            f"let _ = JobWatch::<T, GetJobRun>::poll_{mode}::<fn() -> MonotonicInstant>;",
            "let _ = ControlClient::<T>::list_edge_nodes" +
            (f"_{edge};" if asynchronous else ";"),
        ])
    references = "\n        ".join(methods)
    return f"""
pub mod native {{
    use cloud_sdk::{{authentication as auth, retry::MonotonicInstant,
        transport::{{BoundTransport, DeliveryClassified}}}};
    use cloud_sdk_scaleway::{{control::{{AdapterError, ControlClient, JobWatch, ReadPager,
        RequestTimeouts, account::v3::project::ListProjects, serverless_jobs::v1alpha2::api::GetJobRun}},
        credentials::XAuthToken, endpoint::ControlPlane, identity::AccountScope}};

    fn methods<T: BoundTransport + {bounds}>(_: &ControlClient<'_, T>) {{
        {references}
    }}
    pub fn bind(route: ControlPlane, account: AccountScope<'_>, token: XAuthToken,
        replacement: XAuthToken, limits: RequestTimeouts) -> Result<(), AdapterError> {{
        let client = ControlClient::{constructor}(route, account, token, limits)?;
        methods(&client);
        client.rotate_token(replacement)?;
        Ok(())
    }}
}}
"""


def program(provider, client, *, asynchronous):
    identity, projects, nodes = provider
    discovery, count, observe, create = client
    # Keep imports and local aliases isolated, like independent rustdoc examples.
    source = f"fn main() {{\n{identity}}}\npub fn discover() {{\n{discovery}}}\n"
    if asynchronous:
        functions = {"observe": observe}
    else:
        source += projects + nodes + """
pub fn entry_points() {
    let _ = count_projects;
    let _ = nodes;
}
"""
        functions = {"count": count, "create": create}
    for name, body in functions.items():
        source += f"mod example_{name} {{\n{body}}}\npub use example_{name}::{name};\n"
    return source + alternatives(asynchronous)


def manifest(name, dependencies):
    package = tomllib.loads((ROOT / "Cargo.toml").read_text("utf-8"))["workspace"]["package"]
    lines = ["[workspace]", "[package]", f'name = "{name}"', "publish = false",
             f'edition = "{package["edition"]}"', f'rust-version = "{package["rust-version"]}"',
             "[lints.rust]", 'unsafe_code = "forbid"', 'warnings = "deny"']
    for dep, options in dependencies.items():
        path = ROOT / "crates" / dep
        lines += [f"[dependencies.{dep}]", "path = " + json.dumps(str(path), ensure_ascii=False)]
        lines.extend(f"{key} = {json.dumps(value)}" for key, value in options.items())
    return "\n".join(lines) + "\n"


def packages(lock):
    return {(row["name"], row["version"], row.get("source"), row.get("checksum"))
            for row in tomllib.loads(lock)["package"]}


def build(work, name, dependencies, source, *, missing=False):
    directory = work / name
    (directory / "src").mkdir(parents=True)
    (directory / "src/main.rs").write_text(source, encoding="utf-8")
    path = directory / "Cargo.toml"
    path.write_text(manifest(name, dependencies), encoding="utf-8")
    lock = directory / "Cargo.lock"
    seed = (ROOT / "Cargo.lock").read_text("utf-8")
    lock.write_text(seed, encoding="utf-8")
    env = dict(os.environ, CARGO_NET_OFFLINE="true", CARGO_INCREMENTAL="0",
               CARGO_PROFILE_DEV_DEBUG="0", AWS_LC_SYS_USE_SYSTEM="0")
    env.setdefault("CARGO_TARGET_DIR", str(work / "target"))
    env.setdefault("CARGO_BUILD_JOBS", "4")

    def cargo(command, *args, check=True):
        return subprocess.run(
            ["cargo", command, "--offline", "--manifest-path", str(path), *args],
            cwd=ROOT, env=env, text=True, stdout=subprocess.PIPE,
            stderr=None if check else subprocess.PIPE, check=check, timeout=600,
        )

    # Only the temporary consumer and the reachable subset of the pinned
    # packages belong in its lock. Let Cargo prune workspace/dev dependencies
    # offline, then reject any different registry version, source or checksum.
    cargo("tree", "--depth", "0")
    added = packages(lock.read_text("utf-8")) - packages(seed)
    require(len(added) == 1 and all(n == name and src is None and digest is None
                                  for n, _, src, digest in added),
            f"{name}: consumer dependencies differ from Cargo.lock: {added}")
    if not missing:
        cargo("build", "--locked", "--quiet")
        return

    result = cargo("build", "--locked", "--message-format=json", check=False)
    require(result.returncode != 0, "missing direct cloud-sdk unexpectedly built")
    diagnostics = (json.loads(line) for line in result.stdout.splitlines())
    require(any(d.get("reason") == "compiler-message" and d["target"]["name"] == name
                and (d["message"]["code"] or {}).get("code") in ("E0432", "E0433")
                and "`cloud_sdk`" in d["message"]["message"] for d in diagnostics),
            "expected unresolved cloud_sdk import, got: " + result.stderr)


def regressions(readme, guide):
    checkout, release = examples(readme, "README")[0]
    blocking, asynchronous = examples(guide, "client guide")[0]

    def reject(source, instructions):
        try:
            plans(source, instructions)
        except ValueError:
            return
        raise ValueError("accepted stale consumer instructions")

    reject(readme.replace(checkout, release, 1), guide)
    reject(readme.replace(release, checkout, 1), guide)
    reject(readme.replace(checkout, checkout.replace("crates/cloud-sdk-scaleway", "crates/cloud-sdk")),
           guide)
    reject(readme.replace(checkout, checkout.replace("/path/to/cloud-sdk/", "/old/")), guide)
    reject(readme.replace(checkout, ""), guide)
    reject(readme.replace(release, ""), guide)
    provider_only = "cargo add cloud-sdk-scaleway --features control,blocking-rustls\n"
    for wrong in (
        provider_only,
        provider_only + "cargo add cloud-sdk\n",
        provider_only + "cargo add --dev cloud-sdk --no-default-features\n",
        "cargo add cloud-sdk-scaleway --features blocking-rustls\n"
        "cargo add cloud-sdk --no-default-features\n",
        asynchronous,
        blocking + asynchronous,
    ):
        reject(readme.replace(release, wrong, 1), guide)
        reject(readme, guide.replace(blocking, wrong, 1))
    reject(readme, guide.replace(asynchronous, blocking, 1))
    reject(readme, guide.replace(asynchronous, provider_only.replace("blocking", "async"), 1))


def check(readme, guide, *, self_test=False):
    blocking, asynchronous, provider, client = plans(readme, guide)
    if self_test:
        regressions(readme, guide)
    with tempfile.TemporaryDirectory(prefix="scaleway-consumer-") as tmp:
        work = Path(tmp)
        for mode, deps in (("blocking", blocking), ("async", asynchronous)):
            build(work, f"consumer-{mode}", deps,
                  program(provider, client, asynchronous=mode == "async"))
            print(f"Scaleway downstream: {mode} build passed", flush=True)
        if self_test:
            build(work, "consumer-missing-core", {PROVIDER: blocking[PROVIDER]},
                  "fn main() {\n" + provider[0] + "}\n", missing=True)
            print("Scaleway downstream: stale installations and missing direct import rejected")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--self-test", action="store_true", help="also run negative regressions")
    args = cli.parse_args()
    try:
        check(README.read_text("utf-8"), GUIDE.read_text("utf-8"), self_test=args.self_test)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        raise SystemExit(f"Scaleway consumer check failed: {error}") from error
