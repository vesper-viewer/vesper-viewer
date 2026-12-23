# Check local chat

Use Python 3, Docker with Compose and rustup. The script selects the toolchain in `rust-toolchain.toml`. Run from the viewer root. The first build downloads OpenSimulator and its dependencies. The test uses the region definition from the exact engine commit in Cargo.lock. Each run creates a separate Compose project and two synthetic accounts. For each session, check the region log for the same avatar ID going offline, root agent removal and capability removal. Check that the command tears down its containers and image. Keep the logs and test attachments private.

## Two clients on Linux

Run `scripts/test-local-chat`. Both clients call the same bridge as the iPhone inside a region with networking disabled. Look for Nearby and IM messages twice in each direction, matching avatar IDs, typing and region acknowledgements. Check that Ben’s profile matches the Nearby speaker. The test adds a second speaker to the local model with Ben’s name and an unknown ID. Switching between them must show the real profile only for Ben and an unavailable result for the other ID. The test stages a missing acknowledgement in each chat, taps Retry twice through the bridge and retries once more after acknowledgement. The peer must receive one copy followed by the independent draft. The original bubble must keep its ID. The test also checks drafts, an oversized message, a final send at logout, the offline System reply and a rejected login. Ada signs out with a profile request in flight. Check that her next session starts without old messages, drafts or profile data and that the region removes both sessions.

A region can remove an avatar without confirming sign-out to the client. In that case the app must warn that confirmation was missing. A region acknowledgement never proves delivery to a person.

## Friends and offline IMs on Linux

After the ordinary check removes its region, run `scripts/test-local-chat --friends`. The pinned engine supplies a disposable friends database and an in-memory store for OpenSimulator’s offline message module. This does not check durable storage on a grid.

- Ben sees Ada offline and sends two identical IMs. Check both storage notices. Cancel Ada’s first login after the region accepts it. Check that the store received no request for Ada. When Ada signs in again, Ben’s draft must survive the presence changes.
- Match the roster ID to the IM sender. Check two unread messages with distinct IDs, the same text and nonzero Unix timestamps. Leave a draft and take Ada offline. Ben sends a third IM. Try to reconnect with a wrong password. Check that the failed login exposes no recent or open chat. Retry as Ada on the same client and check that the draft and two original messages survive alongside the new one. Check that opening a second connection fails while the first is active or connecting. Sign out and use a fresh client. Only the new live message should arrive. Expect retrieval counts of 2, 1 and 0 for Ada and all five sessions removed.
- The regular bridge tests also check equal labels with separate IDs, display and account names, an unavailable list versus an empty one, zero as an unknown timestamp, sender kinds and unconfirmed retrieval. An unconfirmed request does not prove the inbox is empty.

## One iPhone simulator and one terminal client

Use the single booted device and output directory from [Walk through Cove](iphone.md). Keep Simulator.app closed. The Mac Compose override publishes TCP and UDP only at 127.0.0.1 on port 9000. Leave that port free. Use a fresh build directory for this checkout.

```sh
xcodebuild -project iphone/Vesper.xcodeproj -scheme Vesper -configuration Proof \
  -destination "platform=iOS Simulator,id=$device" -derivedDataPath target/xcode \
  -jobs 2 -parallel-testing-enabled NO build-for-testing
scripts/test-local-chat --iphone "$device" "$out"
xcrun xcresulttool export attachments --path "$out/LocalChat.xcresult" --output-path "$out/local"
```

The script runs the pinned engine’s terminal client as Ben. Ben sends two identical IMs before Ada signs in. The UI test launches Proof with `COVE_LOCAL=1`, logs in as Ada and sends one Nearby message and one IM. Ben must see exactly those two messages from the same avatar and reply to each. Verify the test ran without skips and open each capture.

- Check the local login label. On the first attempt, `COVE_HOLD_LOGIN=1` holds the successful result until the test taps **Cancel** and **Finish local login**. Chat stays hidden in **local-cancelling** and **local-cancelled**. Check the empty form after relaunch in **local-cancel-relaunched**. This attempt must not retrieve messages.
- Sign in again using the dotted name `Ada.Resident`. Press Home twice during the held login and return to **local-pending**. Finish once. Wait for the region to resolve the online friend’s display name to Ben Resident. Check two unread messages. Open Ben in Friends. Check both stored messages in **local-stored**, return to Chats and check that the unread count falls to zero. Sign out.
- Check that the same friend is online and there are no recent IMs on reconnect. Check the Welcome Area label and Ben’s speaker name. In **local-nearby** and **local-im**, check the regular outgoing color and no sending or receipt caption. Both outgoing bubbles must expose Received by region to accessibility.
- Tap Ben’s name. Check **View Profile** and **Send IM**. The profile must show Ben’s name and the creation date from the region. Check the draft in **local-profile-dismissed** after closing the sheet.
- Check that **Send IM** opens an empty thread without sending in **local-im-empty**. Leave an IM draft, return to Nearby and reopen the IM from Ben’s name. Open Ben again from Friends and check the same IM draft.
- Press Home and return. Check the same empty IM and unsent draft in **local-returned**, then both previous messages and the Nearby draft in **local-nearby-returned**.
- Go Home and immediately return. In **local-quick-return**, check the same IM draft and no new messages. Send the draft. Check Ben’s reply and the recent IM. Ben signs out after replying. Check his offline indicator and zero online friends in **local-recent**. Check the empty login form in **local-signed-out** and **local-relaunched**.

Expect two retrievals for Ada with counts of 2 and 0. Check exactly three removals of Ada and one of Ben. Switching apps causes no extra session. Follow the iPhone guide to remove the device. Do not use a real account.
