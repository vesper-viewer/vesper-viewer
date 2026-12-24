# Check local chat

Use Python 3, Docker with Compose and rustup. The script selects the toolchain in `rust-toolchain.toml`. Run from the viewer root. The first build downloads OpenSimulator and its dependencies. The test uses the region definition from the exact engine commit in Cargo.lock. Each run creates a separate Compose project and two synthetic accounts. For each session, check the region log for the same avatar ID going offline, root agent removal and capability removal. Check that the command tears down its containers and image. Keep the logs and test attachments private.

## Two clients on Linux

Run `scripts/test-local-chat`. Both clients call the same bridge as the iPhone inside a region with networking disabled. Look for Nearby and IM messages twice in each direction, matching avatar IDs, typing and region acknowledgements. Check that Ben’s profile matches the Nearby speaker. The test adds a second speaker to the local model with Ben’s name and an unknown ID. Switching between them must show the real profile only for Ben and an unavailable result for the other ID. The test stages a missing acknowledgement in each chat, taps Retry twice through the bridge and retries once more after acknowledgement. The peer must receive one copy followed by the independent draft. The original bubble must keep its ID. The test also checks drafts, an oversized message, a final send at logout, the offline System reply and a rejected login. Ada signs out with a profile request in flight. Check that her next session restores the IM preview including the System reply, without Nearby messages, drafts or profile data. The region must remove both sessions.

A region can remove an avatar without confirming sign-out to the client. In that case the app must warn that confirmation was missing. A region acknowledgement never proves delivery to a person.

## Friends and offline IMs on Linux

After the ordinary check removes its region, run `scripts/test-local-chat --friends`. The pinned engine supplies a disposable friends database and an in-memory store for OpenSimulator’s offline message module. This does not check durable storage on a grid.

- Ben sees Ada offline and sends two identical IMs. Check both storage notices. Cancel Ada’s first login after the region accepts it. Check that the store received no request for Ada. When Ada signs in again, Ben’s draft must survive the presence changes.
- Match the roster ID to the IM sender. Check two unread messages with distinct IDs, the same text and nonzero Unix timestamps. Leave a draft and take Ada offline. Ben sends a third IM. Try to reconnect with a wrong password. Check that the failed login exposes no recent or open chat. Retry as Ada on the same client and check that the draft and two original messages survive alongside the new one. Check that opening a second connection fails while the first is active or connecting. Sign out and use a fresh client. Check the three original messages in the same order with the same IDs, followed by just one new live message. Only the new one is unread. No draft should return. Expect retrieval counts of 2, 1 and 0 for Ada and all five sessions removed.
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
- After each sign-out and relaunch, check that the form offers the account that just signed out and stays offline. The test signs in with one tap to return to that account and replaces the username to switch.
- Check that the same friend is online, the original preview is back and there are zero unread IMs after signing back in. Check the Welcome Area label and Ben’s speaker name. In **local-nearby** and **local-im**, check the regular outgoing color and no sending or receipt caption. Both outgoing bubbles must expose Received by region to accessibility.
- Compare **local-nearby** and **local-im** with the terminal transcript. Ben receives the original `/me waves nearby` and `/me smiles` exactly once. Both directions appear in italics without the command in Cove. The speaker menu still belongs to Ben. Check that his possessive action includes his name in **local-im** and **local-recent**. After switching accounts and relaunching, check italic *returns* in **history-return** and the action bubbles beside the two ordinary messages in **history-restored**.
- Tap Ben’s name. Check **View Profile** and **Send IM**. The profile must show Ben’s name and the creation date from the region. Check the draft in **local-profile-dismissed** after closing the sheet.
- Check that **Send IM** opens both stored messages without sending in **local-im-restored**. Leave an IM draft, return to Nearby and reopen the IM from Ben’s name. Open Ben again from Friends and check the same IM draft.
- Press Home and return. Check the same two IMs and unsent draft in **local-returned**, then both previous messages and the Nearby draft in **local-nearby-returned**.
- Go Home and immediately return. In **local-quick-return**, check the same IM draft and no new messages. Send the draft. Check Ben’s reply and the recent IM. Ben signs out after replying. Check his offline indicator and zero online friends in **local-recent**. Check the saved account and no chats in **local-signed-out** and **local-relaunched**.
- Cancel another held login and check that no history is visible. Log in as Ben. **history-other-account** must show an empty inbox. Send an IM to offline Ada, sign out, relaunch and log in as Ada. Check one unread IM in **history-return**. Open the recent row. In **history-restored**, check the original pair, the acknowledged send, its reply and the new offline IM in order. The Nearby conversation and unsent drafts must be absent.
- Tap **Clear DM history** in Chats. Inspect **history-confirm**. Cancel, reopen and check the pair. Confirm on the next try. Check the empty Chats list in **history-cleared**. Sign out, relaunch and check the empty thread from Friends in **history-cleared-return**. Sign in as Ben with the Proof history directory unavailable. **history-unavailable** must warn that new messages won’t be saved, without a misleading empty inbox or a delete button. Relaunch normally and check his original outgoing message in **history-other-return**. Sign out, tap **Forget saved login** and relaunch to the empty form.

Expect four retrievals for Ada with counts of 2, 0, 1 and 0, and four empty retrievals for Ben. Check exactly six removals of Ada and four of Ben. Switching apps causes no extra session. Follow the iPhone guide to remove the device. Do not use a real account.

## Local storage

Run `cargo test --locked -p vesper-core --test history`. Check that the tests cover paging through older conversations and messages, identical names and content, unread counts, interrupted sends, late receipts after clearing, storage failure and account isolation. A locked or damaged database must produce a visible warning in the snapshot and leave the previous file intact. Nearby and draft text must be absent from storage.

On Linux the first-open test limits file size for a child process. After the limit is gone, signing in again must create usable history without removing an existing database. Run `cargo test --locked -p vesper-ios --all-features a_dm_survives` to exercise region entry, a live DM and a disconnect in the same poll. Accept the next connection as the same avatar and verify both messages survive a fresh read.
