"""Bind getting-started.feature using the real recipe and stubbed phases."""

from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parent.parent
PHASES = ["stack-bootstrap sim", "sim-setup", "sim-e2e"]


class GettingStarted(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="aster-getting-started-test-")
        self.addCleanup(self.temporary.cleanup)
        self.directory = Path(self.temporary.name)
        self.bin = self.directory / "bin"
        self.bin.mkdir(mode=0o700)
        self.trace = self.directory / "trace.txt"
        self.just = shutil.which("just")
        bash = shutil.which("bash")
        if not self.just or not bash:
            raise RuntimeError("getting-started checks require declared just and bash")
        self.just = str(Path(self.just).resolve())
        (self.directory / "justfile").write_bytes((ROOT / "justfile").read_bytes())
        for name in ("sh", "bash"):
            (self.bin / name).symlink_to(Path(bash).resolve())
        stub = self.bin / "just"
        stub.write_text(
            f'''#!{sys.executable} -S
import os, pathlib, sys
args = sys.argv[1:]
command = " ".join(args)
with pathlib.Path(os.environ["ASTER_TEST_TRACE"]).open("a") as out:
    out.write(command + "\\n")
if command == os.environ.get("ASTER_TEST_FAIL_PHASE", ""):
    raise SystemExit(37)
'''
        )
        stub.chmod(0o700)

    def run_recipe(self, fail_phase=""):
        self.trace.write_text("")
        env = {
            "PATH": str(self.bin),
            "ASTER_TEST_TRACE": str(self.trace),
            "ASTER_TEST_FAIL_PHASE": fail_phase,
        }
        result = subprocess.run(
            [
                self.just,
                "--no-dotenv",
                "--justfile",
                str(self.directory / "justfile"),
                "getting-started",
            ],
            cwd=self.directory,
            env=env,
            capture_output=True,
            timeout=10,
        )
        calls = self.trace.read_text().splitlines()
        return result, calls

    def test_getting_started_order(self):
        result, calls = self.run_recipe()
        self.assertEqual(result.returncode, 0, result.stderr.decode())
        self.assertEqual(calls, PHASES)
        self.assertEqual(calls[-1], "sim-e2e", "the browser gate must be required")

    def test_getting_started_failure(self):
        for fail_phase in PHASES:
            with self.subTest(fail_phase=fail_phase):
                result, calls = self.run_recipe(fail_phase)
                self.assertNotEqual(result.returncode, 0, "failed phase must fail the recipe")
                index = PHASES.index(fail_phase)
                self.assertEqual(calls, PHASES[: index + 1])


if __name__ == "__main__":
    suite = unittest.defaultTestLoader.loadTestsFromTestCase(GettingStarted)
    names = [case.id().split(".")[-1].removeprefix("test_") for case in suite]
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    if not result.wasSuccessful() or result.skipped or not names:
        raise SystemExit(1)
    for name in names:
        print("TOOLING_PASS", name)
    print(f"GETTING_STARTED_OK: {len(PHASES) + 1} recipe cases")
