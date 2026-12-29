#!/usr/bin/env python3
"""Run the offline Rust examples in our Scaleway guides with this checkout's crates."""

from check_guide_examples import ROOT, check


if __name__ == "__main__":
    guides = [path for path in sorted((ROOT / "docs").glob("SCALEWAY_*.md"))
              if "```rust" in path.read_text(encoding="utf-8")]
    check("Scaleway", guides, "cloud-sdk-scaleway")
