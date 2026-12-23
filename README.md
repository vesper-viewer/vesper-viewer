# Vesper Viewer

Vesper Viewer is an independent, mobile-first viewer for Second Life. We’re starting on iPhone with friends, instant messages, and nearby chat. The goal is to let you stay in touch without loading a 3D scene.

The viewer will use [Vesper Engine](https://github.com/vesper-viewer/vesper-engine) for its connection to Second Life.

## Status

The iPhone app opens on the illustrated Cove welcome screen. You can type a username and password, but **Log in** stays disabled because the app has no connection to Second Life yet. The simulator walkthrough uses isolated samples to exercise sign-in, Friends, recent IMs and Nearby. Only the Proof configuration includes samples.

In the Proof walkthrough, Vesper saves one accepted login in the iPhone Keychain and signs in automatically on relaunch. Only that iPhone can read the item while unlocked. A failed attempt saves nothing. If you cancel and the service accepts the login later, Vesper closes that session. **Sign out** removes the saved login and returns to an empty form.

The Rust library `vesper-core` owns conversations, drafts and unread counts. SwiftUI reads snapshots through `vesper-ios` and sends actions back to Rust. IMs and Nearby use one conversation view and composer.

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

### iPhone simulator

Use an Apple silicon Mac with Xcode and an iOS simulator runtime. Install the Rust simulator target and build the app.

```sh
export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
rustup target add aarch64-apple-ios-sim
xcodebuild -project iphone/Vesper.xcodeproj -scheme Vesper -configuration Debug \
  -destination 'generic/platform=iOS Simulator' -derivedDataPath target/xcode build
```

Follow the [simulator walkthrough](.agents/skills/verify-viewer/features/iphone.md) to run the app and inspect the screens. No account is needed.

## License

The source code is available under the [Mozilla Public License 2.0](LICENSE). The license excludes the Vesper name and logo.

---

This software is not provided or supported by Linden Lab, the makers of Second Life.
