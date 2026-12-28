#!/usr/bin/env python3
"""Offline SigV4 oracle: fixed, synthetic fixtures only. No credential lookup."""

import argparse
import base64
import hashlib
import hmac
from pathlib import Path
import subprocess
from urllib.parse import parse_qsl, quote, unquote

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / "crates/cloud-sdk-scaleway/src/signing/tests/vectors.txt"
WHEN = "20130524T000000Z"
S3 = "examplebucket.s3.fr-par.scw.cloud"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def signature(service, region, text):
    key = b"AWS4fixture-only"
    for value in (WHEN[:8], region, service, "aws4_request"):
        key = hmac.digest(key, value.encode(), "sha256")
    return hmac.digest(key, text.encode(), "sha256").hex()


def request(service, region, method, uri, fields, body, marker=None, expires=None):
    scope = f"{WHEN[:8]}/{region}/{service}/aws4_request"
    path, _, query = uri.partition("?")
    path = quote(unquote(path) if service == "s3" else path)
    pairs = parse_qsl(query, keep_blank_values=True, errors="strict")
    headers = {k.lower(): " ".join(v.split()) for k, v in fields.items()}
    payload = marker or digest(body)
    if expires is None:
        headers["x-amz-date"] = WHEN
        if service == "s3":
            headers["x-amz-content-sha256"] = payload
    names = ";".join(sorted(headers))
    if expires is not None:
        payload = "UNSIGNED-PAYLOAD"
        pairs.extend([
            ("X-Amz-Algorithm", "AWS4-HMAC-SHA256"),
            ("X-Amz-Credential", f"TESTACCESS/{scope}"),
            ("X-Amz-Date", WHEN),
            ("X-Amz-Expires", str(expires)),
            ("X-Amz-SignedHeaders", names),
        ])
    encoded = sorted((quote(k, safe=""), quote(v, safe="")) for k, v in pairs)
    query = "&".join(f"{k}={v}" for k, v in encoded)
    fields = "".join(f"{k}:{headers[k]}\n" for k in sorted(headers))
    canonical = "\n".join([method, path, query, fields, names, payload])
    text = "\n".join(["AWS4-HMAC-SHA256", WHEN, scope, digest(canonical.encode())])
    return signature(service, region, text)


def stream(trailer):
    data = b"z" * 16384 + b"\x00tail\r\n"
    marker = "STREAMING-AWS4-HMAC-SHA256-PAYLOAD" + ("-TRAILER" if trailer else "")
    fields = {
        "host": S3, "content-encoding": "aws-chunked",
        "x-amz-decoded-content-length": str(len(data)),
    }
    checksum = base64.b64encode(hashlib.sha256(data).digest()).decode()
    if trailer:
        fields["x-amz-trailer"] = "x-amz-checksum-sha256"
    scope = WHEN[:8] + "/fr-par/s3/aws4_request"

    def frames(previous):
        wire = bytearray()
        chunks = [data[i:i + 8192] for i in range(0, len(data), 8192)]
        for chunk in chunks + [b""]:
            text = "\n".join(["AWS4-HMAC-SHA256-PAYLOAD", WHEN, scope, previous,
                              digest(b""), digest(chunk)])
            previous = signature("s3", "fr-par", text)
            wire.extend(f"{len(chunk):x};chunk-signature={previous}\r\n".encode())
            if chunk:
                wire.extend(chunk + b"\r\n")
        if trailer:
            line = f"x-amz-checksum-sha256:{checksum}"
            text = "\n".join(["AWS4-HMAC-SHA256-TRAILER", WHEN, scope, previous,
                              digest((line + "\n").encode())])
            value = signature("s3", "fr-par", text)
            wire.extend(f"{line}\r\nx-amz-trailer-signature:{value}\r\n".encode())
        return wire + b"\r\n"

    fields["content-length"] = str(len(frames("0" * 64)))
    seed = request("s3", "fr-par", "PUT", "/stream", fields, data, marker)
    return seed, digest(frames(seed))


def vectors():
    result = {}
    body = b"scw\x00data\n"
    result["object"] = request(
        "s3", "fr-par", "PUT", "/a%20b/%2B%24/%C3%A5.txt?z=last&part=2&acl&part=%2F&part=1&part=1&part=",
        {"Host": S3, "X-Amz-Meta-Note": "Two   Words", "Content-Type": "application/octet-stream"}, body)
    result["share"] = request(
        "s3", "fr-par", "GET", "/key?versionId=%2Fv%2B1&response-content-type=text%2Fplain",
        {"Host": S3, "Range": "bytes=0-9"}, b"", expires=60)
    result["upload"] = request(
        "s3", "fr-par", "PUT", "/key",
        {"Host": S3, "x-amz-checksum-sha256": base64.b64encode(hashlib.sha256(body).digest()).decode()},
        body, expires=60)
    result["queue"] = request(
        "sqs", "fr-par", "POST", "/tenant%20id/work",
        {"Host": "sqs.mnq.fr-par.scaleway.com", "Content-Type": "application/x-www-form-urlencoded"},
        b"Action=SendMessage&MessageBody=hello%20world&Version=2012-11-05")
    result["topic"] = request(
        "sns", "nl-ams", "POST", "/",
        {"Host": "sns.mnq.nl-ams.scaleway.com", "Content-Type": "application/x-www-form-urlencoded"},
        b"Action=Publish&Message=hello&Version=2010-03-31")
    result["seed"], result["wire"] = stream(False)
    result["trailer_seed"], result["trailer_wire"] = stream(True)
    return "".join(f"{name} {value}\n" for name, value in result.items())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--show", action="store_true", help="print the expected fixtures only")
    args = parser.parse_args()
    expected = vectors()
    if args.show:
        print(expected, end="")
        return
    if FIXTURES.read_bytes() != expected.encode("ascii"):
        raise SystemExit("Scaleway signing vectors differ from the offline reference")
    run = subprocess.run(
        ["cargo", "test", "--offline", "--locked", "-p", "cloud-sdk-scaleway",
         "--no-default-features", "--features", "sigv4", "--lib", "signing::",
         "--", "--format=pretty", "--color=never"],
        cwd=ROOT, stdout=subprocess.PIPE, text=True, check=False,
    )
    print(run.stdout, end="")
    run.check_returncode()
    required = {
        "s3_get_range", "s3_share_object", "published_aws_seed_and_chunk_signatures",
        "published_aws_trailer_signature", "three_mode_parity_with_independent_wire_vectors",
        "s3_preserves_wire_bytes_and_sorts_encoded_pairs_without_collapsing_them",
        "s3_presign_preserves_existing_query_and_encodes_signed_header_names",
        "presigned_put_has_a_signed_checksum_for_exactly_one_body",
        "queue_and_topic_sign_the_query_protocol_body_without_s3_headers",
        "guarded_key_storage_and_early_failure_cleanup",
    }
    passed = {line.removesuffix(" ... ok").rsplit("::", 1)[-1]
              for line in run.stdout.splitlines()
              if line.startswith("test signing::") and line.endswith(" ... ok")}
    if missing := required - passed:
        raise SystemExit(f"missing signing evidence: {sorted(missing)}")


if __name__ == "__main__":
    main()
