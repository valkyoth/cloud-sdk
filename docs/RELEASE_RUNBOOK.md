# Release Runbook

This is the operational summary for an existing milestone. The normative
requirements and pentest evidence model remain in the
[release plan](RELEASE_PLAN.md).

## Dependency updates

Prefer at least seven days of registry history for routine new package
versions. For an urgent security fix, document the reason for early adoption
and review the source and ownership changes immediately rather than delaying
the fix. This is a review guideline, not an automated age check. Exact
third-party requirements also constrain downstream resolution: a lockfile
refresh alone cannot pick up a newer patch of an exact pin. Prioritize a
maintenance release when an admitted version needs a security update.

## Implementation Stop

1. Finish code, tests, docs, crate versions, release metadata, lockfiles, and
   all SBOMs.
2. Set `release-crates.toml` to `stage = "candidate"` for an untagged post-1.0
   implementation train, `stage = "internal"` for a historical pre-1.0
   intermediate tag, or `stage = "public"` for a publishable checkpoint.
3. Keep `baseline` at the preceding public checkpoint, set `review_baseline`
   to the immediately preceding tag, and list every minor and patch tag after
   the public baseline through the candidate in `cumulative_milestones`.
4. Candidate and internal stages select no crates for publication. Candidate
   packages share the selected post-1.0 version; historical internal stages
   retain published supporting-crate versions. Public stages cumulatively
   classify every changed package and publish in dependency order.
5. Run `scripts/checks.sh`, the version-specific release gate prerequisites,
   `cargo deny check`, and `cargo audit`.

For `1.2.0` run `scripts/check_scaleway_candidate.sh` on a clean commit
after installing the [release tools](SCALEWAY_QUALIFICATION.md). It checks
the proposed seven-package order without selecting or uploading packages.
For public promotion, refresh the repository and core READMEs together
and remove unpublished status from the provider README. Keep both
installation examples in the provider README: a local checkout (no specific
branch required), then crates.io. Recheck the examples with
`python3 scripts/check_scaleway_consumer.py --self-test`. Stage and selection
changes require explicit approval. The final gate is
`scripts/release_1_2_gate.sh`, not the pre-review check.

## Pentest

1. Commit the complete implementation-stop state and run an incremental
   pentest against `review_baseline`.
2. Record `Security-Review: PASS` and `Pentest: PASS` in the release notes,
   then commit `security/pentest/vX.Y.Z.md` with the exact reviewed commit.
3. For an intermediate tag, also record
   `Publication: DEFERRED TO v0.N.0`. For a public checkpoint, record
   `Publication: PENDING`.
4. Confirm GitHub CI and CodeQL on the final report commit and run the
   version-specific gate.
5. Create and push the ordinary signed annotated `vX.Y.Z` tag only after the
   maintainer explicitly approves it.
6. Do not run `scripts/release_crates.py` for `stage = "internal"`; it refuses
   crates.io publication for that stage.

Every intermediate tag remains inside the package-change range published at
the next checkpoint. Patch tags receive their own incremental pentest but do
not reset or advance the publication schedule.

## Public Checkpoint

The historical pre-1.0 train published every fifth minor and ended with the
complete v0.100.0 candidate. Stable releases are public checkpoints and follow
SemVer. Material security or compatibility needs may require an exceptional
release, but it still receives the same controls. `v1.0.0` requires a
full-project assessment against v0.100.0.

For versions staged directly as public, before pentest:

1. Confirm the release plan is `stage = "public"`, `review_baseline` names the
   preceding tag, and the milestone list includes every tag after the public
   baseline.
2. Run the full local and version-specific gates.
3. Commit the exact implementation-stop state for pentest.
4. Do not change release-sensitive files while that commit is under pentest.

## Pentest And Retest

1. Record temporary findings in root `PENTEST.md`; never commit that file.
2. Fix findings, add regression tests, update documentation, remove
   `PENTEST.md`, regenerate SBOMs, and repeat all local checks.
3. Commit the new implementation state whenever a fix changes it, then repeat
   pentest.
