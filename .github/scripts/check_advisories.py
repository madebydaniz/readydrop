"""Only the reviewed transitive maintenance notices may pass the PR gate."""
from datetime import date, datetime, timezone
import json
import subprocess
import sys

# Keep in sync with docs/development/dependencies.md.
REVIEW = date(2027, 1, 20)
UPSTREAM = {
    ("RUSTSEC-2026-0192", "ttf-parser", "0.25.1"),
    ("RUSTSEC-2026-0371", "zbus_names", "4.3.5"),
    ("RUSTSEC-2026-0370", "zvariant", "5.15.1"),
    ("RUSTSEC-2026-0372", "zvariant_derive", "5.15.1"),
}


def evaluate(raw, exit_code, today):
    reports = [json.loads(line) for line in raw.splitlines()]
    if not reports or reports[-1]["type"] != "summary":
        raise ValueError("incomplete cargo-deny output")
    counts = reports[-1]["fields"]["advisories"]
    seen = set()
    rejected = []
    for entry in reports[:-1]:
        fields = entry["fields"]
        if entry["type"] == "log" and fields["level"].lower() in ("warn", "info", "debug", "trace"):
            continue
        if entry["type"] != "diagnostic" or fields["code"] != "unmaintained":
            rejected.append(fields.get("message",entry["type"]))
            continue
        advisory = fields["advisory"]
        graph, = fields["graphs"]
        crate = graph["Krate"]
        key = (advisory["id"], crate["name"], crate["version"])
        if (key not in UPSTREAM or key in seen or today >= REVIEW
                or advisory["informational"] != "unmaintained"
                or advisory["package"] != crate["name"] or not graph["parents"]
                or fields["severity"] != "error"):
            raise ValueError(f"unreviewed or expired finding {key}")
        seen.add(key)
    if rejected:
        raise ValueError(f"{sorted(seen)} maintenance only. REQUIRES ACTION {rejected}")
    if (counts["errors"] != len(seen) or counts["warnings"]
            or exit_code != int(bool(seen))):
        raise ValueError("scan summary and status disagree")
    return seen


if __name__ == "__main__":
    result = subprocess.run(["cargo", "deny", "--format", "json", "--locked",
                             "check", "advisories"], stderr=subprocess.PIPE)
    sys.stderr.buffer.write(result.stderr)
    print("Raw cargo-deny exit", result.returncode, flush=True)
    for notice in sorted(evaluate(result.stderr, result.returncode, datetime.now(timezone.utc).date())):
        print("ACCEPTED FOR DEVELOP — UPSTREAM DEPENDENCY", *notice, "review", REVIEW)
