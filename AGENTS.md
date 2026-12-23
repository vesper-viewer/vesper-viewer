# Vesper Viewer

## What this is

Vesper Viewer is a mobile-first Second Life viewer. The first target is chat on iPhone.

## How to run it and its one check

Follow the [setup instructions](README.md#development). Run `cargo build --locked` and `scripts/check` from the workspace root.
The editor, pre-push hook and CI use the same check. Enable the hook with `git config --local core.hooksPath .githooks`.

## How it ships

[GitHub](https://github.com/vesper-viewer/vesper-viewer) hosts issues, pull requests and CI.
A change is done when the [verification steps](.agents/skills/verify-viewer/SKILL.md) pass, review is complete and CI passes on main after merge. There is no published release.

## Where terms live

Add agreed terms to [GLOSSARY.md](GLOSSARY.md).

## Rules that no lint, type or test can hold

Keep conversations and settings in `vesper-core`. SwiftUI owns the iPhone interface and Vesper Engine owns the connection.