4. After a green retest, add `security/pentest/vX.Y.Z.md` with `Status: PASS`,
   the applicable assessment, baseline, range end, exact full implementation
   `Reviewed-Commit`, tester, scope, and date.
   When the first pentest has no findings, document that result directly; a
   redundant retest is not required.
5. Commit the permanent report together with any final release metadata. The
   reviewed implementation commit must remain an ancestor of this commit.

## Tag Gate

After GitHub CI and CodeQL are green on the final release commit:

```sh
scripts/release_0_N_gate.sh
```

The gate must begin and end at one clean unchanged `HEAD`. For an intermediate
tag it validates the security review, incremental pentest, and exact
publication deferral. For a public checkpoint it additionally verifies that
every preceding tag in the publication train contains its own pentest evidence.
Both stages prove that the reviewed commit is an ancestor of the release commit,
run local and live drift checks, check SBOM freshness, and require the pinned
dependency security tools.

Create and push a signed annotated tag only after the maintainer explicitly
approves tagging. Only a public stage may continue to crates.io. The publisher
verifies the accumulated package plan and that the tag points at `HEAD`; it must
not revive retired provider-specific helper crates. It always refreshes
`cargo audit` after tag verification and before confirmation so advisories
disclosed after the release gate still block publication. It does not rerun
the complete gate by default because the signed tag already binds the unchanged
commit that passed that gate and GitHub checks. Use
`scripts/release_crates.py --rerun-gate` only when an intentional second,
network-sensitive gate run is required.

`git verify-tag` uses the release operator's configured Git signature trust.
The publisher proves tag integrity, not maintainer identity through a
repository-pinned fingerprint; signer authorization and key rotation remain
release-host responsibilities.

Immediately before every crate publication, the publisher rechecks that
`HEAD`, the clean worktree, annotated tag target, and tag signature still
match the originally approved commit. Every publication uses `--locked`; a
checkout, tag replacement, or filesystem change during confirmation or a
crates.io wait aborts the remaining sequence. Clean-tree checks explicitly
request all untracked files and do not trust repository Git status display
configuration.

After the initial confirmation, each selected package gets a Cargo publish
dry run and a fresh local archive checksum. The publisher checks the crates.io
sparse index immediately after upload, including the last crate. It proceeds
only when the exact version is visible, not yanked, and matches that SHA-256.
There is no per-crate Enter prompt. The script's own `--dry-run` only prints
the planned uploads and does not poll the registry.

Update-only releases proceed as soon as the index confirms each upload.
When the selection includes a new crate name (`previous_version = "none"`),
allow at least 120 seconds between uploads and 660 seconds between two new
names. Index, ownership and packaging checks count toward these intervals.
On resume the clock restarts before verifying the earlier packages because
the sparse index does not record publication times. There is no final sleep.

Missing versions are polled every ten seconds for up to 31 checks. Explicit
HTTP 429 responses honor the registry delay (minimum 60 seconds for reads,
120 for updates and 660 for new names), with at most four attempts.
The retry budget is ten minutes per index confirmation or update and one
hour per new name. Before retrying an upload the script checks
the index and revalidates the signed checkout. Timeouts and ambiguous upload
errors stop the sequence rather than repeating a potentially successful write.

After checking the registry, resume from the first unpublished selected crate
with `scripts/release_crates.py --start-at PACKAGE` on the same signed tag.
Earlier selected packages are verified against fresh archive checksums before
any new upload. Investigate checksum mismatches instead of bypassing them.

Repository checks also extract the generated `cloud-sdk-reqwest` crate and
compile its deterministic-root tests with `--locked`. FIPS is absent and
checked by the Brynja deferment gate. Package generation and extracted-crate compilation use fresh,
script-owned target directories so inherited Cargo configuration cannot cause
a stale archive to be validated.

## Failure Handling

- If CI or CodeQL finds an issue, fix it, update the security review or public
  report as applicable, commit, and wait for GitHub again.
- A failed CI runner may be retriggered with an empty commit when GitHub does
  not allow reruns; document the operational-only commit in the report.
- A pentest finding requires a new implementation commit, retest, and updated
  `Reviewed-Commit`.
- Never bypass dirty-tree, release-stage, cumulative-range, applicable pentest,
  signed-tag, dependency, drift, or SBOM checks to complete a release.
