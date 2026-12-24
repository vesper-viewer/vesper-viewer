// SPDX-License-Identifier: MPL-2.0
#include <stdint.h>
#include <stdbool.h>
#include <stddef.h>

#pragma clang assume_nonnull begin
typedef struct VesperStore VesperStore;

// One owner, confined to the main actor. Destroy once after the last call.
VesperStore *vesper_create(void);
void vesper_destroy(VesperStore *store);
// Copy before the next call or destruction. All string arguments borrow Swift UTF-8.
const char *vesper_snapshot(VesperStore *store);
void vesper_earlier(VesperStore *store);
void vesper_more_chats(VesperStore *store);
void vesper_close(VesperStore *store);
void vesper_nearby(VesperStore *store);
void vesper_im(VesperStore *store, const char *id, const char *name);
// False once saving has failed. The snapshot then holds a warning. Also for reading.
bool vesper_edit(VesperStore *store, const uint8_t *bytes, size_t length);
// The last message in view, or zero to follow the newest.
bool vesper_reading(VesperStore *store, uint64_t message);
#if defined(COVE_DEVICE)
bool vesper_login_ios(VesperStore *store, const char *username, const char *password, const uint8_t id0[16], const char *remembered, bool reconnect);
bool vesper_resume_ios(VesperStore *store, const char *directory, const char *avatar, const char *session);
#elif defined(COVE_PROOF)
bool vesper_login(VesperStore *store, const char *username, const char *password, bool https, const char *remembered, bool reconnect);
bool vesper_resume(VesperStore *store, const char *directory, const char *avatar, const char *session, bool https);
#endif
#if defined(COVE_PROOF) || defined(COVE_DEVICE)
// Whether two usernames log in to the same account, however they are typed.
bool vesper_same_account(const char *a, const char *b);
// Keep a refused session closed at later launches until a login succeeds. False if that can’t be saved or a newer session replaced it.
bool vesper_withhold(const VesperStore *store, const char *directory, const char *avatar, const char *session);
int64_t vesper_take_trust(VesperStore *store, uint8_t *output, size_t capacity);
bool vesper_needs_code(const VesperStore *store);
bool vesper_verify(VesperStore *store, const char *code);
// The session ID saved with the login. Another ID deletes the drafts, Nearby and places on disk.
void vesper_start_inbox(VesperStore *store, const char *directory, const char *session);
void vesper_clear_history(VesperStore *store);
bool vesper_poll(VesperStore *store);
// Borrowed until the next store call. Copy the bytes before releasing the ticket.
typedef struct {
    const uint8_t *_Nullable bytes;
    size_t length;
    bool pending;
} VesperPicture;
VesperPicture vesper_picture(VesperStore *store, const char *id, uint64_t ticket);
void vesper_forget_picture(VesperStore *store, uint64_t ticket);
void vesper_profile(VesperStore *store, uint64_t message);
void vesper_send(VesperStore *store);
void vesper_retry(VesperStore *store, uint64_t ticket);
void vesper_logout(VesperStore *store);
// False if drafts or Nearby are still on disk. No later session can restore them.
bool vesper_sign_out(VesperStore *store);
#endif
#ifdef COVE_IDENTITY_TEST
bool vesper_check_id0(const uint8_t id0[16], const char *expected_hex);
#endif
#ifdef COVE_PROOF
void vesper_sample(VesperStore *store, int64_t now, bool rosterOnly);
void vesper_preview_reply(VesperStore *store, int64_t now);
void vesper_sample_history(VesperStore *store, int64_t now);
void vesper_sample_exchange(VesperStore *store, int64_t now, uint8_t step);
#endif
#pragma clang assume_nonnull end
