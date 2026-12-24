---
name: verify-viewer
description: Verifies the Vesper Viewer Rust workspace and the SwiftUI iPhone app with isolated simulator data.
---

# Verify Vesper Viewer

## Launch

Follow [Development](../../../README.md#development) from the repository root. Use a separate checkout for each run. Local chat verification requires Docker Compose. Use only the disposable accounts created by the walkthrough.

## Doctor

Run `cargo metadata --locked --no-deps --format-version 1`. Check that `vesper-core` is a library in this checkout and the target directory belongs to this run.

## Drive

Follow the [feature map](features/README.md). Run `scripts/check` and `cargo test --workspace --all-features --locked`. The app links the bridge with one login feature at a time, so also run `cargo test --locked -p vesper-ios --features ios-login` and the same command with `--features preview`. For app or bridge changes, run the [Mac walkthrough](features/iphone.md) in each mode. Use one foreground session per mode. On Linux, run both [local chat checks](features/local-chat.md) separately to cover the ignored integration tests.

For walkthrough changes, run `python3 -B -m unittest discover -s scripts/tests -v` on a host with free loopback ports 9000 and 9443. These tests use stand-ins for the Mac tools. Repeat all three modes on a Mac.

## Evidence

Save the revision, working tree status, commands, exit codes and observed artifacts under `target/verification/`. Summarize results on the pull request. Keep logs, screenshots, recordings and test bundles private.

## Cleanup

Check the walkthrough's cleanup record before discarding its checkout. Keep private evidence until handoff. Never clean a shared target directory.
