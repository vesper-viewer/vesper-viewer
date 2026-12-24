# SPDX-License-Identifier: MPL-2.0
"""Run one Viewer check in an existing Mac verification session."""

import argparse
import json
import os
import plistlib
import pwd
import re
import secrets
import shutil
import signal
import socket
import subprocess
import sys
import time
from pathlib import Path

from verification import Resource, Run, check_tests, compose_args, wait_for_group


CONTROL = "b18d7f2f4a4b73aae57c25be0d25a779c6f0c349"
PORTS = [(9000, "tcp"), (9000, "udp"), (9443, "tcp")]
SIMCTL = ("xcrun", "simctl")


def free_ports():
    for port, protocol in PORTS:
        kind = socket.SOCK_STREAM if protocol == "tcp" else socket.SOCK_DGRAM
        with socket.socket(socket.AF_INET, kind) as probe:
            if protocol == "tcp":
                probe.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
            probe.bind(("127.0.0.1", port))
            if protocol == "tcp":
                probe.listen()


def devices(run, cleanup=False):
    response = run.output(*SIMCTL, "list", "devices", "-j", cleanup=cleanup)
    return [d for group in json.loads(response)["devices"].values() for d in group]


def simulator(run):
    name = "Vesper-" + secrets.token_hex(12)
    for existing in devices(run):
        if existing["name"] == name or existing["state"] == "Booted":
            raise RuntimeError("Use a fresh simulator with no other device booted")
    device = None

    def remove():
        matches = [d for d in devices(run, cleanup=True) if d["name"] == name]
        if len(matches) > 1 or any(device and d["udid"] != device for d in matches):
            raise RuntimeError("Cannot establish simulator ownership")
        for entry in matches:
            udid = entry["udid"]
            try:
                if not device:
                    run.register(Resource("simulator", udid))
            finally:
                if entry["state"] != "Shutdown":
                    run.command(*SIMCTL, "shutdown", udid, cleanup=True, check=False)
                run.command(*SIMCTL, "delete", udid, cleanup=True)
        if any(d["name"] == name or d["udid"] == device for d in devices(run, cleanup=True)):
            raise RuntimeError("Simulator still exists")

    run.register(Resource("simulator-name", name))
    run.actions.append(remove)
    device_type = os.getenv("VESPER_DEVICE_TYPE", "com.apple.CoreSimulator.SimDeviceType.iPhone-17e")
    device = run.output(*SIMCTL, "create", name, device_type)
    run.register(Resource("simulator", device))
    if not device or not any(d["name"] == name and d["udid"] == device for d in devices(run)):
        raise RuntimeError("Simulator creation did not return the dedicated device")
    (run.directory / "device").write_text(device + "\n")
    run.command(*SIMCTL, "bootstatus", device, "-b")
    run.command(*SIMCTL, "spawn", device, "defaults", "write", "com.apple.keyboard.preferences",
                "AutomaticMinimizationEnabled", "-bool", "NO")
    return device


def cargo_config(run, root):
    directory = root / ".cargo"
    config = directory / "config.toml"
    if directory.is_symlink() or os.path.lexists(directory / "config") or os.path.lexists(config):
        raise RuntimeError(f"Existing Cargo configuration in {directory}")
    if not directory.exists():
        run.register(Resource("path", str(directory)))
        directory.mkdir()
        run.actions.append(directory.rmdir)
    run.register(Resource("path", str(config)))
    with config.open("x") as file:
        run.actions.append(config.unlink)
        file.write("[build]\njobs = 2\n")


