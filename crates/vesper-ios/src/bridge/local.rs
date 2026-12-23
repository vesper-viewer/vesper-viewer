// SPDX-License-Identifier: MPL-2.0

use super::{CStr, Store, c_char};
use std::{
    collections::HashMap,
    sync::mpsc::{Receiver, Sender, TryRecvError, channel},
    time::{SystemTime, UNIX_EPOCH},
};
use vesper_core::{Conversation, Conversations, Pending, Person, Source};
use vesper_engine::{
    Client, CloseReason, Conversation as Target, Credentials, Event, LoginError, SendId, Speaker,
    SpeakerKind, Uuid,
};

#[derive(Default, serde::Serialize)]
pub(super) struct Connection {
    region: Option<String>,
    closed: bool,
    warning: Option<&'static str>,
    profile: Option<Selection>,
}

#[derive(serde::Serialize)]
struct Selection {
    id: String,
    #[serde(flatten)]
    state: ProfileState,
}

#[derive(serde::Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
enum ProfileState {
    Loading {
        #[serde(skip)]
        request: SendId,
    },
    Ready {
        about: Option<String>,
        #[serde(rename = "bornOn")]
        born_on: Option<String>,
    },
    Unavailable,
}

enum LoginStep {
    Challenge(Sender<String>),
    Finished(Option<&'static str>),
}

fn ask_for_code(steps: &Sender<LoginStep>) -> Result<String, LoginError> {
    let (reply, code) = channel();
    steps
        .send(LoginStep::Challenge(reply))
        .map_err(|_| LoginError::Cancelled)?;
    code.recv().map_err(|_| LoginError::Cancelled)
}

pub(super) struct Session {
    pub(super) connection: Connection,
    client: std::sync::Arc<Client>,
    login: Option<Receiver<LoginStep>>,
    reply: Option<Sender<String>>,
    cancelled: bool,
    events: Receiver<Event>,
    pending: HashMap<SendId, Pending>,
    typing: Option<Target>,
}

fn target(chat: &Conversation) -> Option<Target> {
    match &chat.peer {
        None => Some(Target::Nearby),
        Some(peer) => Uuid::parse_str(&peer.id).ok().map(Target::Im),
    }
}

fn people(to: Target, speaker: Speaker) -> (Option<Person>, Person) {
    let peer = match to {
        Target::Nearby => None,
        Target::Im(id) => Some(Person {
            id: id.to_string(),
            name: speaker.name.clone(),
        }),
    };
    (
        peer,
        Person {
            id: speaker.id.to_string(),
            name: speaker.name,
        },
    )
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

impl Session {
    fn start(credentials: Credentials, https: bool) -> Self {
        let (client, events) = Client::new();
        let (send, login) = channel();
        let client = std::sync::Arc::new(client);
        let worker = client.clone();
        std::thread::spawn(move || {
            let result = if https {
                worker.log_in_with_mfa("https://127.0.0.1:9443/", credentials, || {
                    ask_for_code(&send)
                })
            } else {
                worker.log_in("http://127.0.0.1:9000/", credentials)
            };
            let warning = match result {
                Ok(_) => None,
                Err(LoginError::Rejected { .. }) if https => {
                    Some("Local login refused. Check your login details.")
                }
                Err(LoginError::Rejected { .. }) => {
                    Some("Local login refused. Check your name and password.")
                }
                Err(LoginError::MfaRequired) if https => {
                    Some("Another code was requested. Log in again.")
                }
                Err(LoginError::Request(_)) if https => {
                    Some("Couldn’t connect. Check the local server and its certificate.")
                }
                Err(_) => Some("Couldn’t connect to the local simulator."),
            };
            let _ = send.send(LoginStep::Finished(warning));
        });
        Self {
            client,
            login: Some(login),
            reply: None,
            cancelled: false,
            events,
            connection: Connection::default(),
            pending: HashMap::new(),
            typing: None,
        }
    }

    pub(super) fn typing(&mut self, chat: Option<&Conversation>) {
        let next = chat.and_then(target);
        if self.typing == next {
            return;
        }
        if let Some(previous) = self.typing.take() {
            let _ = self.client.set_typing(previous, false);
        }
        if let Some(to) = next
            && self.client.set_typing(to, true).is_ok()
        {
            self.typing = Some(to);
        }
    }

    fn poll(&mut self, chats: &mut Conversations) -> bool {
        if let Some(login) = &self.login {
            let warning = match login.try_recv() {
                Err(TryRecvError::Empty) => return false,
                Ok(LoginStep::Challenge(reply)) => {
                    if !self.cancelled {
                        self.reply = Some(reply);
                    }
                    return true;
                }
                Ok(LoginStep::Finished(warning)) => warning,
                _ => Some("Couldn’t connect to the local simulator."),
            };
            self.login = None;
            if warning.is_some() {
                self.connection = Connection {
                    profile: None,
                    region: None,
                    closed: true,
                    warning,
                };
                return true;
            }
        }
        let mut changed = false;
        for event in self.events.try_iter() {
            changed = true;
            match event {
                Event::Active { region } => self.connection.region = Some(region),
                Event::Message {
                    conversation,
                    from,
                    text,
                } => {
                    let source = match from.kind {
                        SpeakerKind::Avatar => Source::Avatar,
                        SpeakerKind::Object => Source::Object,
                        SpeakerKind::System => Source::System,
                    };
                    let (peer, sender) = people(conversation, from);
                    chats.receive(peer, sender, text, now(), source);
                }
                Event::Typing {
                    conversation,
                    from,
                    typing,
                } => {
                    let (peer, sender) = people(conversation, from);
                    chats.typing(peer, sender, typing);
                }
                Event::Acknowledged(id) | Event::Unconfirmed(id) => {
                    if let Some(pending) = self.pending.remove(&id) {
                        chats.settle(pending, matches!(event, Event::Acknowledged(_)));
                    }
                }
                Event::Profile {
                    request,
                    avatar,
                    result,
                } => {
                    if let Some(selection) = &mut self.connection.profile
                        && selection.id == avatar.to_string()
                        && matches!(selection.state, ProfileState::Loading { request: expected } if request == expected)
                    {
                        selection.state = match result {
                            Ok(profile) => ProfileState::Ready {
                                about: profile.about,
                                born_on: profile.born_on,
                            },
                            Err(_) => ProfileState::Unavailable,
                        };
                    }
                }
                Event::Closed(reason) => {
                    chats.disconnected();
                    self.typing = None;
                    let warning = match reason {
                        CloseReason::LoggedOut => None,
                        CloseReason::LogoutUnconfirmed => {
                            Some("The region didn’t confirm sign-out.")
                        }
                        CloseReason::TimedOut => Some("The region stopped responding."),
                        CloseReason::Unreachable => Some("Couldn’t enter the region."),
                        CloseReason::Kicked(_) | CloseReason::ClosedBySimulator => {
                            Some("The region ended your session.")
                        }
                    };
                    self.connection = Connection {
                        profile: None,
                        region: None,
                        closed: true,
                        warning,
                    };
                }
            }
        }
        changed
    }
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn vesper_login(
    store: &mut Store,
    username: *const c_char,
    password: *const c_char,
    https: bool,
) -> bool {
    if store.local.is_some() {
        return false;
    }
    // SAFETY: Swift lends both null-terminated strings until this call returns.
    let (username, password) = unsafe { (CStr::from_ptr(username), CStr::from_ptr(password)) };
    let username = username.to_string_lossy();
    let mut names = username.split_whitespace();
    let Some(first) = names.next() else {
        return false;
    };
    let last = names.next().unwrap_or("Resident");
    if names.next().is_some() {
        return false;
    }
    store.local = Some(Session::start(
        Credentials {
            first_name: first.into(),
            last_name: last.into(),
            password: password.to_string_lossy().into_owned(),
        },
        https,
    ));
    true
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
pub(super) extern "C" fn vesper_needs_code(store: &Store) -> bool {
    store
        .local
        .as_ref()
        .is_some_and(|session| session.reply.is_some())
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn vesper_verify(store: &mut Store, code: *const c_char) -> bool {
    // SAFETY: Swift lends a null-terminated string until this call returns.
    let bytes = unsafe { CStr::from_ptr(code) }.to_bytes();
    if bytes.len() != 6 || !bytes.iter().all(u8::is_ascii_digit) {
        return false;
    }
    store
        .local
        .as_mut()
        .and_then(|session| session.reply.take())
        .is_some_and(|reply| {
            reply
                .send(String::from_utf8_lossy(bytes).into_owned())
                .is_ok()
        })
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
pub(super) extern "C" fn vesper_poll(store: &mut Store) -> bool {
    store
        .local
        .as_mut()
        .is_some_and(|s| s.poll(&mut store.chats))
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
pub(super) extern "C" fn vesper_send(store: &mut Store) {
    let Some(session) = &mut store.local else {
        return;
    };
    session.poll(&mut store.chats);
    let Some(active) = store.chats.active() else {
        return;
    };
    if active.draft.trim().is_empty() {
        return;
    }
    let Some(to) = target(active) else {
        store
            .chats
            .rejected("Couldn’t identify the recipient.".into());
        return;
    };
    session.typing(None);
    match session.client.send(to, &active.draft) {
        Ok(id) => {
            session.pending.insert(id, store.chats.accepted(now()));
        }
        Err(error) => store.chats.rejected(format!("Not sent, {error}.")),
    }
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
pub(super) extern "C" fn vesper_logout(store: &mut Store) {
    if let Some(session) = &mut store.local {
        session.typing(None);
        session.client.log_out();
        session.cancelled = true;
        session.reply = None;
    }
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
pub(super) extern "C" fn vesper_profile(store: &mut Store, message: u64) {
    let Some(session) = &mut store.local else {
        return;
    };
    session.typing(None);
    session.connection.profile = store.chats.nearby_avatar(message).map(|speaker| {
        let state = match Uuid::parse_str(&speaker.id)
            .ok()
            .and_then(|id| session.client.request_profile(id).ok())
        {
            Some(request) => ProfileState::Loading { request },
            None => ProfileState::Unavailable,
        };
        Selection {
            id: speaker.id.clone(),
            state,
        }
    });
}

#[cfg(test)]
fn test_session(events: Receiver<Event>) -> Session {
    Session {
        connection: Connection::default(),
        client: Client::new().0.into(),
        login: None,
        reply: None,
        cancelled: false,
        events,
        pending: HashMap::new(),
        typing: None,
    }
}

#[cfg(test)]
mod challenge_tests {
    #![allow(unsafe_code)]

    use super::*;
    use std::sync::mpsc::TryRecvError;

    fn challenged() -> (Store, Receiver<String>) {
        let mut session = test_session(channel().1);
        let (steps, login) = channel();
        let (reply, code) = channel();
        steps.send(LoginStep::Challenge(reply)).unwrap();
        session.login = Some(login);
        (
            Store {
                local: Some(session),
                ..Store::default()
            },
            code,
        )
    }

    #[test]
    fn answer_once_and_preserve_leading_zeros() {
        let (mut store, code) = challenged();
        let valid = c"012345";
        assert!(!unsafe { vesper_verify(&mut store, valid.as_ptr()) });
        assert!(vesper_poll(&mut store));
        assert!(vesper_needs_code(&store));
        for invalid in [c"12345", c"1234567", c"12345a", c"１２３"] {
            assert!(!unsafe { vesper_verify(&mut store, invalid.as_ptr()) });
        }
        assert_eq!(code.try_recv(), Err(TryRecvError::Empty));
        assert!(unsafe { vesper_verify(&mut store, valid.as_ptr()) });
        assert!(code.try_recv().unwrap().as_bytes() == valid.to_bytes());
        assert!(!vesper_needs_code(&store));
        assert!(!unsafe { vesper_verify(&mut store, valid.as_ptr()) });
        let snapshot = unsafe { CStr::from_ptr(super::super::vesper_snapshot(&mut store)) };
        assert!(
            !snapshot
                .to_bytes()
                .windows(6)
                .any(|part| part == valid.to_bytes())
        );
    }

    #[test]
    fn cancel_drops_the_reply_even_when_the_challenge_is_still_queued() {
        for queued in [true, false] {
            let (mut store, code) = challenged();
            if !queued {
                assert!(vesper_poll(&mut store));
            }
            vesper_logout(&mut store);
            vesper_poll(&mut store);
            assert!(!vesper_needs_code(&store));
            assert_eq!(code.try_recv(), Err(TryRecvError::Disconnected));
        }
    }
}

#[test]
fn logout_snapshot_warns_when_the_region_did_not_confirm() {
    for (reason, warning) in [
        (CloseReason::LoggedOut, None),
        (
            CloseReason::LogoutUnconfirmed,
            Some("The region didn’t confirm sign-out."),
        ),
    ] {
        let (sender, events) = channel();
        let mut session = test_session(events);
        sender
            .send(Event::Active {
                region: "Welcome Area".into(),
            })
            .unwrap();
        sender.send(Event::Closed(reason)).unwrap();
        assert!(session.poll(&mut Conversations::default()));
        let state = serde_json::to_value(&session.connection).unwrap();
        assert_eq!(state["closed"], true);
        assert!(state["region"].is_null());
        assert_eq!(state["warning"], serde_json::json!(warning));
    }
}
