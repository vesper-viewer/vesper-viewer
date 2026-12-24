# Vesper Viewer

Vesper Viewer is an independent, mobile-first viewer for Second Life. We’re starting on iPhone with friends, instant messages, and nearby chat. The goal is to let you stay in touch without loading a 3D scene.

Cove is the SwiftUI interface. [Vesper Engine](https://github.com/vesper-viewer/vesper-engine) handles the connection.

## Status

**Debug on iPhone** connects to Second Life through the engine’s iOS login path. Enter a username or a legacy name such as `First Last` or `First.Last`. The app cannot accept terms or acknowledge service notices. Live sign-in and chat on a phone still need verification.

At login, Cove reads Apple’s [identifier for vendor](https://developer.apple.com/documentation/uikit/uidevice/identifierforvendor). It sends an app-specific hash to the Second Life login service as `id0`. It sends no MAC address. Cove does not save either identifier. It stores a separate hash of `id0` with a remembered device grant to detect an identifier change. If iOS cannot supply the value yet, unlock your iPhone and try again. Your saved login stays in the Keychain.

**Proof on the simulator** uses isolated samples and opt-in local test servers. Use only synthetic accounts. Simulator Debug and all Release builds keep sign-in disabled. The [unsigned device check](.agents/skills/verify-viewer/features/iphone.md#unsigned-iphone-build) inspects the compiled login path without contacting Second Life.

Cove prompts for a six-digit code only when the server requests one. Enter the code including any leading zeros. A rejected code ends the attempt. The app never saves it.

**Remember this device for 30 days** starts on. If you leave it on, Cove can save [the service’s device trust grant](https://wiki.secondlife.com/wiki/User:Brad_Linden/Login_MFA) with your accepted login in the device-only Keychain. It is scoped to the account, service and device. Reusing the grant never extends its lifetime. A new challenge clears the old grant. Turn the switch off before verifying to decline a new grant. **Sign out** keeps a grant for the rest of its 30 days. **Forget saved login** removes it.

Tap a speaker’s name in Nearby to view their profile or open an IM. Each conversation keeps its own draft until you send it or sign out, even if iOS closes Cove. In IMs and Nearby, an outgoing bubble stays muted until the region acknowledges it. The recipient may still be offline.

Start a message with `/me ` to show the action in italics in IMs, Nearby and recent previews. For example, `/me waves` appears as *waves*. A possessive such as `/me's hat tips` appears as *Your hat tips* to you and includes your name for other people using Cove. Sending, retrying and saving the message keep the original command.

Invalid text stays in the composer so you can correct it. If a send fails, the original text stays in its bubble. Tap **Retry** under that bubble to send it again in the same conversation. If Cove couldn’t send the message at all, Retry sends it immediately. If the first copy might have arrived, Cove asks you to confirm first.

Retry leaves your current draft alone and remains available after you reconnect as the same avatar. Cove never retries a failed message automatically.

Friends lists online friends first. Each group sorts by full display name, with unresolved friends shown last as **Unknown**. Cove loads profile pictures for visible friends and recent IMs, including conversations with people outside the friend list. Stock artwork remains while a picture loads or if it’s unavailable. Only friends have a presence indicator. Tap a friend to open their IM.

If the region supports offline storage, Cove requests stored IMs when Chats opens after sign-in. A cancelled login leaves them on the region. The test region delivers each stored IM only once.

You stay signed in until you sign out or the service refuses the saved login. Cove reopens where you left off, with the same conversation, draft and place in the messages, even if iOS closed it in the background. Your chats appear before the connection is ready. While **Reconnecting…** shows, you can read and write but not send.

If the connection drops, Cove tries the saved login, then again when you return to the app or the network comes back. Tap **Reconnect** to try sooner. If the service needs a verification code or refuses your login details, Cove hides your chats until a login succeeds, even after a relaunch. If the region ends the session, or the service declines the login without saying why, your chats stay open and Cove stays disconnected until you tap **Reconnect** or reopen the app.

Cove keeps sent and received direct messages on this iPhone until you clear them. Sign out to hide them. Sign back in to the same account to see your recent conversations and unread messages. Open a DM from Chats, Friends or a speaker in Nearby. Tap **Earlier messages** for older history or **More conversations** for older chats. A send interrupted before confirmation returns as unconfirmed. Cove never resends it automatically.

To delete this account’s DMs from this iPhone, tap the trash button in Chats and confirm **Clear history**. Other accounts keep their history. This doesn’t delete messages on a server or someone else’s device. Nearby messages and drafts stay.

Cove also keeps your drafts, the open conversation and your Nearby messages so it can reopen where you left off. Signing out deletes them and keeps your DMs. If Cove can’t delete them, it tells you, keeps them hidden and deletes them at your next login to that account. Logging in to a different account also ends them.

The app stores chats in a protected folder excluded from backup and sync, separate for each service and authenticated avatar. If Cove can’t open or update history, it warns you. Messages received or sent while saving is unavailable may be lost when you sign out or quit. Check available storage and sign in again to retry.

Vesper saves an accepted login in the iPhone Keychain and signs in automatically on relaunch. **Sign out** disconnects and keeps the saved login. Vesper then stays offline, even after a relaunch, until you tap **Log in**. The login screen shows the saved username, so you don’t need to retype your password. To use another account, replace the username and enter its password. A successful login replaces the saved one and turns automatic sign-in back on. Second Life and the simulator tests use separate Keychain items. Only that iPhone can read the item while unlocked. A failed attempt saves nothing. If you cancel and the service accepts the login later, Vesper closes that session. A failed or cancelled attempt after signing out leaves Vesper signed out. To remove the saved login and device trust from this iPhone, tap **Forget saved login** on the login screen. Cancelling a switch to a different account keeps your previous conversations and drafts private until you sign back in as the same avatar.

The Rust library `vesper-core` owns conversations, drafts and unread counts. It also saves them for the next launch. SwiftUI reads snapshots through `vesper-ios` and sends actions back to Rust. IMs and Nearby use one conversation view and composer.

The saved login holds the ID of the session it last reached. `vesper-core` restores drafts, Nearby and places only for that ID and deletes them for any other. Sign-out removes the ID first, so a failed or interrupted deletion can’t bring them back.

A refused login or a request for a code is saved with the login, or in the history file if the Keychain fails. Either one keeps those chats closed on relaunch until a login succeeds. If neither can be saved, Cove warns that the chats may show when you reopen it.

History files upgrade in place to version 2 and can’t go back. An earlier build warns that it can’t open one and doesn’t save the messages it receives or sends. The direct messages already in the file return with the newer build.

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

For verification, follow the [Mac walkthrough](.agents/skills/verify-viewer/features/iphone.md) in a fresh checkout. `scripts/walkthrough full` runs the UI tests, checks Debug and Release launches, then exercises [local chat](.agents/skills/verify-viewer/features/local-chat.md) and [verification codes](.agents/skills/verify-viewer/features/verification-code.md) on the same disposable simulator. Use `scripts/walkthrough device` for unsigned iPhone builds and `scripts/walkthrough offline` for Swift and Rust checks.

## License

The source code is available under the [Mozilla Public License 2.0](LICENSE). The license excludes the Vesper name and logo.

---

This software is not provided or supported by Linden Lab, the makers of Second Life.
