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
- Reject a login and relaunch. Check that the form is empty. Accept a login and relaunch. Check that the sample session opens without a tap.
- Tap **Sign out**. Check that the session closes and the form stays empty both immediately and after relaunch.
- Cancel a pending login before choosing **Finish sample login**. Check that the late session closes and the app saves nothing. Cancel automatic login, enter another sample account and confirm that the new username appears on relaunch.
- Check that Friends sits above the IMs. Opening the first IM clears its unread badge.
- Type an IM draft, switch to Nearby and type a different reply. Check the speaker labels, bubble shapes, keyboard and bottom tabs.
- Return through the friend row. Check that the IM draft survived and that the reply updates the recent conversation.
- Check empty and unavailable states. Confirm that repeating a message produces two bubbles. Start an IM from the roster and check multiline input and wrapping.

The Proof configuration enables simulator samples. Replies stay in memory. The sample login accepts one made-up password and never contacts a server. Each test uses its own Keychain item. Never type a real password during these checks.

Build Debug and Release with the same simulator destination. For each build, launch once with `SIMCTL_CHILD_SIGN_IN_SAMPLE=ignored` and once with `SIMCTL_CHILD_COVE_SAMPLE=populated` using `xcrun simctl launch --terminate-running-process "$device" org.vesper-viewer.Vesper` after installation. Check that both launches show the unavailable welcome screen. Check version `0.1.0` and build `1` in all three app bundles.

The three integration tests skip during the sample run. Run the [local chat](local-chat.md) and [verification code](verification-code.md) walkthroughs in order before removing the device. Check Debug and Release again with `SIMCTL_CHILD_COVE_LOCAL=1`. The welcome screen must still show that sign-in is unavailable. These tests never use Second Life.

## Unsigned iPhone build

With the Rust `aarch64-apple-ios` target available, check the device build separately. Use a disposable toolchain copy if the target is missing. Keep signing off. Do not install or run the app on a device.

```sh
xcodebuild -project iphone/Vesper.xcodeproj -scheme Vesper -configuration Release \
  -destination 'generic/platform=iOS' -derivedDataPath target/unsigned \
  -jobs 2 CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO CODE_SIGN_IDENTITY='' build
app=target/unsigned/Build/Products/Release-iphoneos/Vesper.app
xcrun vtool -show-build "$app/Vesper"
xcrun lipo -archs "$app/Vesper"
```

Expect the iOS platform, arm64 and no signature. This build cannot establish device behavior or performance.
