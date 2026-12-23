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
void vesper_close(VesperStore *store);
void vesper_nearby(VesperStore *store);
void vesper_im(VesperStore *store, const char *id, const char *name);
void vesper_edit(VesperStore *store, const uint8_t *bytes, size_t length);
#ifdef COVE_PROOF
bool vesper_login(VesperStore *store, const char *username, const char *password, bool https);
bool vesper_needs_code(const VesperStore *store);
bool vesper_verify(VesperStore *store, const char *code);
void vesper_start_inbox(VesperStore *store);
bool vesper_poll(VesperStore *store);
void vesper_profile(VesperStore *store, uint64_t message);
void vesper_send(VesperStore *store);
void vesper_logout(VesperStore *store);
void vesper_sample(VesperStore *store, int64_t now, bool rosterOnly);
void vesper_preview_reply(VesperStore *store, int64_t now);
#endif
#pragma clang assume_nonnull end
