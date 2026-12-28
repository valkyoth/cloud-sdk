#!/usr/bin/env python3
"""Credential-free bounded retrieval for Scaleway inventory evidence."""

from __future__ import annotations

import json
import os
from pathlib import Path
import re
import ssl
import subprocess
import sys
import time
import urllib.request
from urllib.parse import urlsplit

from scaleway_codec_sources import admitted as codec_source
from scaleway_protocol_sources import DOC_REV, PROVIDER, URLS

MAX_SOURCE = 10 * 1024 * 1024
MAX_TOTAL = 128 * 1024 * 1024
SDK_REVISION = "12bf62aead45535f1a6f537530fa84e81b78a2e5"
SDK_TREE = f"https://api.github.com/repos/scaleway/scaleway-sdk-go/git/trees/{SDK_REVISION}?recursive=1"
PUBLIC_REFS = frozenset({
    "https://api.github.com/repos/scaleway/scaleway-sdk-js/git/ref/heads/main",
    "https://api.github.com/repos/scaleway/scaleway-sdk-python/git/ref/heads/main",
    "https://codeload.github.com/scaleway/scaleway-sdk-js/tar.gz/9656ffc7c4dc9633a9fe9f5c4a768028a1201535",
    "https://codeload.github.com/scaleway/scaleway-sdk-python/tar.gz/39bcd4445c87f6c4d66e0f9f293434580f2269de",
    "https://api.github.com/repos/scaleway/scaleway-sdk-go/git/ref/heads/main",
    "https://api.github.com/repos/scaleway/scaleway-sdk-go/releases",
    "https://api.github.com/repos/scaleway/docs-content/git/ref/heads/main",
})


class InventoryError(ValueError):
    """Evidence is incomplete, ambiguous, or outside its reviewed bounds."""


def approved_url(url: str) -> None:
    if not isinstance(url, str) or len(url) > 1024 or any(ord(c) <= 32 for c in url):
        raise InventoryError("invalid source URL")
    parts = urlsplit(url)
    if (parts.scheme != "https" or parts.username is not None or parts.password is not None
            or parts.port is not None or parts.fragment):
        raise InventoryError("source authority is not approved")
    if url in PUBLIC_REFS or url in URLS.values() or codec_source(url):
        return
    if re.fullmatch(r"https://api\.github\.com/repos/scaleway/(?:scaleway-sdk-go|docs-content)"
                    r"/git/trees/[0-9a-f]{40}\?recursive=1", url):
        return
    revision = re.fullmatch(r"https://raw\.githubusercontent\.com/scaleway/docs-content/"
                            r"([0-9a-f]{40})/pages/[a-z0-9/-]+\.mdx", url)
    if revision and url.replace(revision[1], DOC_REV, 1) in PROVIDER.values():
        return
    if parts.query:
        raise InventoryError("source query is not approved")
    if parts.hostname == "www.scaleway.com" and re.fullmatch(
        r"/en/developers/(?:api(?:/[a-z0-9_/-]+(?:/schema\.yml)?)?|assets/[A-Za-z0-9_.-]+\.js)",
        parts.path,
    ) and "//" not in parts.path:
        return
    if parts.hostname == "raw.githubusercontent.com" and re.fullmatch(
        rf"/scaleway/scaleway-sdk-go/{SDK_REVISION}/api/[a-z0-9_/-]+\.go", parts.path
    ) and "//" not in parts.path:
        return
    raise InventoryError("source URL is outside the admitted public documentation origins")


class NoRedirects(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args: object, **kwargs: object) -> None:
        raise InventoryError("source redirect rejected; review the canonical URL")


def read_bounded(response: object, limit: int) -> bytes:
    announced = response.headers.get("Content-Length")
    if announced is not None and (not announced.isascii() or not announced.isdecimal()
                                  or int(announced) > limit):
        raise InventoryError("invalid or oversized source content length")
    if response.headers.get("Content-Encoding", "identity") != "identity":
        raise InventoryError("compressed source response rejected")
    data = bytearray()
    while True:
        chunk = response.read(min(65536, limit + 1 - len(data)))
        if not chunk:
            if announced is not None and len(data) != int(announced):
                raise InventoryError("incomplete source response")
            return bytes(data)
        data.extend(chunk)
        if len(data) > limit:
            raise InventoryError("source byte limit exceeded")


