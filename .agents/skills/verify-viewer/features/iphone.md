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
xcodebuild -project iphone/Vesper.xcodeproj -scheme Vesper -configuration Proof \
  -destination "platform=iOS Simulator,id=$device" -derivedDataPath target/xcode \
  -parallel-testing-enabled NO -resultBundlePath "$out/Cove.xcresult" test
xcrun xcresulttool export attachments --path "$out/Cove.xcresult" --output-path "$out/screens"
```

Keep Simulator.app closed. After the run, even on failure, remove the device you created.

```sh
xcrun simctl shutdown "$device"
xcrun simctl delete "$device"
```

Check the test result and open every screenshot in `$out/screens`. The export manifest pairs each filename with its capture name.

- Check the welcome artwork and the notice that sign-in is unavailable.
- Check that Friends sits above the IMs. Opening the first IM clears its unread badge.
- Type an IM draft, switch to Nearby and type a different reply. Check the speaker labels, bubble shapes, keyboard and bottom tabs.
- Return through the friend row. Check that the IM draft survived and that the reply updates the recent conversation.
- Check empty and unavailable states. Confirm that repeating a message produces two bubbles. Start an IM from the roster and check multiline input and wrapping.

The Proof configuration enables simulator samples. Replies stay in memory. These checks cannot verify sign-in, engine delivery or OpenSimulator.
