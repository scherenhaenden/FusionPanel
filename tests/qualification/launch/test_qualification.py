import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[3]
spec = importlib.util.spec_from_file_location('qualify', ROOT / 'scripts/qualification-v2/qualify.py')
qualify = importlib.util.module_from_spec(spec)
spec.loader.exec_module(qualify)


class QualificationTests(unittest.TestCase):
    def test_live_gate_is_blocked(self):
        with tempfile.TemporaryDirectory() as directory:
            self.assertEqual(qualify.run_gate('database_failover', Path(directory), {})['status'], 'blocked')

    def test_missing_tool_is_blocked(self):
        with tempfile.TemporaryDirectory() as directory, patch.object(qualify.shutil, 'which', return_value=None):
            self.assertEqual(qualify.run_gate('workspace', Path(directory), {})['status'], 'blocked')

    def test_live_gates_require_fixtures(self):
        self.assertIsNone(qualify.GATES['chaos_disk_full'][0])
        self.assertIsNone(qualify.GATES['signed_artifacts'][0])
