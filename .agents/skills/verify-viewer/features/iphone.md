# Walk through Cove

Use a disposable Viewer checkout on an Apple silicon Mac. Follow [Development](../../../../README.md#development) for the Rust prerequisites. Start with a fresh build directory. Keep Simulator.app closed. Use only the synthetic accounts supplied by the tests.

## Prepare the Mac

Use Xcode with an iOS simulator runtime, Python 3, OpenSSL and a running Docker engine with Compose. The default device type is iPhone 17e. If the runtime differs, set `VESPER_DEVICE_TYPE` to a compatible iPhone type identifier from `xcrun simctl list devicetypes`. Leave TCP and UDP port 9000 and TCP port 9443 free on loopback. Leave other simulators alone. The certificate test requires the walkthrough's simulator to be the only one booted.

Use rustup's Cargo first on `PATH`. A prepared Rust home needs the toolchain from `rust-toolchain.toml`, including the host, `aarch64-apple-ios-sim` and `aarch64-apple-ios` targets. The walkthrough installs nothing. To use an existing toolchain without changing the default, set `prepared` to that Rust home and `job` to a new private directory on the same APFS volume. Make this copy once per job.

```sh
set -e
umask 077
export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
cp -cR "$prepared" "$job/rustup"
export RUSTUP_HOME="$job/rustup" RUSTUP_TOOLCHAIN=1.100.1 RUSTUP_AUTO_INSTALL=0
rustup target list --installed
rustup which cargo
```

Keep the Viewer commit and `Cargo.lock` together. Cargo uses the locked Engine source for the bridge, terminal peer and region definitions. The unsigned check also needs Viewer commit `b18d7f2f4a4b73aae57c25be0d25a779c6f0c349` in local Git history for its negative control. That build uses its own lockfile.

## Run one mode

Run one command at a time from the checkout root. On a shared Mac, pass the whole command to the host's foreground session runner. Preserve its `PATH` through cleanup. Each run limits builds to two jobs and uses one destination and one suite at a time.

```sh
scripts/walkthrough full
scripts/walkthrough device
scripts/walkthrough offline
```

`full` runs the Proof samples, Debug and Release launch checks, [local chat](local-chat.md) and [verification code](verification-code.md) in order. It keeps one disposable simulator and one DerivedData directory through the last check. It stops the recorder, tears down its Compose projects and deletes its simulator before returning. Leave the command attached until cleanup finishes.

The default private output is a new directory under `target/verification/`. Set `VESPER_RESULTS` to a new absolute directory to keep it outside the checkout. A caller can supply `VESPER_OWNER` and `VESPER_REVISION` for a sealed source snapshot. Otherwise the script records the login and Git revision.

Inspect `status.json`, `walkthrough.log` and `cleanup.json` even if the command fails or you interrupt it. Keep partial results private. A passed run needs exit code zero and confirmed cleanup. If cleanup fails, inspect the listed identifiers and remove only resources that still belong to that run. A host can supply `MAC_VERIFY_CLEANUP_FILE` for a second copy of the resource record.

If Docker was unavailable during teardown, wait for it to recover. In a foreground session, check the project label against the exact `compose-project` identifier in `cleanup.json`. From a directory without Compose files, set `project` to that identifier and run `docker compose -p "$project" down --volumes --rmi local`. Check containers (including stopped ones), networks, volumes and images for the label `com.docker.compose.project=$project`. A failed build can leave a labeled image even without a container. Confirm ownership before removing any leftovers. Keep the failed record for diagnosis.

## Inspect the simulator results

Open `Cove.xcresult`, `Proof.mp4` and every screenshot under `screens/`. The export manifest pairs each filename with its capture name. Check each result summary for failures and skips. Expect at least 17 Proof tests and one test in each integration bundle. The three integration tests run separately after the samples.

- Check the welcome artwork and the notice that sign-in is unavailable. **Log in** must stay disabled with both fields filled.
- In **username-keyboard**, check that the software keyboard is visible and the username stays above it. Check that the form keeps typed input after a trip to the Home Screen. iOS hides typed passwords in screenshots.
- Check that the sample login identifies test accounts. Reject a login and relaunch. Check that the form is empty. Accept a login and relaunch. Check that the sample session opens without a tap.
- Tap **Sign out**. Check that the session closes and **signed-out** shows the username, **Saved password**, an enabled **Log in** and **Forget saved login**. Go Home and return, then relaunch twice. The same form must stay offline each time. Tap **Log in** once without typing and check that the session opens. Relaunch and check that automatic login is back.
- After signing out, cancel a one-tap login that the sample accepts late, then reject a different account. Relaunch after each. Check that the original account is still offered and nothing connects.
- Cancel a pending login before choosing **Finish sample login**. Check that the late session closes and the app saves nothing. Cancel automatic login, check **Forget saved login** in **cancelled-automatic**, tap it and relaunch to confirm the empty form. Separately, cancel automatic login, enter another sample account and confirm that the new username appears on relaunch.
- Check that Friends sits above IMs. In **chats**, check online first, then alphabetical full display names in each group with Unknown last. In **read** and **recent-reply**, check that Theo resolves, moves online then offline, counts change and recent IM order stays put. Open each Mira Vale and check only the right one has the draft.
- Type an IM draft, switch to Nearby and type a different reply. Check the speaker labels, bubble shapes, keyboard and bottom tabs.
- Return through the friend row. Check that the IM draft survived and that the reply updates the recent conversation.
- In **emote-bubbles**, check that `/message`, a mid-sentence `/me` and a bare `/me` stay literal. Check italic *Your hat tips* and *waves hello*. In **emote-preview**, check that the sender prefix stays upright and only the action is italic.
- Reopen interrupted chats with the connection held offline. In **history-newest**, check the latest message above the composer. Scroll back and compare **history-reading** with **history-reading-reopened**. The same message must sit above the composer with the draft intact and Send disabled. It must stay there when the keyboard opens in **history-reading-keyboard**. In **nearby-reopened**, check that Nearby returns 640 messages back, at Tide log 60, with its draft. In **chats-reopened**, check the Chats list without a conversation open. Move between that DM and Nearby and check that neither loses its place. Send the draft once online. In **history-sent**, **nearby-answered** and **im-answered**, check that the sent message and its answer sit above the composer with the keyboard open and nothing repeats. In **retry-gone**, check that the messages stay put after **Retry** disappears. In **im-reading-undisturbed**, check that an answer arriving while you read back moves nothing. Load an earlier page. The messages in view must sit at the same height in **before-earlier** and **earlier**. Scrolling depends on timing, so [repeat the three scroll tests](#repeat-the-scroll-tests) after changing the conversation view.
- Check empty and unavailable states. Confirm that repeating a message produces two bubbles. Start an IM from the roster and check multiline input and wrapping.

The Proof configuration enables simulator samples. Most samples stay in memory. The scroll tests set `COVE_SAMPLE_HISTORY` to a new ID, which saves their chats in the simulator’s real history folder so a relaunch restores them. Removing the device removes them. The sample login accepts one made-up password and never contacts a server. Each test uses its own Keychain item. Never type a real password during these checks.

Open all eight Debug and Release launch screenshots. Each build must show the unavailable welcome screen with `SIGN_IN_SAMPLE=ignored`, `COVE_SAMPLE=populated`, `COVE_LOCAL=1` and `COVE_LOCAL=https`. The walkthrough verifies version `0.1.0` and build `1` in all three app bundles before deleting them. These tests never use Second Life.

## Repeat the scroll tests

`full` runs each scroll test once and removes its build. In a separate foreground session, create, start and later delete your own simulator. Set `device` to its ID and `out` to a new private directory, then run all three tests six times.

```sh
xcodebuild -project iphone/Vesper.xcodeproj -scheme Vesper -configuration Proof \
  -destination "platform=iOS Simulator,id=$device" -derivedDataPath "$out/DerivedData" \
  -jobs 2 -parallel-testing-enabled NO -test-iterations 6 \
  -only-testing:VesperUITests/CoveTests/testInterruptedChatsReopenOffline \
  -only-testing:VesperUITests/CoveTests/testNewestStaysInView \
  -only-testing:VesperUITests/CoveTests/testEarlierMessagesKeepThePlace \
  -resultBundlePath "$out/Scroll.xcresult" test
```

All eighteen runs must pass. Remove the build when you finish.

## Check the login identifier offline

The `offline` mode runs the Rust workspace tests and `scripts/test-login-identity` on macOS. The latter compiles the Swift login state and identifier code with an in-memory login store and synthetic UUIDs. Expect the missing identifier to preserve the saved login and show a retry message. Repeated starts must leave an active session alone. Simulate a real connection loss and use a different UUID on reconnect. A temporary failure must keep the account open and wait for a return to the app, restored network or **Reconnect**. A login declined without a known reason, or removal by the region, must keep the account open. Returning to the app or the network must not start another login. **Reconnect** or a relaunch does. Refused login details must close it. An offline launch must open only the session saved with the login. After a refusal or a request for a code, a launch must show the login form instead until the service accepts the login. The same applies when only the history file holds the refusal. Sign-out and cancellation during a reconnect must both hide it. The check passes the first 16 bytes of the app-specific SHA-256 digest through the C bridge and checks the engine’s initial and verification-code requests for the expected lowercase hexadecimal `id0`. It rejects the previous digest after a change. Sign-out must keep the saved login and stay offline on the next start until a one-tap login. If the store can’t record the sign-out, the session must still close with a warning. Forgetting must remove the login and close a session kept for recovery. Signing out just after a login fails must finish. That login tries port 9000 on this Mac with a made-up account, so nothing may listen there. No device, system Keychain, or outside login participates. Check legacy password migration, items saved without a sign-out mark, account and device changes, opt-out, expiry at exactly 30 days without renewal and trust kept through sign-out. The same avatar must keep its session ID through a refusal or a failed read of the saved login and get a new one after sign-out. Keep the values out of logs.

## Unsigned iPhone build

The `device` mode builds Debug and Release for generic iOS without signing, installing or connecting a phone. Only the device Debug build includes Second Life login.

The walkthrough checks both bundles for iOS arm64, version `0.1.0`, build `1` and no signature. Release must have no login or sample symbols. The Debug check requires calls to iOS login, offline restore, verification, inbox retrieval, history paging and clearing, reading position, polling, sending, retry, logout and sign-out. It checks calls to the vendor identifier API, hash helper and engine, the login address and the Keychain service and rejects sample and local login entry points. The walkthrough also requires the script to reject the disabled welcome screen in Debug from `b18d7f2`. Review the commands and exit codes in `walkthrough.log` for both builds and the expected rejection. Cleanup removes the bundles.

The simulator exercises the shared session with synthetic accounts. Inspecting device code cannot confirm service acceptance, actual delivery or performance on a phone.
