from datetime import date
import json
import unittest

from check_advisories import REVIEW, evaluate


class IntegrationPolicy(unittest.TestCase):
    def test_exact_maintenance_only(self):
        day = date(2026, 12, 27)
        key = ("RUSTSEC-2026-0192", "ttf-parser", "0.25.1")
        diagnostic = {"type": "diagnostic", "fields": {
            "code": "unmaintained", "severity": "error",
            "advisory": {"id": key[0], "package": key[1], "informational": "unmaintained"},
            "graphs": [{"Krate": {"name": key[1], "version": key[2]}, "parents": [{}]}],
        }}
        summary = {"type": "summary", "fields": {"advisories": {"errors": 1, "warnings": 0}}}
        scan = json.dumps(diagnostic) + "\n" + json.dumps(summary)
        self.assertEqual(evaluate(scan, 1, day), {key})
        for raw in ("", json.dumps(diagnostic), scan + "\n" + scan,
                    scan.replace(key[0], "RUSTSEC-2026-9999"), scan.replace(key[2], "0.25.2"),
                    scan.replace("unmaintained", "vulnerability", 1),
                    scan.replace("unmaintained", "unsound")):
            with self.assertRaises(ValueError):
                evaluate(raw, 1, day)
        for status, when in ((0, day), (2, day), (1, REVIEW)):
            with self.assertRaises(ValueError):
                evaluate(scan, status, when)
        self.assertFalse(evaluate(json.dumps(summary).replace('"errors": 1', '"errors": 0'), 0, day))


if __name__ == "__main__":
    unittest.main()
