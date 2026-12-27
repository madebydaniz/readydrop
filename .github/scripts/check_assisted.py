"""Run the required GPUI review in a fresh directory, including its export."""
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

CASE = "flow::ui::redaction::tests::mixed_scan_requires_a_whole_page_preview"
STAGES = [(s, p) for p in (6, 7) for s in ("analysis", "plain", "regex")] + [
    ("zoom", 7), ("fit", 7), ("manual", 6), ("conflict", 7),
    ("assisted", 7), ("return", 6), ("edited", 7), ("approved", 7),
]


def verify(log, pdf):
    ids = re.findall(r"^test (\S+) \.\.\.", log, re.M)
    totals = re.findall(r"^test result: (.+?) measured;", log, re.M)
    if ids != [CASE] or totals != ["ok. 1 passed; 0 failed; 0 ignored; 0"]:
        raise ValueError("required GPUI test did not run exactly once")
    states = [json.loads(row) for row in re.findall("SNAP (.*)", log)]
    if [(s["stage"], s["page"]) for s in states] != STAGES:
        raise ValueError("missing or duplicate review step")
    if not states[-1]["can_apply"] or not pdf.read_bytes().startswith(b"%PDF-"):
        raise ValueError("missing final approval or exported PDF")


if __name__ == "__main__":
    if os.getenv("RD_OCR_TEST") != "1":
        raise SystemExit("RD_OCR_TEST=1 with installed OCR runtime required")
    with tempfile.TemporaryDirectory() as root:
        cmd = ["cargo", "test", "--locked", "--lib", "--", "--ignored", "--exact",
               CASE, "--nocapture", "--test-threads=1"]
        result = subprocess.run(cmd, env=dict(os.environ, RD_REVIEW=root),
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                encoding="utf-8")
        if result.returncode:
            print(result.stdout.encode("ascii", "backslashreplace").decode())
            result.check_returncode()
        verify(result.stdout, Path(root) / "assisted.pdf")
        print(CASE, "passed with complete review and fresh PDF")
