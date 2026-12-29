"""Bind local-stack-context.feature using real recipes and recording fake clients."""

import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parent.parent
MUTATIONS = {"chart-install": "upgrade", "chart-uninstall": "uninstall", "stack-up": "deploy", "stack-down": "purge"}
CLUSTER_COMMANDS = (*MUTATIONS, "stack-status", "sim-status")
GUARDED = (*CLUSTER_COMMANDS, "build-minikube")
CASES = []


class LocalStackContext(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="aster-context-test-")
        self.addCleanup(self.temporary.cleanup)
        self.directory = Path(self.temporary.name)
        self.bin = self.directory / "bin"
        self.bin.mkdir(mode=0o700)
        self.state = self.directory / "context"
        self.trace = self.directory / "trace.jsonl"
        self.just = shutil.which("just")
        bash = shutil.which("bash")
        if not self.just or not bash:
            raise RuntimeError("local stack context checks require declared just and bash")
        self.just = str(Path(self.just).resolve())
        bash = str(Path(bash).resolve())
        (self.directory / "justfile").write_bytes((ROOT / "justfile").read_bytes())
        for name in ("sh", "bash"):
            (self.bin / name).symlink_to(bash)
        wrapper = self.bin / "just"
        wrapper.write_text(f'#!{bash}\nexec "{self.just}" --no-dotenv --justfile "$ASTER_TEST_JUSTFILE" "$@"\n')
        wrapper.chmod(0o700)
        # No native client appears in PATH, and each stub never forwards execution.
        recorder = f'''#!{sys.executable} -S
import json, os, sys
from pathlib import Path
name, args = Path(sys.argv[0]).name, sys.argv[1:]
state = Path(os.environ["ASTER_TEST_STATE"])
with Path(os.environ["ASTER_TEST_TRACE"]).open("a") as out:
    out.write(json.dumps({{"tool": name, "args": args, "ambient": state.read_text()}}) + "\\n")
mode = os.environ["ASTER_TEST_MODE"]
if name == "kubectl" and args == ["config", "current-context"]:
    if mode == "query-error":
        raise SystemExit(31)
    print(state.read_text())
    if mode == "flip":
        state.write_text("fixture-other")
elif name == "kubectl" and args[:2] == ["config", "use-context"]:
    state.write_text(args[2])
elif (name, args[0]) in (("devspace", "deploy"), ("devspace", "purge"), ("helm", "upgrade"), ("helm", "uninstall")):
    if mode == "client-error":
        raise SystemExit(37)
    if mode == "missing-release" and name == "helm":
        raise SystemExit(0 if "--ignore-not-found" in args else 44)
'''
        for name in ("kubectl", "helm", "devspace", "minikube", "docker"):
            executable = self.bin / name
            executable.write_text(recorder)
            executable.chmod(0o700)

    def run_recipe(self, recipe, current="aster", selected=None, mode="stable", profile=None):
        self.state.write_text(current)
        self.trace.write_text("")
        env = {
            "PATH": str(self.bin), "CONTAINER_ENGINE": "docker",
            "ASTER_MINIKUBE_PROFILE": "fixture-profile",
            "ASTER_TEST_STATE": str(self.state), "ASTER_TEST_TRACE": str(self.trace),
            "ASTER_TEST_MODE": mode, "ASTER_TEST_JUSTFILE": str(self.directory / "justfile"),
        }
        if selected is not None:
            env["ASTER_KUBE_CONTEXT"] = selected
        command = [self.just, "--no-dotenv", "--justfile", env["ASTER_TEST_JUSTFILE"], recipe]
        if profile is not None:
            command.append(profile)
        result = subprocess.run(command, cwd=self.directory, env=env, capture_output=True, timeout=10)
        entries = [json.loads(line) for line in self.trace.read_text().splitlines()]
        CASES.append((recipe, mode, result.returncode))
        operations = [entry for entry in entries if entry["args"] != ["config", "current-context"]]
        return result, operations

    def assert_bound(self, operations, context, profile="local"):
        # Helm repo/dependency/lint commands never contact the cluster.
        offline_helm = (["repo"], ["dependency"], ["lint"], ["package"], ["template"])
        clients = [
            entry
            for entry in operations
            if entry["tool"] == "devspace"
            or (entry["tool"] == "kubectl" and entry["args"][:2] != ["config", "use-context"])
            or (entry["tool"] == "helm" and entry["args"][:1] not in offline_helm)
        ]
        self.assertTrue(clients, "positive control must dispatch a cluster client")
        for entry in clients:
            args = entry["args"]
            option = "--context" if entry["tool"] == "kubectl" else "--kube-context"
            self.assertEqual(args.count(option), 1, f'{entry["tool"]} must receive an explicit context')
            self.assertEqual(args[args.index(option) + 1], context)
            if entry["tool"] == "devspace":
                self.assertEqual(args[args.index("--profile") + 1], profile)

    def test_local_context_refusal(self):
        for recipe in GUARDED:
            for current, mode in (("fixture-other", "stable"), ("", "stable"), ("aster", "query-error")):
                with self.subTest(recipe=recipe, current=current, mode=mode):
                    result, operations = self.run_recipe(recipe, current=current, mode=mode)
                    self.assertNotEqual(result.returncode, 0, "unsafe or unavailable context must fail")
                    self.assertEqual(operations, [], "context refusal must precede all operations")

        for recipe in GUARDED:
            with self.subTest(recipe=recipe):
                result, operations = self.run_recipe(recipe, current="", selected="")
                self.assertNotEqual(result.returncode, 0, "empty context must never fall back to ambient state")
                self.assertEqual(operations, [])

    def test_local_context_binding(self):
        for recipe in CLUSTER_COMMANDS:
            for selected, mode in (
                (None, "stable"),
                ("fixture alternate context", "stable"),
                ("fixture alternate context", "flip"),
                ("fixture's context $(printf unsafe > canary)", "stable"),
            ):
                with self.subTest(recipe=recipe, selected=selected, mode=mode):
                    context = selected or "aster"
                    profile = "apps" if selected and recipe in ("stack-up", "stack-down") else None
                    result, operations = self.run_recipe(
                        recipe, current=context, selected=selected, mode=mode, profile=profile
                    )
                    self.assertFalse((self.directory / "canary").exists(), "context must remain one inert argument")
                    self.assertEqual(result.returncode, 0, result.stderr.decode())
                    if mode == "flip":
                        self.assertTrue(all(entry["ambient"] == "fixture-other" for entry in operations))
                    self.assert_bound(operations, context, profile or "local")

    def test_local_client_failures(self):
        for recipe, action in MUTATIONS.items():
            with self.subTest(recipe=recipe):
                result, operations = self.run_recipe(recipe, mode="client-error")
                self.assertEqual(operations[-1]["args"][0], action, "must reach the failing client")
                self.assertNotEqual(result.returncode, 0, "native client failure must propagate")

        result, operations = self.run_recipe("chart-uninstall", mode="missing-release")
        self.assertEqual(result.returncode, 0, result.stderr.decode())
        self.assertEqual(operations[-1]["args"][0], "uninstall")
        self.assertIn("--ignore-not-found", operations[-1]["args"])

    def test_local_bootstrap_target(self):
        result, operations = self.run_recipe("stack-bootstrap", current="fixture-other", selected="fixture-selected", profile="apps")
        self.assertEqual(result.returncode, 0, result.stderr.decode())
        self.assert_bound(operations, "fixture-selected", "apps")
        commands = [(op["tool"], op["args"][0]) for op in operations]
        self.assertEqual(commands[0], ("minikube", "status"))
        self.assertEqual(operations[0]["args"], ["status", "--profile=fixture-profile"])
        self.assertNotIn(("minikube", "start"), commands)
        switch = commands.index(("kubectl", "config"))
        self.assertEqual(operations[switch]["args"], ["config", "use-context", "fixture-selected"])
        load = commands.index(("docker", "exec"))
        self.assertEqual(operations[load]["args"][1:3], ["-i", "fixture-profile"])
        self.assertIn("images import", operations[load]["args"][-1])
        deploy = commands.index(("devspace", "deploy"))
        self.assertLess(switch, load)
        self.assertLess(load, deploy)
        self.assertTrue(
            any(op["tool"] == "kubectl" and "pods" in op["args"] for op in operations[deploy + 1:]),
            "bootstrap must check pod status",
        )


if __name__ == "__main__":
    suite = unittest.defaultTestLoader.loadTestsFromTestCase(LocalStackContext)
    names = [case.id().split(".")[-1].removeprefix("test_") for case in suite]
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    if not result.wasSuccessful() or result.skipped or not names:
        raise SystemExit(1)
    for name in names:
        print("TOOLING_PASS", name)
    print(f"LOCAL_STACK_CONTEXT_OK: {len(CASES)} recipe cases")
