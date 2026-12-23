# Vesper Viewer

Vesper Viewer is an independent, mobile-first viewer for Second Life. We’re starting on iPhone with friends, instant messages, and nearby chat. The goal is to let you stay in touch without loading a 3D scene.

The iPhone simulator uses [Vesper Engine](https://github.com/vesper-viewer/vesper-engine) to connect to a local OpenSimulator region.

## Status

Debug and Release open the illustrated Cove welcome screen with sign-in disabled. The Proof configuration adds isolated samples and an opt-in connection to a local OpenSimulator. Use only synthetic accounts. There is no connection to Second Life yet.

In the HTTPS walkthrough, the simulator prompts for a six-digit code only when the server requests one. Enter the code including any leading zeros. A rejected code ends the attempt. The app never saves it.

In local mode, tap a speaker’s name in Nearby to view their profile or open an IM. Each conversation keeps its own draft until you send it or sign out. Acknowledgements confirm that the region received a message. The recipient may still be offline. The Friends row shows the roster and presence reported by the region. Tap a friend to open their IM.

If the region supports offline storage, Cove requests stored IMs when Chats opens after sign-in. A cancelled login leaves them on the region. The test region delivers each stored IM only once.

In local mode, leaving the app takes you offline. Cove waits for the old connection to close before signing back in when you return. Brief interruptions that leave the app in the foreground keep the session open. Putting the app in the background during login cancels that attempt.

Messages and drafts stay in memory for the same avatar across a normal background and return. Cove never resends them automatically. Signing out, changing accounts or ending the process clears that history, including unread messages.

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

Follow the [simulator walkthrough](.agents/skills/verify-viewer/features/iphone.md) to run the app and inspect the screens. The [local chat walkthrough](.agents/skills/verify-viewer/features/local-chat.md) creates two disposable accounts. The [verification code walkthrough](.agents/skills/verify-viewer/features/verification-code.md) uses a fresh simulator to check HTTPS and two-factor sign-in.

## License

The source code is available under the [Mozilla Public License 2.0](LICENSE). The license excludes the Vesper name and logo.

---

This software is not provided or supported by Linden Lab, the makers of Second Life.
