#!/usr/bin/env python3
"""One Scaleway source, drift and coverage check. No operation uses provider credentials."""

from __future__ import annotations

import argparse
import sys
import subprocess

import check_scaleway_codec_pins as codec_pins
import check_scaleway_coverage as coverage
import scaleway_control_drift as control
import scaleway_protocol_drift as protocols
import scaleway_clients as clients


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--fetch", action="store_true", help="compare live public sources; never write locks")
    mode.add_argument("--release", action="store_true", help="require live sources and complete execution")
    args = parser.parse_args(argv)
    live = args.fetch or args.release
    try:
        # Validate accepted evidence before comparing any new document to it.
        codec_pins.verify()
        entries = coverage.verify()
    except (OSError, ValueError, TypeError, KeyError, RecursionError, IndexError, subprocess.SubprocessError) as error:
        print(f"Scaleway ledger: incomplete verification: {ascii(str(error))[:300]}", file=sys.stderr)
        return 2
    print(f"Scaleway: {len(entries)} source contracts including exclusions; "
          "offline verification is not release acceptance.", flush=True)
    status = control.main(["--fetch"] if live else [])
    if live:
        status = max(status, protocols.check())
        try:
            status = max(status, codec_pins.live())
        except (OSError, ValueError, TypeError) as error:
            print(f"Scaleway codec evidence incomplete: {ascii(str(error))[:300]}", file=sys.stderr)
            status = 2
        try:
            status = max(status, clients.live())
        except (OSError, ValueError, TypeError, KeyError, RecursionError, subprocess.SubprocessError):
            print("Incomplete Scaleway JavaScript/Python SDK comparison.", file=sys.stderr)
            status = 2
    if args.release:
        try:
            coverage.verify(complete=True)
        except (OSError, ValueError, TypeError, KeyError, RecursionError, IndexError, subprocess.SubprocessError) as error:
            print(f"Scaleway execution not qualified: {ascii(str(error))[:300]}", file=sys.stderr)
            status = max(status, 1)
    return status


if __name__ == "__main__":
    raise SystemExit(main())
