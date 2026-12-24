// SPDX-License-Identifier: MPL-2.0

use super::{CStr, SendId, Store, Uuid, c_char};
use std::collections::HashMap;
use vesper_engine::PictureError;

#[derive(Default)]
pub(super) struct Pictures(HashMap<u64, Fetch>);

struct Fetch {
    avatar: Uuid,
    request: SendId,
    result: Option<Vec<u8>>,
}

impl Pictures {
    pub(super) fn finish(&mut self, avatar: Uuid, request: SendId, image: Option<Vec<u8>>) {
        if let Some(fetch) = self
            .0
            .values_mut()
            .find(|f| f.avatar == avatar && f.request == request)
        {
            fetch.result = Some(image.unwrap_or_default());
        }
    }
}

#[repr(C)]
struct Picture {
    bytes: *const u8,
    length: usize,
    pending: bool,
}

const MISSING: Picture = Picture {
    bytes: std::ptr::null(),
    length: 0,
    pending: false,
};
const LOADING: Picture = Picture {
    pending: true,
    ..MISSING
};

// A visible row keeps the same ticket until it consumes the result or leaves the viewport.
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
unsafe extern "C" fn vesper_picture(store: &mut Store, id: *const c_char, ticket: u64) -> Picture {
    let Some(session) = &mut store.session else {
        return MISSING;
    };
    if session.cancelled || session.connection.region.is_none() {
        return MISSING;
    }
    // SAFETY: Swift lends a null-terminated avatar ID for this call.
    let Some(avatar) = unsafe { CStr::from_ptr(id) }
        .to_str()
        .ok()
        .and_then(|s| Uuid::parse_str(s).ok())
    else {
        return MISSING;
    };
    if avatar.is_nil() || session.avatar.is_none_or(|owner| owner == avatar) {
        return MISSING;
    }
    if session.inbox_pending {
        return LOADING;
    }
    let pictures = &mut session.pictures.0;
    if let Some(fetch) = pictures.get(&ticket) {
        if fetch.avatar != avatar {
            return MISSING;
        }
        return match &fetch.result {
            None => LOADING,
            Some(data) if data.is_empty() => MISSING,
            Some(data) => Picture {
                bytes: data.as_ptr(),
                length: data.len(),
                pending: false,
            },
        };
    }
    if pictures.len() >= 4 {
        return LOADING;
    }
    let result = match session.client.request_friend_picture(avatar) {
        Err(PictureError::NotFriend) if store.chats.has_direct_messages(&avatar.to_string()) => {
            session.client.request_im_picture(avatar)
        }
        result => result,
    };
    match result {
        Ok(request) => {
            pictures.insert(
                ticket,
                Fetch {
                    avatar,
                    request,
                    result: None,
                },
            );
            LOADING
        }
        Err(PictureError::Busy) => LOADING,
        Err(_) => MISSING,
    }
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn vesper_forget_picture(store: &mut Store, ticket: u64) {
    if let Some(session) = &mut store.session {
        session.pictures.0.remove(&ticket);
    }
}
