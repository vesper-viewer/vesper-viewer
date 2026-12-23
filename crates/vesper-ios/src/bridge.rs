// SPDX-License-Identifier: MPL-2.0

#[cfg(all(feature = "preview", any(target_abi = "sim", target_os = "linux")))]
mod local;

use std::ffi::{CStr, CString, c_char};
use vesper_core::{Conversations, Person};

#[derive(Default)]
struct Store {
    chats: Conversations,
    json: CString,
    #[cfg(all(feature = "preview", any(target_abi = "sim", target_os = "linux")))]
    local: Option<local::Session>,
}

impl Store {
    fn stop_typing(&mut self) {
        #[cfg(all(feature = "preview", any(target_abi = "sim", target_os = "linux")))]
        if let Some(session) = &mut self.local {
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
        #[cfg(all(feature = "preview", any(target_abi = "sim", target_os = "linux")))]
        connection: Option<&'a local::Connection>,
    }
    let snapshot = Snapshot {
        chats: store.chats.snapshot(),
        #[cfg(all(feature = "preview", any(target_abi = "sim", target_os = "linux")))]
        connection: store.local.as_ref().map(|session| &session.connection),
    };
    let bytes = serde_json::to_vec(&snapshot).expect("serializable chat snapshot");
    store.json = CString::new(bytes).expect("JSON escapes null characters");
    store.json.as_ptr()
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
unsafe extern "C" fn vesper_edit(store: &mut Store, text: *const u8, len: usize) {
    // SAFETY: Swift lends a UTF-8 buffer with at least len bytes for this call.
    let bytes = unsafe { std::slice::from_raw_parts(text, len) };
    store
        .chats
        .edit(String::from_utf8_lossy(bytes).into_owned());
    #[cfg(all(feature = "preview", any(target_abi = "sim", target_os = "linux")))]
    if let Some(session) = &mut store.local {
        session.typing(store.chats.active().filter(|chat| !chat.draft.is_empty()));
    }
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
        store
            .chats
            .record(active.peer.clone(), None, active.draft.clone(), now);
        store.chats.edit(String::new());
    }
}

#[cfg(all(test, feature = "preview", target_os = "linux"))]
mod tests;
