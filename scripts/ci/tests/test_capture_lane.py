"""Focused tests for CI evidence capture."""

import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().parents[1] / "capture_lane.py"


class CaptureLaneTest(unittest.TestCase):
    def test_failed_command_preserves_status_without_arguments_or_output(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "evidence.json"
            command = [sys.executable, "-c", "print('2 passed; 1 failed'); exit(3)", "private-argument"]
            result = subprocess.run(
                [sys.executable, str(SCRIPT), "--lane", "test", "--output", str(output), "--", *command],
                capture_output=True,
            )
            self.assertEqual(result.returncode, 3)
            evidence = json.loads(output.read_text())
            self.assertEqual(evidence["exit_code"], 3)
            self.assertEqual(evidence["test_counts"], {"passed": 2, "failed": 1, "ignored": 0})
            self.assertEqual(evidence["output_sha256"], hashlib.sha256(result.stdout).hexdigest())
            self.assertNotIn("private-argument", output.read_text())
            self.assertNotIn("2 passed", output.read_text())

    def test_missing_command_is_recorded_as_failure(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "evidence.json"
            result = subprocess.run(
                [sys.executable, str(SCRIPT), "--lane", "fixture", "--output", str(output),
                 "--", str(Path(directory) / "missing-executable")],
                capture_output=True,
            )
            self.assertEqual(result.returncode, 127)
            self.assertEqual(json.loads(output.read_text())["exit_code"], 127)
