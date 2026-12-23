# Verify a challenged login on iPhone

Use only the fresh disposable simulator and output directory from [Walk through Cove](iphone.md). Run the [local chat walkthrough](local-chat.md) first. Keep the same Proof build and stop its region before starting this check. Leave TCP port 9443 and TCP and UDP port 9000 free on loopback. Use Python 3, OpenSSL and Docker Compose.

The test creates a temporary CA and trusts it **only in that simulator**. The device ID must match `$out/device` and be the only booted device. Never use a personal simulator or install the certificate on the host. Delete the simulator after the walkthrough, even if a test fails. Keep all test results private.

```sh
scripts/test-local-chat --mfa "$device" "$out"
for test in Certificate Challenge; do
  xcrun xcresulttool export attachments --path "$out/$test.xcresult" --output-path "$out/$test"
done
```

Both tests must run without skipping. Inspect all captures and the request summary. Home exercises app switching. Pausing the region exercises a network timeout. Neither establishes how long iOS will suspend the app or keep its connection alive.

- **Certificate** uses a leaf signed by the test CA for a different IP. Expect a connection error and no prompt. The server must observe a connection and zero HTTP requests.
- **Challenge** uses a matching certificate. Check the six-digit prompt. Five digits keep Verify disabled. The test checks visible leading zeros without attaching a completed code. Cancel returns to the empty form without a retry. A refusal and a repeated challenge each end that attempt.
- Expect ten initial requests and seven answers. Cancel the first accepted login before showing Chats. During the next challenge, switch apps both before typing and after five digits. Finish that same challenge. Enter a Nearby draft, switch twice and check **verified-return**. Send it and check the accessible region acknowledgement. The harness then pauses its own disposable region. Send an IM and a Nearby message during the pause and leave a different draft in each. Check **im-pending** and **nearby-pending** for readable muted bubbles without status captions. Wait for a real timeout. Before a manual retry, it asks the region to remove the stale session and checks for the removal. Check that one automatic login starts, its refusal hides chats and leaves **Sign out** available in **reconnect-refused**, and a manual login restores the Nearby draft and the first message. The server checks the original grant on reconnect and challenges again. Check that **verified** shows two Bea Sea entries, Zoë Moon and Unknown. The account field must never replace the display name.
- In both **nearby-retry** and **im-retry**, check one Retry control under the unconfirmed message and no automatic resend or warning. Tap Retry, check the warning about a possible duplicate, cancel and verify the original message and current draft. Confirm on the next attempt. In **nearby-accepted** and **im-accepted**, check one regular bubble, an accessible receipt, no Retry control and the untouched draft. The offline recipient can produce a separate System reply.
- This walkthrough selects the disposable picture region. It uses each synthetic account’s ID as its image ID. The loopback server uses `sips` for two JPEG 2000 test images. In **picture-unresolved**, all four names start as Unknown. The server waits for a picture request before resolving names. Check that the first friend changes in **picture-fallback** while the images are still pending. In **verified**, the first Bea Sea should have an orange picture with a white stripe and the second a cyan picture with the opposite stripe. Zoë Moon gets a missing asset response and Unknown has no image ID. Check their fallback artwork and all four presence dots. Both picture requests must complete without opening a profile.
- Leave **Remember this device for 30 days** on for the first acceptance. Switch it off for the manual retry. The server ends the session. Switching apps must keep the disconnect notice. Relaunch and check the switch is still off and no grant arrived. Turn it on and verify. After another server disconnect, relaunch and expect automatic login with the new grant and no prompt. Sign out and relaunch. Check the empty form and a new challenge with no saved grant. Verify five server removals and no extra logins.
- On the simulator, Debug and Release must still show unavailable sign-in when launched with `SIMCTL_CHILD_COVE_LOCAL=https`. The sample suite skips the two HTTPS tests and the local chat test. Each runs in its own walkthrough.

Remove the simulator using the iPhone guide. Confirm no test region, temporary CA files or listeners remain.
