#!/usr/bin/env sh
set -eu

. scripts/enforce_bundled_aws_lc.sh

scripts/validate-release-readiness.sh v1.2.0
reviewed_head="$(git rev-parse HEAD)"
scripts/check_scaleway_candidate.sh
scripts/check_release_governance.py --live

if [ "$(git rev-parse HEAD)" != "$reviewed_head" ]; then
    echo "release gate: HEAD changed while checks were running" >&2
    exit 1
fi

scripts/validate-release-readiness.sh v1.2.0
