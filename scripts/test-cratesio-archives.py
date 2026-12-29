#!/usr/bin/env python3
"""Archive inspector rejects malformed members without extracting them."""

import io
from pathlib import Path
import tarfile
import tempfile

from check_cratesio_archives import LICENSES, ROOT, inspect
from check_candidate_reproduction import PACKAGES


def main():
    licenses = {name: (ROOT / name).read_bytes() for name in LICENSES}
    for package in PACKAGES:
        for name, content in licenses.items():
            path = ROOT / "crates" / package / name
            assert path.is_file() and not path.is_symlink() and path.read_bytes() == content, path

    prefix = "cloud-sdk-cratesio-1.1.0"
    required = [f"{prefix}/{name}" for name in
                ("Cargo.toml", "Cargo.lock", "README.md", "src/lib.rs")]
    cases = [(extra, licenses) for extra in (
        None, f"{prefix}/../escape", f"{prefix}/.env", f"{prefix}/token.key",
        required[0], "/absolute", "symlink",
    )]
    for name, content in licenses.items():
        cases.append((None, {k: v for k, v in licenses.items() if k != name}))
        cases.append((None, {**licenses, name: b"!" + content[1:]}))
        cases.append((None, {**licenses, name: content + b"!"}))
    with tempfile.TemporaryDirectory() as directory:
        for extra, texts in cases:
            path = Path(directory) / "test.crate"
            valid = extra is None and texts == licenses
            with tarfile.open(path, "w:gz") as archive:
                for name, content in texts.items():
                    member = tarfile.TarInfo(f"{prefix}/{name}")
                    member.size = len(content)
                    archive.addfile(member, io.BytesIO(content))
                for name in required + ([] if extra is None else [extra]):
                    member = tarfile.TarInfo(name)
                    if name == "symlink":
                        member.type = tarfile.SYMTYPE
                        member.linkname = "/outside"
                        archive.addfile(member)
                    else:
                        member.size = 1
                        archive.addfile(member, io.BytesIO(b"x"))
            try:
                inspect(path, prefix)
            except ValueError:
                assert not valid
            else:
                assert valid, extra
    print(f"{len(cases)} archive member cases and {len(PACKAGES)} license pairs passed.")


if __name__ == "__main__":
    main()