def preflight(run, mode):
    run.command("xcrun", "--find", "xcodebuild" if mode != "offline" else "swiftc")
    channel = re.search(r'^channel\s*=\s*"([^"]+)"', Path("rust-toolchain.toml").read_text(),
                        re.MULTILINE)[1]
    os.environ.update(RUSTUP_AUTO_INSTALL="0", RUSTUP_TOOLCHAIN=channel, CARGO_BUILD_JOBS="2",
                      RUST_TEST_THREADS="1", PYTHONDONTWRITEBYTECODE="1")
    installed = run.output("rustup", "toolchain", "list").splitlines()
    if not any(line.split()[0] in (channel, channel + "-aarch64-apple-darwin") for line in installed):
        raise RuntimeError(f"Install the pinned Rust {channel} toolchain before this run")
    targets = run.output("rustup", "target", "list", "--installed", "--toolchain", channel).split()
    required = {"aarch64-apple-darwin"}
    if mode in ("full", "device"):
        required.add("aarch64-apple-ios")
    if mode == "full":
        required.add("aarch64-apple-ios-sim")
    if not required.issubset(targets):
        raise RuntimeError(f"Missing Rust targets {sorted(required.difference(targets))}")
    run.command("rustup", "which", "--toolchain", channel, "cargo")
    if mode == "full":
        run.command("xcrun", "--find", "simctl")
        run.command("xcrun", "--find", "xcresulttool")
        run.command("docker", "compose", "version")
        run.command("docker", "info", "--format", "{{.ServerVersion}}")
        run.command("openssl", "version")
        run.command("python3", "-c", "import http.server, ssl")
        if not shutil.which("sips"):
            raise RuntimeError("Missing sips")
        free_ports()
    if mode == "device":
        run.command("git", "cat-file", "-e", CONTROL + "^{commit}")


def build(run, derived, configuration, *actions, device=None, root=Path(".")):
    destination = f"platform=iOS Simulator,id={device}" if device else "generic/platform=iOS"
    settings = [f"{key}={os.environ[key]}" for key in
                ("RUSTUP_TOOLCHAIN", "RUSTUP_HOME", "RUSTUP_AUTO_INSTALL") if key in os.environ]
    if not device:
        settings.extend(["CODE_SIGNING_ALLOWED=NO", "CODE_SIGNING_REQUIRED=NO", "CODE_SIGN_IDENTITY="])
    run.command("xcodebuild", "-project", "iphone/Vesper.xcodeproj", "-scheme", "Vesper",
                "-configuration", configuration, "-destination", destination,
                "-derivedDataPath", derived, "-jobs", "2", "-parallel-testing-enabled", "NO",
                *settings, *actions, cwd=root)
    platform = "iphonesimulator" if device else "iphoneos"
    app = derived / "Build/Products" / f"{configuration}-{platform}" / "Vesper.app"
    info = plistlib.loads((app / "Info.plist").read_bytes())
    if info["CFBundleShortVersionString"] != "0.1.0" or info["CFBundleVersion"] != "1":
        raise RuntimeError(f"Unexpected bundle version in {app}")
    return app


def unsigned(run, scratch):
    for configuration in ("Debug", "Release"):
        app = build(run, scratch / "unsigned", configuration, "build")
        signed = run.command("codesign", "--verify", app, capture=True, stderr=subprocess.STDOUT,
                             check=False, env=dict(os.environ, LC_ALL="C"))
        if not signed.returncode or "not signed at all" not in signed.stdout:
            raise RuntimeError(f"Cannot confirm unsigned bundle {app}: {signed.stdout}")
        if configuration == "Debug":
            run.command("scripts/check-device-login", app, env=dict(os.environ, TMPDIR=str(scratch)))
        else:
            binary = app / "Vesper"
            if (run.output("xcrun", "lipo", "-archs", binary) != "arm64"
                    or not re.search(r"platform IOS$", run.output("xcrun", "vtool", "-show-build", binary),
                                     re.MULTILINE)):
                raise RuntimeError("Expected an arm64 iOS Release binary")
            symbols = run.output("xcrun", "nm", binary)
            bridge = re.findall(r" _vesper_(\w+)$", symbols, re.MULTILINE)
            print("Release bridge symbols", bridge)
            if not bridge or any(s.startswith(("login", "sample", "preview", "check_id0", "verify",
                                               "needs_code", "take_trust")) for s in bridge):
                raise RuntimeError("Unexpected Release symbols")
    control = scratch / "control"
    control.mkdir()
    archive = scratch / "control.tar"
    run.command("git", "archive", "-o", archive, CONTROL)
    run.command("tar", "-xf", archive, "-C", control)
    cargo_config(run, control)
    app = build(run, scratch / "negative", "Debug", "build", root=control)
    result = run.command("scripts/check-device-login", app, check=False, capture=True,
                         stderr=subprocess.STDOUT, env=dict(os.environ, TMPDIR=str(scratch)))
    print(result.stdout)
    if not result.returncode or "Found disabled sign-in or a test path" not in result.stdout:
        raise RuntimeError("Expected the device check to reject disabled sign-in")


