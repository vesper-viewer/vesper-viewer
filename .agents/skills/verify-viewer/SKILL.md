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

Follow the [feature map](features/README.md). Run `scripts/check` and `cargo test --workspace --all-features --locked`. For app or bridge changes, run the iPhone, local chat and verification code walkthroughs too.

## Evidence

Save the revision, working tree status, commands, exit codes and observed artifacts under `target/verification/`. Attach the relevant results to the pull request.

## Cleanup

Shut down and delete only the simulator created for the walkthrough. Keep the evidence until handoff. Do not clean a shared target directory.
