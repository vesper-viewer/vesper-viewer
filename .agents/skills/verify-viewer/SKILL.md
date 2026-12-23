---
name: verify-viewer
description: Verifies the Vesper Viewer Rust workspace after changes to the library, dependencies or build setup.
---

# Verify Vesper Viewer

## Launch

Follow [Development](../../../README.md#development) from the repository root. Use a separate checkout for each run. The library needs no account or service.

## Doctor

Run `cargo metadata --locked --no-deps --format-version 1`. Check that `vesper-core` is a library in this checkout and the target directory belongs to this run.

## Drive

Follow the [feature map](features/README.md). Run `scripts/check` and `cargo test --workspace --all-features --locked`. An empty test suite proves no user behavior.

## Evidence

Save the revision, working tree status, commands, exit codes and observed artifacts under `target/verification/`. Attach the relevant results to the pull request.

## Cleanup

No processes need teardown. Keep the evidence until handoff. Do not clean a shared target directory.