def export(run, name, folder):
    bundle = run.directory / f"{name}.xcresult"
    if bundle.exists():
        destination = run.directory / folder
        run.command("xcrun", "xcresulttool", "export", "attachments", "--path", bundle,
                    "--output-path", destination, cleanup=True)
        if not any(p.stat().st_size for p in destination.iterdir() if p.name != "manifest.json"):
            raise RuntimeError(f"No attachments exported from {name}")


def proof(run, device, derived):
    run.phase("proof")
    bundle = run.directory / "Cove.xcresult"
    video = run.directory / "Proof.mp4"
    run.register(Resource("recorder", str(video)))
    run.checkpoint()
    recorder = subprocess.Popen([*SIMCTL, "io", device, "recordVideo", video], preexec_fn=os.setpgrp)
    try:
        run.register(Resource("recorder-pid", str(recorder.pid)))
        build(run, derived, "Proof", "-skip-testing:VesperUITests/LocalChatTests",
              "-skip-testing:VesperUITests/VerificationTests", "-resultBundlePath", bundle,
              "test", device=device)
    finally:
        stopped = recorder.poll() is not None
        if not stopped:
            try:
                os.killpg(recorder.pid, signal.SIGINT)
            except ProcessLookupError:
                stopped = True
        recorder.wait()
        wait_for_group(recorder.pid)
        export(run, "Cove", "screens")
    if stopped or recorder.returncode not in (0, 130, -signal.SIGINT) or not video.stat().st_size:
        raise RuntimeError("Proof recording failed")
    check_tests(bundle, run.output, minimum=14)


def launches(run, device, derived):
    run.phase("launch")
    variants = {"sign-in": ("SIGN_IN_SAMPLE", "ignored"), "sample": ("COVE_SAMPLE", "populated"),
                "local": ("COVE_LOCAL", "1"), "https": ("COVE_LOCAL", "https")}
    environment = {k: v for k, v in os.environ.items() if not k.startswith("SIMCTL_CHILD_")}
    for configuration in ("Debug", "Release"):
        app = build(run, derived, configuration, "build", device=device)
        run.command(*SIMCTL, "install", device, app)
        for name, (key, value) in variants.items():
            image = run.directory / f"{configuration}-{name}.png"
            run.command(*SIMCTL, "launch", "--terminate-running-process", device,
                        "org.vesper-viewer.Vesper", env={**environment, "SIMCTL_CHILD_" + key: value})
            time.sleep(1)
            run.command(*SIMCTL, "io", device, "screenshot", image)
            if not image.stat().st_size:
                raise RuntimeError(f"Empty screenshot {image}")


