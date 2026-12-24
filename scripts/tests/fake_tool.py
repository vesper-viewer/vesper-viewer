#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0

import json
import os
import plistlib
import signal
import subprocess
import sys
import time
from pathlib import Path


tool, *args = sys.argv
tool = Path(tool).name
work = Path(os.environ["FIXTURE"])
out = Path(os.environ["VESPER_RESULTS"])
scenario = os.environ["SCENARIO"]
simulator = work / "simulator"
project = work / "region"
assert os.environ["PATH"] == os.environ["FIXTURE_PATH"]
with (work / "calls").open("a") as log:
    print(tool, *args, file=log)


def option(key):
    return args[args.index(key) + 1]


def registered(kind, identifier):
    path = work / "host.json"
    if scenario == "host-loss" and path.is_dir():
        path = out / "cleanup.json"
    record = json.loads(path.read_text())
    assert record["cleanup"] == "pending"
    assert {"type": kind, "id": str(identifier)} in record["resources"]


def lose_host():
    (work / "host.json").rename(work / "pending.json")
    (work / "host.json").mkdir()


def pause():
    (work / "ready").touch()
    signal.pause()


if tool == "rustup":
    assert os.environ["RUSTUP_AUTO_INSTALL"] == "0"
    assert os.environ["RUSTUP_TOOLCHAIN"] == "1.100.1"
    if args == ["toolchain", "list"]:
        print("1.100.1-aarch64-apple-darwin (default)")
    elif args[:3] == ["target", "list", "--installed"]:
        print("aarch64-apple-darwin\naarch64-apple-ios")
        if scenario != "missing":
            print("aarch64-apple-ios-sim")
    else:
        assert args[0] == "which"
elif tool == "cargo":
    assert os.environ["CARGO_BUILD_JOBS"] == "2"
    if args[0] == "metadata":
        print(json.dumps({"packages": [{"name": "vesper-engine",
                                        "manifest_path": str(work / "engine/crates/engine/Cargo.toml")}]}))
    elif "--bin" in args:
        print(json.dumps({"executable": str(work / "bin/peer")}))
    elif args[0] == "test":
        assert "--test-threads=1" in args
        if scenario == "final-loss":
            lose_host()
elif tool == "xcrun" and args[0] == "simctl":
    if args[1] == "list":
        devices = [{"name": "Other", "udid": "unrelated", "state": "Shutdown"}]
        if simulator.exists():
            devices.append({"name": simulator.read_text(), "udid": "owned", "state": "Booted"})
        print(json.dumps({"devices": {"iOS": devices}}))
    elif args[1] == "create":
        registered("simulator-name", args[2])
        if scenario == "alternate":
            assert args[3] == "com.apple.CoreSimulator.SimDeviceType.iPhone-16"
        simulator.write_text(args[2])
        if scenario == "host-loss":
            lose_host()
        if scenario in ("create", "host-loss"):
            pause()
        print("owned")
    else:
        assert "owned" in args and "unrelated" not in args
        registered("simulator", "owned")
        if args[1] == "delete":
            if scenario == "leak":
                sys.exit(1)
            simulator.unlink()
        elif "recordVideo" in args:
            registered("recorder", args[-1])
            signal.signal(signal.SIGINT, lambda *_: sys.exit(0))
            Path(args[-1]).write_text("recording")
            (work / "recording").write_text(str(os.getpid()))
            try:
                signal.pause()
            finally:
                (work / "recording").unlink()
        elif args[1] == "launch":
            values = {k: v for k, v in os.environ.items() if k.startswith("SIMCTL_CHILD_")}
            assert len(values) == 1
            (work / "launch").write_text(json.dumps(values))
        elif "screenshot" in args:
            Path(args[-1]).write_text((work / "launch").read_text())
elif tool == "xcrun" and args[0] == "xcresulttool":
    if args[1] == "get":
        skipped = scenario == "skip-" + Path(option("--path")).stem
        passed = 17 if Path(option("--path")).stem == "Cove" and scenario != "reduced" else 1
        print(json.dumps(dict(result="Passed", passedTests=passed, skippedTests=int(skipped),
                              failedTests=0, totalTestCount=passed + int(skipped))))
    else:
        assert not (work / "helper").exists()
        folder = Path(option("--output-path"))
        folder.mkdir()
        (folder / "photo.png").write_text("saved")