def worker(url: str, limit: int) -> bytes:
    approved_url(url)
    if type(limit) is not int or not 0 < limit <= MAX_SOURCE:
        raise InventoryError("invalid source byte budget")
    opener = urllib.request.build_opener(
        urllib.request.ProxyHandler({}),
        urllib.request.HTTPSHandler(context=ssl.create_default_context()), NoRedirects(),
    )
    request = urllib.request.Request(url, headers={
        "User-Agent": "cloud-sdk-scaleway-inventory/1.1.0",
        "Accept-Encoding": "identity",
    })
    with opener.open(request, timeout=10) as response:
        if response.status != 200 or response.geturl() != url:
            raise InventoryError("unexpected source status or final URL")
        return read_bounded(response, limit)


def fetch(url: str, limit: int = MAX_SOURCE, *, timeout: float = 60) -> bytes:
    approved_url(url)
    if type(limit) is not int or not 0 < limit <= MAX_SOURCE:
        raise InventoryError("invalid source byte budget")
    try:
        if url.startswith("https://www.scaleway.com/"):
            return public_document(url, limit, timeout)
        result = subprocess.run(
            [sys.executable, "-E", "-s", str(Path(__file__).resolve()), "--worker"],
            input=json.dumps([url, limit]).encode("ascii"), stdout=subprocess.PIPE,
            env={"PATH": os.defpath, "LC_ALL": "C"} if codec_source(url) else None,
            stderr=subprocess.DEVNULL, check=True, timeout=timeout,
        )
    except subprocess.TimeoutExpired:
        raise InventoryError("source retrieval deadline exceeded; worker killed and reaped") from None
    except (OSError, subprocess.CalledProcessError):
        raise InventoryError(f"public source retrieval failed: {url}") from None
    if len(result.stdout) > limit:
        raise InventoryError("source worker exceeded byte budget")
    return result.stdout


def public_document(url: str, limit: int, timeout: float) -> bytes:
    """Fetch published static documentation with the system curl, without config or credentials."""
    approved_url(url)
    if not url.startswith("https://www.scaleway.com/") or type(limit) is not int or not 0 < limit <= MAX_SOURCE:
        raise InventoryError("invalid documentation request")
    # 8.4 added enforcement during a transfer with no declared Content-Length.
    # Run curl directly under the caller's deadline so timeout also reaps it.
    env = {"PATH": os.defpath, "LC_ALL": "C"}
    deadline = time.monotonic() + timeout
    version = subprocess.run(["curl", "-q", "--version"], env=env, stdin=subprocess.DEVNULL,
                             stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, check=True,
                             timeout=min(2, timeout))
    parsed = re.match(rb"curl (\d+)\.(\d+)\.(\d+) ", version.stdout)
    if not parsed or tuple(map(int, parsed.groups())) < (8, 4, 0):
        raise InventoryError("public documentation requires curl >= 8.4.0")
    data = subprocess.run([
        "curl", "-q", "--silent", "--fail", "--globoff", "--noproxy", "*",
        "--proto", "=https", "--max-filesize", str(limit), "--connect-timeout", "10",
        "--header", "Accept-Encoding: identity", "--write-out", "\n%{response_code}:%header{content-encoding}",
        "--url", url,
    ], env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
        check=True, timeout=max(0.0, deadline - time.monotonic())).stdout
    raw, sep, status = data.rpartition(b"\n")
    if not sep or not 0 < len(raw) <= limit or status not in (b"200:", b"200:identity"):
        raise InventoryError("unexpected public document status, encoding or length")
    return raw


if __name__ == "__main__":
    if sys.argv[1:] != ["--worker"]:
        raise SystemExit("internal source-fetch worker")
    try:
        url, limit = json.loads(sys.stdin.buffer.read(4096))
        sys.stdout.buffer.write(worker(url, limit))
    except Exception:
        raise SystemExit(1) from None
