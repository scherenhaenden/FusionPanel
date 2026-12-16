import importlib.util
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
spec = importlib.util.spec_from_file_location(
    "verify_chaos", ROOT / "scripts/qualification-v2/verify-chaos-evidence.py")
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


class EvidenceTests(unittest.TestCase):
    def report(self):
        return {"commit": "a" * 40, "scope": module.SCOPE,
                "image_id": "sha256:" + "b" * 64,
                "gates": {gate: {"status": "pass"} for gate in module.REQUIRED}}

    def test_exact_commit_and_all_gates_required(self):
        self.assertTrue(module.validate(self.report(), "a" * 40))
        with self.assertRaises(ValueError):
            module.validate(self.report(), "c" * 40)
        report = self.report()
        report["gates"]["database_failover"]["status"] = "blocked"
        with self.assertRaises(ValueError):
            module.validate(report, "a" * 40)

    def test_scope_and_image_identity_required(self):
        report = self.report()
        report["scope"] = "product automatic failover"
        with self.assertRaises(ValueError):
            module.validate(report, "a" * 40)
        report = self.report()
        report["image_id"] = "postgres:16"
        with self.assertRaises(ValueError):
            module.validate(report, "a" * 40)


if __name__ == "__main__":
    unittest.main()