def integration(run, device, engine, context, mode, bundles):
    project = "cove-" + secrets.token_hex(12)
    compose = compose_args(context, project, mode == "--iphone", mode == "--mfa", True)

    def down():
        run.command(*compose, "down", "--volumes", "--rmi", "local", cleanup=True)
        for kind in ("container", "network", "volume", "image"):
            query = ["docker", kind, "ls", "-q"]
            if kind == "container":
                query.append("-a")
            if run.output(*query, "--filter", "label=com.docker.compose.project=" + project,
                          cleanup=True):
                raise RuntimeError(f"{kind} left in {project}")
        free_ports()

    free_ports()
    run.register(Resource("compose-project", project))
    run.actions.append(down)
    try:
        run.command("scripts/test-local-chat", mode, device, run.directory,
                    "--managed-region", engine, context, project)
    finally:
        for name, folder in bundles.items():
            export(run, name, folder)
    down()
    run.actions.remove(down)
    for name in bundles:
        if not (run.directory / f"{name}.json").is_file():
            raise RuntimeError(f"No successful test summary for {name}")


def walkthrough(run):
    mode = run.status["mode"]
    if not run.status["revision"]:
        run.status["revision"] = run.output("git", "rev-parse", "HEAD")
        paths = ["."]
        if Path.cwd() in run.directory.parents:
            paths.append(":(exclude,literal)" + str(run.directory.relative_to(Path.cwd())))
        changes = run.output("git", "status", "--short", "--", *paths)
        print(changes)
        if mode == "full" and changes:
            raise RuntimeError("Full requires a clean checkout")
    preflight(run, mode)
    scratch = run.directory / "scratch"
    run.register(Resource("path", str(scratch)))
    scratch.mkdir()
    run.actions.append(lambda: shutil.rmtree(scratch))
    cargo_config(run, Path.cwd())
    os.environ["CARGO_TARGET_DIR"] = str(scratch / "target")
    if mode == "offline":
        run.phase("offline")
        run.command("scripts/test-login-identity", env=dict(os.environ, TMPDIR=str(scratch)))
        run.command("cargo", "test", "--workspace", "--all-features", "--locked", "--", "--test-threads=1")
    elif mode == "device":
        run.phase("device")
        unsigned(run, scratch)
    else:
        packages = json.loads(run.output("cargo", "metadata", "--locked", "--all-features",
                                         "--format-version=1"))["packages"]
        engine = next(Path(p["manifest_path"]).parents[2] for p in packages if p["name"] == "vesper-engine")
        context = shutil.copytree(engine / "tools/opensim", scratch / "opensim")
        # Docker COPY preserves file modes but the region runs as a non-root user.
        for fixture in ("Estate.ini", "Region.ini", "offline.py"):
            (context / fixture).chmod(0o644)
        derived = scratch / "DerivedData"
        os.environ.update(VESPER_DERIVED_DATA=str(derived), VESPER_PEER_TARGET=str(scratch / "peer"))
        device = simulator(run)
        proof(run, device, derived)
        launches(run, device, derived)
        run.phase("local-chat")
        build(run, derived, "Proof", "build-for-testing", device=device)
        run.register(*(Resource("port", f"127.0.0.1:{port}/{proto}") for port, proto in PORTS))
        integration(run, device, engine, context, "--iphone", {"LocalChat": "local"})
        run.phase("verification-code")
        integration(run, device, engine, context, "--mfa", {"Certificate": "Certificate", "Challenge": "Challenge"})


def main():
    parser = argparse.ArgumentParser(prog="scripts/walkthrough", description=__doc__)
    parser.add_argument("mode", choices=["full", "device", "offline"])
    args = parser.parse_args()
    os.umask(0o077)
    directory = Path(os.environ.get("VESPER_RESULTS", Path.cwd() / "target/verification" / secrets.token_hex(12)))
    if not directory.is_absolute():
        parser.error("VESPER_RESULTS must be absolute")
    directory.mkdir(parents=True)
    print(directory)
    with (directory / "walkthrough.log").open("x") as log:
        os.dup2(log.fileno(), sys.stdout.fileno())
        os.dup2(log.fileno(), sys.stderr.fileno())
    owner = os.environ.get("VESPER_OWNER", pwd.getpwuid(os.getuid()).pw_name)
    return Run(args.mode, directory, owner, os.getenv("VESPER_REVISION")).execute(walkthrough)


if __name__ == "__main__":
    sys.exit(main())
