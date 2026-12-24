# SPDX-License-Identifier: MPL-2.0

import json
import os
import secrets
import shlex
import signal
import subprocess
import time
import traceback
from contextlib import suppress
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import Callable, Literal, Optional


def write_json(path, value):
    temporary = path.with_name(f".{path.name}-{secrets.token_hex(8)}")
    try:
        with temporary.open("x") as file:
            json.dump(value, file, indent=2)
            file.write("\n")
        temporary.replace(path)
    finally:
        temporary.unlink(missing_ok=True)


def check_tests(bundle, output, minimum=1):
    summary = json.loads(output("xcrun", "xcresulttool", "get", "test-results", "summary",
                                "--path", bundle))
    write_json(bundle.with_suffix(".json"), summary)
    if (summary["result"] != "Passed" or summary["failedTests"] or summary["skippedTests"]
            or summary["passedTests"] < minimum or summary["passedTests"] != summary["totalTestCount"]):
        raise RuntimeError(f"{bundle.name} has missing, failed or skipped tests")


@dataclass(frozen=True)
class Resource:
    type: Literal["simulator-name", "simulator", "compose-project", "port",
                  "recorder", "recorder-pid", "path"]
    id: str


def wait_for_group(pid):
    with suppress(ProcessLookupError):
        while True:
            os.killpg(pid, 0)
            time.sleep(0.05)


class Canceled(Exception):
    pass


class Run:
    def __init__(self, mode, directory, owner, revision):
        self.directory = directory
        self.status = dict(mode=mode, owner=owner, revision=revision, status="running",
                           exit_code=None, cleanup="pending", phase="setup")
        self.resources: list[Resource] = []
        self.actions: list[Callable] = []
        self.interrupted = None
        self.active: Optional[subprocess.Popen] = None
        self.records = [directory / "cleanup.json"]
        if os.getenv("MAC_VERIFY_CLEANUP_FILE"):
            self.records.append(Path(os.environ["MAC_VERIFY_CLEANUP_FILE"]))

    def cancel(self, number, frame):
        if not self.interrupted:
            self.interrupted = number
            if self.active is not None:
                with suppress(ProcessLookupError):
                    os.killpg(self.active.pid, signal.SIGINT)

    def checkpoint(self):
        if self.interrupted:
            raise Canceled

    def phase(self, name):
        self.status["phase"] = name
        print(f"[{name}]")
        write_json(self.directory / "status.json", self.status)

    def cleanup_record(self):
        return dict(version=1, cleanup=self.status["cleanup"],
                    resources=[asdict(item) for item in self.resources])

    def register(self, *resources):
        self.resources.extend(resources)
        record = self.cleanup_record()
        for path in self.records:
            write_json(path, record)

    def command(self, *args, capture=False, cleanup=False, check=True, **kwargs):
        print("+", shlex.join(map(str, args)))
        if not cleanup:
            self.checkpoint()
        with subprocess.Popen(args, stdout=subprocess.PIPE if capture else None, text=True,
                              preexec_fn=os.setpgrp, **kwargs) as process:
            if not cleanup:
                self.active = process
                if self.interrupted:
                    with suppress(ProcessLookupError):
                        os.killpg(process.pid, signal.SIGINT)
            try:
                stdout, _ = process.communicate()
            finally:
                self.active = None
            if self.interrupted and not cleanup:
                wait_for_group(process.pid)
            print(f"exit {process.returncode}")
            if not cleanup:
                self.checkpoint()
            if check and process.returncode:
                raise subprocess.CalledProcessError(process.returncode, args)
            return subprocess.CompletedProcess(args, process.returncode, stdout)

    def output(self, *args, **kwargs):
        return self.command(*args, capture=True, **kwargs).stdout.strip()

    def execute(self, work):
        for number in (signal.SIGHUP, signal.SIGINT, signal.SIGTERM):
            signal.signal(number, self.cancel)
        code = 0
        try:
            self.phase("setup")
            self.register()
            work(self)
        except Canceled:
            print("Interrupted")
        except Exception as error:
            traceback.print_exc()
            code = error.returncode if isinstance(error, subprocess.CalledProcessError) else 1
            if code < 0:
                code = 128 - code
        finally:
            clean = True
            for action in [lambda: self.phase("cleanup"), *reversed(self.actions)]:
                try:
                    action()
                except Exception:
                    traceback.print_exc()
                    clean = False
            self.status["cleanup"] = "confirmed" if clean else "failed"
            try:
                self.register()
            except OSError:
                traceback.print_exc()
                self.status["cleanup"] = "failed"
                with suppress(OSError):
                    write_json(self.directory / "cleanup.json", self.cleanup_record())
                clean = False
            code = code or int(not clean)
            state = "failed" if code else "passed"
            if self.interrupted:
                code = 128 + self.interrupted
                state = "canceled"
            self.status.update(status=state, exit_code=code)
            write_json(self.directory / "status.json", self.status)
        return code


def compose_args(context, project, friends, pictures, simulator):
    files = ["compose.yaml"]
    if friends:
        files.append("compose.friends.yaml")
    if pictures:
        files.append("compose.pictures.yaml")
    if simulator:
        files.append("compose.mac.yaml")
    args = ["docker", "compose", "-p", project]
    for name in files:
        args.extend(["-f", context / name])
    return args
