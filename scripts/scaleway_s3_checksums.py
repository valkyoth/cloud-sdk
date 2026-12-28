#!/usr/bin/env python3
"""Independent offline vectors for S3 Content-MD5 and SHA-256 fixtures."""

import argparse
import base64
import hashlib
from pathlib import Path

TESTS = Path(__file__).resolve().parents[1] / "crates/cloud-sdk-scaleway/src/storage/tests"


def b64(value):
    return base64.b64encode(value).decode("ascii")


def composite(parts):
    # S3 composite checksum, not a digest of concatenated object bytes.
    raw = b"".join(hashlib.sha256(part).digest() for part in parts)
    return f"{b64(hashlib.sha256(raw).digest())}-{len(parts)}"


def vectors():
    for payload in [b"", b"abc"]:
        yield "buckets", b64(hashlib.md5(payload, usedforsecurity=False).digest())
        yield "objects", b64(hashlib.sha256(payload).digest())
    first = b"x" * 5_000_000
    yield "multipart", b64(hashlib.sha256(first).digest())
    yield "multipart", composite([b"abc"])
    yield "multipart", composite([first, b"abc"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--print", action="store_true", dest="show")
    args = parser.parse_args()
    for fixture, vector in vectors():
        if args.show:
            print(fixture, vector)
        elif f'"{vector}"' not in (TESTS / f"{fixture}.rs").read_text():
            raise SystemExit(f"S3 {fixture}: missing or stale checksum fixture")
    if not args.show:
        print("S3: verified 7 independent digest fixtures")
