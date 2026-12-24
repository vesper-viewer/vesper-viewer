# Walk through Cove

Follow the [simulator setup](../../../../README.md#iphone-simulator). Run these commands from the workspace root. Pick a supported iPhone device type from `xcrun simctl list devicetypes` if the installed runtime differs.

```sh
mkdir -p target/verification
out=$(mktemp -d "$PWD/target/verification/cove.XXXXXX")
git rev-parse HEAD > "$out/revision"
git status --short > "$out/status"
device=$(xcrun simctl create "Vesper-$$" com.apple.CoreSimulator.SimDeviceType.iPhone-17e)
echo "$device" > "$out/device"
xcrun simctl bootstatus "$device" -b
xcrun simctl spawn "$device" defaults write com.apple.keyboard.preferences AutomaticMinimizationEnabled -bool NO
xcodebuild -project iphone/Vesper.xcodeproj -scheme Vesper -configuration Proof \
  -destination "platform=iOS Simulator,id=$device" -derivedDataPath target/xcode \
  -jobs 2 -parallel-testing-enabled NO -resultBundlePath "$out/Cove.xcresult" test
xcrun xcresulttool export attachments --path "$out/Cove.xcresult" --output-path "$out/screens"
```

Keep Simulator.app closed. Complete the checks below before removing the device. Even on failure, remove only the device you created.

```sh
xcrun simctl shutdown "$device"
xcrun simctl delete "$device"
```

Check the test result and open every screenshot in `$out/screens`. The export manifest pairs each filename with its capture name.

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
- Check empty and unavailable states. Confirm that repeating a message produces two bubbles. Start an IM from the roster and check multiline input and wrapping.

The Proof configuration enables simulator samples. Replies stay in memory. The sample login accepts one made-up password and never contacts a server. Each test uses its own Keychain item. Never type a real password during these checks.

Build Debug and Release with the same simulator destination. For each build, launch once with `SIMCTL_CHILD_SIGN_IN_SAMPLE=ignored` and once with `SIMCTL_CHILD_COVE_SAMPLE=populated` using `xcrun simctl launch --terminate-running-process "$device" org.vesper-viewer.Vesper` after installation. Check that both launches show the unavailable welcome screen. Check version `0.1.0` and build `1` in all three app bundles.

The three integration tests skip during the sample run. Run the [local chat](local-chat.md) and [verification code](verification-code.md) walkthroughs in order before removing the device. Check Debug and Release again with `SIMCTL_CHILD_COVE_LOCAL=1`. The welcome screen must still show that sign-in is unavailable. These tests never use Second Life.

## Check the login identifier offline

Run `scripts/test-login-identity` on macOS. It compiles the Swift login state and identifier code with an in-memory login store and synthetic UUIDs. Expect the missing identifier to preserve the saved login and show a retry message. Repeated starts must leave an active session alone. Simulate a real connection loss and use a different UUID on reconnect. The check passes the first 16 bytes of the app-specific SHA-256 digest through the C bridge and checks the engine’s initial and verification-code requests for the expected lowercase hexadecimal `id0`. It rejects the previous digest after a change. Sign-out must keep the saved login and stay offline on the next start until a one-tap login. If the store can’t record the sign-out, the session must still close with a warning. Forgetting must remove the login and close a session kept for recovery. No device, system Keychain, or network login participates. Check legacy password migration, items saved without a sign-out mark, account and device changes, opt-out, expiry at exactly 30 days without renewal and trust kept through sign-out. Keep the values out of logs.

## Unsigned iPhone build

Only Debug for `iphoneos` connects to Second Life. Proof and the UI tests require the simulator. With the Rust `aarch64-apple-ios` target available, check the device build separately. Use a disposable toolchain copy if the target is missing. This check ends with the unsigned build. Signing, installation and physical device checks are separate.

```sh
for configuration in Debug Release; do
  xcodebuild -project iphone/Vesper.xcodeproj -scheme Vesper -configuration "$configuration" \
    -destination 'generic/platform=iOS' -derivedDataPath target/unsigned \
    -jobs 2 CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO CODE_SIGN_IDENTITY='' build || exit 1
done
products=target/unsigned/Build/Products
scripts/check-device-login "$products/Debug-iphoneos/Vesper.app"
xcrun vtool -show-build "$products/Release-iphoneos/Vesper.app/Vesper"
xcrun nm "$products/Release-iphoneos/Vesper.app/Vesper" | grep ' _vesper_'
```

Check both bundles for iOS arm64, version `0.1.0`, build `1` and no signature. Release must have no login or sample symbols. The Debug check requires calls to iOS login, verification, inbox retrieval, history paging and clearing, polling, sending, retry and logout. It checks calls to the vendor identifier API, hash helper and engine, the login address and the Keychain service and rejects sample and local login entry points. As a negative control, run the same script against Debug from `b18d7f2`. It must reject the disabled welcome screen.

The simulator exercises the shared session with synthetic accounts. Inspecting device code cannot confirm service acceptance, actual delivery or performance on a phone.
