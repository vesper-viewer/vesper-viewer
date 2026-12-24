// SPDX-License-Identifier: MPL-2.0

#[cfg(any(feature = "preview", feature = "ios-login"))]
mod session;

#[cfg(all(feature = "preview", target_os = "ios", not(target_abi = "sim")))]
compile_error!("Proof cannot run on an iPhone");

#[cfg(all(feature = "ios-login", target_abi = "sim"))]
compile_error!("Second Life sign-in cannot run in the simulator");

#[cfg(all(feature = "ios-login-proof", target_os = "ios"))]
compile_error!("The identity check runs only on the host");

use std::ffi::{CStr, CString, c_char};
use vesper_core::{Conversations, Person};

#[derive(Default)]
struct Store {
    chats: Conversations,
    json: CString,
    #[cfg(any(feature = "preview", feature = "ios-login"))]
    session: Option<session::Session>,
}

impl Store {
    fn stop_typing(&mut self) {
        #[cfg(any(feature = "preview", feature = "ios-login"))]
        if let Some(session) = &mut self.session {
            session.typing(None);
        }
    }
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn vesper_create() -> *mut Store {
    Box::into_raw(Box::default())
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
unsafe extern "C" fn vesper_destroy(store: *mut Store) {
    // SAFETY: Swift transfers its unique handle back once at deinit.
    drop(unsafe { Box::from_raw(store) });
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn vesper_snapshot(store: &mut Store) -> *const c_char {
    #[derive(serde::Serialize)]
    struct Snapshot<'a> {
        #[serde(flatten)]
        chats: vesper_core::Snapshot<'a>,
        #[cfg(any(feature = "preview", feature = "ios-login"))]
        connection: Option<&'a session::Connection>,
    }
    let snapshot = Snapshot {
        chats: store.chats.snapshot(),
        #[cfg(any(feature = "preview", feature = "ios-login"))]
        connection: store.session.as_ref().map(|session| &session.connection),
    };
    let bytes = serde_json::to_vec(&snapshot).expect("serializable chat snapshot");
    store.json = CString::new(bytes).expect("JSON escapes null characters");
    store.json.as_ptr()
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn vesper_earlier(store: &mut Store) {
    store.chats.earlier();
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn vesper_more_chats(store: &mut Store) {
    store.chats.more_chats();
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn vesper_close(store: &mut Store) {
    store.stop_typing();
    store.chats.close();
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn vesper_nearby(store: &mut Store) {
    store.stop_typing();
    store.chats.open(None);
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
unsafe extern "C" fn vesper_im(store: &mut Store, id: *const c_char, name: *const c_char) {
    // SAFETY: Both strings are borrowed from Swift for this call.
    let (id, name) = unsafe { (CStr::from_ptr(id), CStr::from_ptr(name)) };
    store.stop_typing();
    store.chats.open(Some(Person {
        id: id.to_string_lossy().into_owned(),
        name: name.to_string_lossy().into_owned(),
    }));
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
unsafe extern "C" fn vesper_edit(store: &mut Store, text: *const u8, len: usize) -> bool {
    // SAFETY: Swift lends a UTF-8 buffer with at least len bytes for this call.
    let bytes = unsafe { std::slice::from_raw_parts(text, len) };
    store
        .chats
        .edit(String::from_utf8_lossy(bytes).into_owned());
    #[cfg(any(feature = "preview", feature = "ios-login"))]
    if let Some(session) = &mut store.session {
        session.typing(store.chats.active().filter(|chat| !chat.draft.is_empty()));
    }
    store.chats.saving()
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn vesper_reading(store: &mut Store, message: u64) -> bool {
    store.chats.reading((message != 0).then_some(message));
    store.chats.saving()
}

#[cfg(all(feature = "preview", target_abi = "sim"))]
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn vesper_sample_history(store: &mut Store, now: i64) {
    crate::preview::populate_history(&mut store.chats, now);
}

#[cfg(all(feature = "preview", target_abi = "sim"))]
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn vesper_sample_exchange(store: &mut Store, now: i64, step: u8) {
    crate::preview::exchange(&mut store.chats, now, step);
}

#[cfg(all(feature = "preview", target_abi = "sim"))]
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn vesper_sample(store: &mut Store, now: i64, roster_only: bool) {
    crate::preview::populate(&mut store.chats, now, roster_only);
}

#[cfg(all(feature = "preview", target_abi = "sim"))]
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn vesper_preview_reply(store: &mut Store, now: i64) {
    if let Some(active) = store.chats.snapshot().active {
        let nearby = active.peer.is_none();
        let sent = store.chats.accepted(now);
        store.chats.settle(sent, true);
        if !store.chats.snapshot().friends.is_empty() {
            store.chats.update_friend(vesper_core::Friend {
                person: Person {
                    id: "101".into(),
                    name: "Theo Lake".into(),
                },
                online: nearby,
                resolved: true,
            });
        }
    }
}

#[cfg(all(test, feature = "preview", target_os = "linux"))]
mod tests;

#[cfg(all(feature = "ios-login-proof", target_os = "macos"))]
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
unsafe extern "C" fn vesper_check_id0(id0: *const [u8; 16], expected_hex: *const c_char) -> bool {
    // SAFETY: The host check lends 16 bytes and a null-terminated string for this call.
    let (id0, expected) = unsafe { (*id0, CStr::from_ptr(expected_hex)) };
    expected
        .to_str()
        .is_ok_and(|hex| vesper_engine::ios_login_proof(id0, hex))
}