elif tool == "xcodebuild":
    assert "-version" not in args and os.getenv("TMPDIR") == os.environ["FIXTURE_TMPDIR"]
    assert option("-jobs") == "2" and option("-parallel-testing-enabled") == "NO"
    assert Path(".cargo/config.toml").read_text() == "[build]\njobs = 2\n"
    if "-derivedDataPath" in args:
        assert "RUSTUP_AUTO_INSTALL=0" in args
        products = Path(option("-derivedDataPath")) / "Build/Products"
        if option("-destination") == "generic/platform=iOS":
            assert "CODE_SIGNING_ALLOWED=NO" in args
            platform = "iphoneos"
        else:
            assert option("-destination") == "platform=iOS Simulator,id=owned"
            platform = "iphonesimulator"
        app = products / (option("-configuration") + "-" + platform) / "Vesper.app"
        app.mkdir(exist_ok=True, parents=True)
        (app / "Info.plist").write_bytes(plistlib.dumps(dict(CFBundleVersion="1",
                                                             CFBundleShortVersionString="0.1.0")))
        if "build-for-testing" in args:
            (products / "Vesper.xctestrun").write_bytes(plistlib.dumps({"VesperUITests": {}}))
    if "-resultBundlePath" in args:
        bundle = Path(option("-resultBundlePath"))
        bundle.mkdir()
        if bundle.stem == "Cove":
            deadline = time.monotonic() + 5
            while not (work / "recording").exists():
                assert time.monotonic() < deadline
                time.sleep(0.01)
            registered("recorder-pid", (work / "recording").read_text())
            assert "-skip-testing:VesperUITests/LocalChatTests" in args
            assert "-skip-testing:VesperUITests/VerificationTests" in args
            if scenario in ("failure", "leak"):
                sys.exit(65)
            if scenario == "proof":
                subprocess.Popen([str(work / "bin/helper")])
                signal.pause()
        elif bundle.stem == "LocalChat":
            if scenario == "local":
                pause()
            (work / "send").touch()
elif tool == "docker" and "-p" in args:
    name = option("-p")
    registered("compose-project", name)
    if "up" in args:
        registered("port", "127.0.0.1:9000/udp")
        context = Path(option("-f")).parent
        for fixture in ("Estate.ini", "Region.ini", "offline.py"):
            assert (context / fixture).read_text() == fixture
            assert (context / fixture).stat().st_mode & 0o004, fixture
        assert not project.exists()
        project.write_text(name)
    elif "down" in args:
        assert not (work / "peer").exists()
        if project.exists():
            assert project.read_text() == name
            project.unlink()
    elif "ps" in args:
        friends = any(Path(arg).name == "compose.friends.yaml" for arg in args)
        print("local-chat" if friends else "verification-code")
elif tool == "docker" and args[0] == "exec" and "cat" in args:
    local_chat = args[1] == "local-chat"
    assert local_chat or args[1] == "verification-code"
    if args[-1] == "/tmp/inbox.log":
        print("Ready")
        for user, count in zip("baaabaabb", [0, 2, 0, 0, 0, 1, 0, 0, 0]):
            print(f"Retrieved {count} for {user * 36}")
    else:
        removals = {"Ada": 7, "Ben": 5} if local_chat else {"Ada": 10}
        for name in ("Ada", "Ben", "Bea", "Cal", "Dee"):
            avatar = name[0].lower() * 36
            print(f"Account {name} Resident {avatar} created successfully")
            for _ in range(removals.get(name, 4)):
                print(f"Removing root agent {name} Resident {avatar}")
                print(f"User {avatar} is offline")
                print(f"Remove caps for agent {avatar}")
elif tool == "helper":
    (work / "helper").touch()
    try:
        pause()
    finally:
        time.sleep(0.15)
        (work / "helper").unlink()
elif tool == "peer":
    marker = work / "peer"
    marker.touch()
    try:
        ada = "a" * 36
        print(f"[friend {ada}] offline", flush=True)
        for _ in range(2):
            print(f"[IM] system System ({ada}): User is not logged in. Message saved.", flush=True)
        while not (work / "send").exists():
            time.sleep(0.02)
        print(f"[nearby] Ada Resident ({ada}): /me waves nearby")
        print(f"[IM] Ada Resident ({ada}): /me smiles")
        sys.stdout.flush()
        for line in sys.stdin:
            if line.startswith("/quit"):
                break
    finally:
        time.sleep(0.1)
        marker.unlink()
elif tool == "xcrun" and args[0] == "swiftc":
    target = Path(option("-o"))
    target.write_text("#!/bin/sh\nexit 0\n")
    target.chmod(0o700)
elif tool == "codesign":
    print("code object is not signed at all")
    sys.exit(1)
elif tool == "check-device-login" and "negative" in args[0]:
    print("Found disabled sign-in or a test path")
    sys.exit(1)
elif tool == "xcrun" and args[0] in ("lipo", "vtool", "nm"):
    print({"lipo": "arm64", "vtool": "platform IOS", "nm": "T _vesper_create"}[args[0]])
