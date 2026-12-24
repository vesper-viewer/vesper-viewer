# SPDX-License-Identifier: MPL-2.0

import json
import os
import shutil
import signal
import socket
import subprocess
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import patch


SCRIPTS = Path(__file__).resolve().parents[1]


class Walkthrough(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.work = Path(folder.name)
        self.out = self.work / "private evidence"
        self.bin = self.work / "bin"
        self.bin.mkdir()
        self.context = self.work / "engine/tools/opensim"
        self.context.mkdir(parents=True)
        for name in ("Estate.ini", "Region.ini", "offline.py"):
            fixture = self.context / name
            fixture.write_text(name)
            fixture.chmod(0o600)
        scripts = self.work / "scripts"
        scripts.mkdir()
        for file in ("walkthrough", "walkthrough.py", "verification.py", "test-local-chat",
                     "test-login-identity"):
            shutil.copy2(SCRIPTS / file, scripts)
        shutil.copy2(SCRIPTS.parent / "rust-toolchain.toml", self.work)
        (scripts / "challenge.py").write_text("""
def walkthrough(device, directory, password, run_ui, *rest):
    for test, bundle in [("testWrongCertificate", "Certificate"), ("testChallenge", "Challenge")]:
        run_ui(device, directory, "VerificationTests/" + test, bundle, "COVE_MFA_PASSWORD", password)
""")
        fake = self.work / "fake"
        shutil.copy2(SCRIPTS / "tests/fake_tool.py", fake)
        fake.chmod(0o700)
        for name in "git rustup cargo xcrun xcodebuild docker sips openssl peer helper codesign tar".split():
            (self.bin / name).symlink_to(fake)
        (scripts / "check-device-login").symlink_to(fake)

    def drive(self, scenario="", mode="full", interrupt=None, cleanup="confirmed"):
        path = str(self.bin) + os.pathsep + os.environ["PATH"]
        env = dict(os.environ, FIXTURE=str(self.work), VESPER_REVISION="snapshot", VESPER_OWNER="tester",
                   VESPER_RESULTS=str(self.out), MAC_VERIFY_CLEANUP_FILE=str(self.work / "host.json"),
                   SCENARIO=scenario, PATH=path, FIXTURE_PATH=path)
        env["TMPDIR"] = env["FIXTURE_TMPDIR"] = tempfile.gettempdir()
        with subprocess.Popen(["scripts/walkthrough", mode], cwd=self.work, env=env,
                              stdout=subprocess.PIPE, start_new_session=True) as process:
            if interrupt:
                deadline = time.monotonic() + 30
                while not (self.work / "ready").exists() and process.poll() is None:
                    if time.monotonic() > deadline:
                        os.killpg(process.pid, signal.SIGTERM)
                        self.fail("Fixture did not become ready")
                    time.sleep(0.02)
                if process.poll() is None:
                    os.killpg(process.pid, interrupt)
            process.communicate(timeout=40)
        self.log = (self.out / "walkthrough.log").read_text()
        self.calls = (self.work / "calls").read_text()
        self.status = json.loads((self.out / "status.json").read_text())
        record = json.loads((self.out / "cleanup.json").read_text())
        if scenario in ("host-loss", "final-loss"):
            self.assertEqual("pending", json.loads((self.work / "pending.json").read_text())["cleanup"])
        else:
            self.assertEqual(record, json.loads((self.work / "host.json").read_text()))
        self.assertEqual(record["cleanup"], cleanup, self.log)
        self.assertEqual(self.status["cleanup"], cleanup)
        self.assertEqual(self.status["exit_code"], process.returncode)
        self.assertEqual(self.status["owner"], "tester")
        self.assertEqual(self.status["revision"], "snapshot")
        self.assertEqual(self.out.stat().st_mode & 0o777, 0o700)
        self.assertEqual((self.out / "status.json").stat().st_mode & 0o777, 0o600)
        self.resources = record["resources"]
        for item in ["region", "peer", "helper", "recording", "private evidence/scratch"]:
            self.assertFalse((self.work / item).exists(), item)
        if cleanup == "confirmed":
            self.assertFalse((self.work / "simulator").exists())
        if interrupt:
            self.assertEqual(process.returncode, 128 + interrupt, self.log)
            self.assertEqual(self.status["status"], "canceled")
        return process.returncode

    def test_full(self):
        with patch.dict(os.environ, VESPER_DEVICE_TYPE="com.apple.CoreSimulator.SimDeviceType.iPhone-16"):
            self.assertEqual(self.drive("alternate"), 0, self.log)
        self.assertEqual(self.status["status"], "passed")
        for fixture in self.context.iterdir():
            self.assertEqual(fixture.stat().st_mode & 0o777, 0o600)
        self.assertEqual(len([r for r in self.resources if r["type"] == "compose-project"]), 2)
        self.assertEqual(len(list(self.out.glob("*.xcresult"))), 4)
        self.assertEqual(len(list(self.out.glob("*/photo.png"))), 4)
        for configuration in ("Debug", "Release"):
            for name, value in (("sign-in", "ignored"), ("sample", "populated"),
                                ("local", "1"), ("https", "https")):
                self.assertIn(value, (self.out / f"{configuration}-{name}.png").read_text())
        self.assertFalse((self.work / ".cargo").exists())

    def test_reduced_proof(self):
        self.assertNotEqual(self.drive("reduced"), 0)
        self.assertNotIn("simctl install", self.calls)
        self.assertIn("Cove.xcresult has missing, failed or skipped tests", self.log)

    def test_interrupt_during_proof(self):
        self.drive("proof", interrupt=signal.SIGINT)
        self.assertNotIn("simctl install", self.calls)
        self.assertTrue((self.out / "Proof.mp4").exists())
        self.assertTrue((self.out / "screens/photo.png").exists())

    def test_hangup_during_creation(self):
        self.drive("create", interrupt=signal.SIGHUP)
        self.assertIn("simctl delete owned", self.calls)
        self.assertNotIn("bootstatus", self.calls)

    def test_final_record_failure(self):
        self.assertNotEqual(self.drive("final-loss", mode="offline", cleanup="failed"), 0)
        self.assertEqual(self.status["status"], "failed")

    def test_host_loss_during_creation(self):
        self.drive("host-loss", interrupt=signal.SIGHUP, cleanup="failed")
        self.assertFalse((self.work / "simulator").exists())
        self.assertIn("simctl delete owned", self.calls)

    def test_terminate_during_local_chat(self):
        self.drive("local", interrupt=signal.SIGTERM)
        self.assertNotIn("testWrongCertificate", self.calls)
        self.assertTrue((self.out / "local/photo.png").exists())

    def test_proof_failure(self):
        self.assertEqual(self.drive("failure"), 65)
        self.assertTrue((self.out / "screens/photo.png").exists())
        self.assertNotIn("simctl install", self.calls)

    def test_cleanup_failure(self):
        self.assertNotEqual(self.drive("leak", cleanup="failed"), 0)
        self.assertTrue((self.work / "simulator").exists())
        self.assertFalse((self.work / ".cargo").exists())

    def test_skip_stops_next_suite(self):
        self.assertNotEqual(self.drive("skip-Certificate"), 0)
        self.assertIn("testWrongCertificate", self.calls, self.log)
        self.assertNotIn("testChallenge", self.calls)
        self.assertTrue((self.out / "Certificate/photo.png").exists())

    def test_missing_target(self):
        self.assertNotEqual(self.drive("missing"), 0)
        self.assertNotIn("simctl create", self.calls)

    def test_busy_port(self):
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as listener:
            listener.bind(("127.0.0.1", 9000))
            self.assertNotEqual(self.drive(), 0)
            self.assertNotIn("simctl create", self.calls)

    def test_existing_config(self):
        config = self.work / ".cargo/config.toml"
        config.parent.mkdir()
        config.write_text("mine")
        self.assertNotEqual(self.drive(mode="offline"), 0)
        self.assertEqual(config.read_text(), "mine")

    def test_device(self):
        self.assertEqual(self.drive(mode="device"), 0, self.log)
        self.assertEqual(self.calls.count("check-device-login"), 2)
        self.assertNotIn("simctl", self.calls)

    def test_offline(self):
        self.assertEqual(self.drive(mode="offline"), 0, self.log)
        self.assertLess(self.calls.index("swiftc -swift-version"), self.calls.index("cargo test"))
        self.assertNotIn("simctl", self.calls)
