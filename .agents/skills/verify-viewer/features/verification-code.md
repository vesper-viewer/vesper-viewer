# Verify a challenged login on iPhone

Use only the fresh disposable simulator and output directory from [Walk through Cove](iphone.md). Run the [local chat walkthrough](local-chat.md) first. Keep the same Proof build and stop its region before starting this check. Leave TCP port 9443 and TCP and UDP port 9000 free on loopback. Use Python 3, OpenSSL and Docker Compose.

The test creates a temporary CA and trusts it **only in that simulator**. The device ID must match `$out/device` and be the only booted device. Never use a personal simulator or install the certificate on the host. Delete the simulator after the walkthrough, even if a test fails. Keep all test results private.

```sh
scripts/test-local-chat --mfa "$device" "$out"
for test in Certificate Challenge; do
  xcrun xcresulttool export attachments --path "$out/$test.xcresult" --output-path "$out/$test"
done
```

Both tests must run without skipping. Inspect all captures and the request summary.

- **Certificate** uses a leaf signed by the test CA for a different IP. Expect a connection error and no prompt. The server must observe a connection and zero HTTP requests.
- **Challenge** uses a matching certificate. Check the six-digit prompt. Five digits keep Verify disabled. The test checks visible leading zeros without attaching a completed code. Cancel returns to the empty form without a retry. Go Home during a second challenge. Returning must show the empty form without a retry. A refusal and a repeated challenge each end that attempt.
- The server expects eight initial requests and six answers. Only the three accepted answers start a real region login. The test cancels one after acceptance and checks the empty form on relaunch. The next attempt enters Chats. Type a Nearby draft, go Home and immediately return. Check that a fresh code is required. The server refuses that answer. Check that **return-refused** shows no chats. Enter the password again and answer the next challenge. Check the unsent draft in **verified-return**. Sign out and relaunch to check that the saved login is gone. Check all three server removals, offline records and capability removals.
- Debug and Release must still show unavailable sign-in when launched with `SIMCTL_CHILD_COVE_LOCAL=https`. The sample suite skips the two HTTPS tests and the local chat test. Each runs in its own walkthrough.

Remove the simulator using the iPhone guide. Confirm no test region, temporary CA files or listeners remain.
