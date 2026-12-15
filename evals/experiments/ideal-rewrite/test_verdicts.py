import contextlib
import io
import json
import tempfile
import unittest
from pathlib import Path

import verdicts


def entry(verdict: str) -> dict:
    answer = {"verdict": verdict, "coverage": "complete", "diagnostics": []}
    return {"questions": {"Safe": {"answers": {"reference": answer}}}}


class CompareTest(unittest.TestCase):
    def compare(self, before: dict, after: dict, mapping=None) -> tuple[int, str]:
        with tempfile.TemporaryDirectory() as directory:
            old, new = Path(directory, "before.json"), Path(directory, "after.json")
            old.write_text(json.dumps(before))
            new.write_text(json.dumps(after))
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                status = verdicts.compare(old, new, mapping or {})
        return status, output.getvalue()

    def test_identical_records_pass(self):
        status, output = self.compare({"a.ideal": entry("holds")}, {"a.ideal": entry("holds")})
        self.assertEqual(status, 0)
        self.assertIn("1 models compared, 0 differences, 0 not in BEFORE", output)

    def test_a_changed_verdict_fails(self):
        status, output = self.compare({"a.ideal": entry("holds")}, {"a.ideal": entry("violated")})
        self.assertEqual(status, 1)
        self.assertIn("differs: a.ideal Safe", output)

    def test_a_model_missing_after_fails(self):
        status, output = self.compare({"a.ideal": entry("holds")}, {})
        self.assertEqual(status, 1)
        self.assertIn("missing: a.ideal", output)

    def test_a_model_only_after_is_listed_and_not_counted_as_compared(self):
        status, output = self.compare(
            {"a.ideal": entry("holds")},
            {"a.ideal": entry("holds"), "b.ideal": entry("holds")},
        )
        self.assertEqual(status, 1)
        self.assertIn("not in BEFORE: b.ideal", output)
        self.assertIn("1 models compared, 0 differences, 1 not in BEFORE", output)

    def test_a_mapped_target_is_not_reported_as_new(self):
        status, output = self.compare(
            {"old.ideal": entry("holds")}, {"new.ideal": entry("holds")}, {"old.ideal": "new.ideal"}
        )
        self.assertEqual(status, 0)
        self.assertNotIn("not in BEFORE: ", output)


if __name__ == "__main__":
    unittest.main()
