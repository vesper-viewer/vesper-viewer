# Vesper Viewer

Vesper Viewer is an independent, mobile-first viewer for Second Life. We’re starting on iPhone with friends, instant messages, and nearby chat. The goal is to let you stay in touch without loading a 3D scene.

The viewer will use [Vesper Engine](https://github.com/vesper-viewer/vesper-engine) for its connection to Second Life.

## Status

The Rust workspace builds the `vesper-core` library. The iPhone app and chat features are still under development. There is no runnable app yet.

The design puts conversations and settings in `vesper-core` and the iPhone interface in SwiftUI.

## Development

Install [rustup](https://rustup.rs/). Use its Cargo executable first on your PATH. From the repository root, run the following commands.

```sh
rustup toolchain install --no-self-update
cargo install cargo-deny --version 0.22.3 --locked
git config --local core.hooksPath .githooks
cargo build --locked
scripts/check
```

The check runs rustfmt, Clippy and dependency license checks. GitHub Actions runs `scripts/check` and `cargo test --workspace --all-features --locked` on Ubuntu Linux. See [CONTRIBUTING.md](CONTRIBUTING.md) for sign-off instructions.

## License

The source code is available under the [Mozilla Public License 2.0](LICENSE). The license excludes the Vesper name and logo.

---

This software is not provided or supported by Linden Lab, the makers of Second Life.
