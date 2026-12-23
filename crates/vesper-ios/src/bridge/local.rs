// SPDX-License-Identifier: MPL-2.0

use super::{CStr, Store, c_char};
use std::{
    collections::HashMap,
    sync::mpsc::{Receiver, Sender, TryRecvError, channel},
    time::{SystemTime, UNIX_EPOCH},
};
use vesper_core::{Conversation, Conversations, Friend, Pending, Person, Source};
use vesper_engine::{
    Client, CloseReason, Conversation as Target, Credentials, Event, LoginError, SendId, Speaker,
    SpeakerKind, Uuid,
};

#[derive(Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Connection {
    friends_available: bool,
    offline_unconfirmed: bool,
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
    Finished(Result<Uuid, &'static str>),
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
    avatar: Option<Uuid>,
    returning: Option<(Uuid, Conversations)>,
    client: std::sync::Arc<Client>,
    login: Option<Receiver<LoginStep>>,
    reply: Option<Sender<String>>,
    cancelled: bool,
    inbox_pending: bool,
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

fn friend(entry: vesper_engine::Friend) -> Friend {
    let id = entry.id.to_string();
    let name = entry
        .display_name
        .or(entry.account_name)
        .unwrap_or_else(|| id.clone());
    Friend {
        person: Person { id, name },
        online: entry.online,
    }
}

fn receive(chats: &mut Conversations, to: Target, from: Speaker, text: String, timestamp: i64) {
    let source = match from.kind {
        SpeakerKind::Avatar => Source::Avatar,
        SpeakerKind::Object => Source::Object,
        SpeakerKind::System => Source::System,
    };
    let (peer, sender) = people(to, from);
    chats.receive(peer, sender, text, timestamp, source);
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
            let result = result.map(|person| person.id).map_err(|error| match error {
                LoginError::Rejected { .. } if https => {
                    "Local login refused. Check your login details."
                }
                LoginError::Rejected { .. } => "Local login refused. Check your name and password.",
                LoginError::MfaRequired if https => "Another code was requested. Log in again.",
                LoginError::Request(_) if https => {
                    "Couldn’t connect. Check the local server and its certificate."
                }
                _ => "Couldn’t connect to the local simulator.",
            });
            let _ = send.send(LoginStep::Finished(result));
        });
        Self {
            client,
            avatar: None,
            returning: None,
            login: Some(login),
            reply: None,
            cancelled: false,
            inbox_pending: false,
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
            let result = match login.try_recv() {
                Err(TryRecvError::Empty) => return false,
                Ok(LoginStep::Challenge(reply)) => {
                    if !self.cancelled {
                        self.reply = Some(reply);
                    }
                    return true;
                }
                Ok(LoginStep::Finished(result)) => result,
                _ => Err("Couldn’t connect to the local simulator."),
            };
            self.login = None;
            match result {
                Ok(id) => {
                    self.avatar = Some(id);
                    if let Some((previous, history)) = self.returning.take()
                        && previous == id
                    {
                        *chats = history;
                    }
                    // Logout can precede the worker starting its login.
                    if self.cancelled {
                        self.client.log_out();
                    }
                }
                Err(warning) => {
                    self.connection = Connection {
                        closed: true,
                        warning: Some(warning),
                        ..Connection::default()
                    };
                    return true;
                }
            }
        }
        let mut changed = false;
        for event in self.events.try_iter() {
            changed = true;
            match event {
                Event::Active { .. } if self.cancelled => continue,
                Event::Active { region } => {
                    self.connection.region = Some(region);
                    self.inbox_pending = true;
                }
                Event::Friends(entries) => {
                    self.connection.friends_available = entries.is_some();
                    chats.replace_friends(
                        entries
                            .unwrap_or_default()
                            .into_iter()
                            .map(friend)
                            .collect(),
                    );
                }
                Event::FriendChanged(entry) => {
                    self.connection.friends_available = true;
                    chats.update_friend(friend(entry));
                }
                Event::OfflineRequestUnconfirmed => self.connection.offline_unconfirmed = true,
                Event::OfflineMessage {
                    from,
                    text,
                    timestamp,
                } => {
                    receive(chats, Target::Im(from.id), from, text, i64::from(timestamp));
                }
                Event::Message {
                    conversation,
                    from,
                    text,
                } => {
                    receive(chats, conversation, from, text, now());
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
                    self.inbox_pending = false;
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
                        closed: true,
                        warning,
                        offline_unconfirmed: self.connection.offline_unconfirmed,
                        ..Connection::default()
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
    if store.local.as_ref().is_some_and(|s| !s.connection.closed) {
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
    let mut session = Session::start(
        Credentials {
            first_name: first.into(),
            last_name: last.into(),
            password: password.to_string_lossy().into_owned(),
        },
        https,
    );
    // Keep the previous snapshot out of reach until the new grant identifies its owner.
    if let Some(previous) = store.local.take() {
        let history = std::mem::take(&mut store.chats);
        // A failed login has no avatar of its own. Keep the last authenticated history.
        session.returning = previous
            .avatar
            .map(|id| (id, history))
            .or(previous.returning);
    }
    store.local = Some(session);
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

// Retrieval can remove stored IMs. Region entry alone does not mean Cove accepted the login.
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
pub(super) extern "C" fn vesper_start_inbox(store: &mut Store) {
    if let Some(session) = &mut store.local
        && !session.cancelled
        && std::mem::take(&mut session.inbox_pending)
    {
        session.connection.offline_unconfirmed = session.client.start_inbox().is_err();
        session.poll(&mut store.chats);
    }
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
        avatar: None,
        returning: None,
        login: None,
        reply: None,
        cancelled: false,
        inbox_pending: false,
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
fn only_the_same_avatar_recovers_a_previous_conversation() {
    let owner = Uuid::from_u128(1);
    for id in [owner, Uuid::from_u128(2)] {
        let mut history = Conversations::default();
        history.open(None);
        history.edit("private draft".into());
        history.record(None, None, "previous".into(), 1);
        let mut session = test_session(channel().1);
        let (sender, login) = channel();
        session.login = Some(login);
        session.returning = Some((owner, history));
        let mut chats = Conversations::default();
        session.poll(&mut chats);
        assert!(chats.active().is_none());
        sender.send(LoginStep::Finished(Ok(id))).unwrap();
        session.poll(&mut chats);
        chats.open(None);
        let chat = chats.active().unwrap();
        if id == owner {
            assert_eq!(chat.draft, "private draft");
            assert_eq!(chat.messages[0].text, "previous");
        } else {
            assert!(chat.draft.is_empty());
            assert!(chat.messages.is_empty());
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

#[cfg(test)]
mod inbox_tests {
    use super::*;

    fn entry(
        id: Uuid,
        display: Option<&str>,
        account: Option<&str>,
        online: bool,
    ) -> vesper_engine::Friend {
        vesper_engine::Friend {
            id,
            display_name: display.map(String::from),
            account_name: account.map(String::from),
            online,
        }
    }

    #[test]
    fn roster_distinguishes_missing_empty_and_matching_labels_by_id() {
        let (sender, events) = channel();
        let mut session = test_session(events);
        let mut chats = Conversations::default();
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        let alex = entry(a, Some("Alex"), Some("Alpha Resident"), false);
        sender
            .send(Event::Friends(Some(vec![alex.clone()])))
            .unwrap();
        sender.send(Event::Friends(None)).unwrap();
        session.poll(&mut chats);
        assert!(!session.connection.friends_available);
        assert!(chats.snapshot().friends.is_empty());
        sender.send(Event::Friends(Some(vec![]))).unwrap();
        session.poll(&mut chats);
        assert!(session.connection.friends_available);
        assert!(chats.snapshot().friends.is_empty());

        sender.send(Event::FriendChanged(alex)).unwrap();
        sender
            .send(Event::FriendChanged(entry(b, None, None, false)))
            .unwrap();
        session.poll(&mut chats);
        let first = chats.snapshot().friends[0].person.clone();
        let second = chats.snapshot().friends[1].person.clone();
        assert_eq!(first.name, "Alex");
        assert_eq!(second.name, b.to_string());
        chats.open(Some(first.clone()));
        chats.edit("first".into());
        chats.open(Some(second.clone()));
        chats.edit("second".into());
        sender
            .send(Event::FriendChanged(entry(b, None, Some("Alex"), true)))
            .unwrap();
        session.poll(&mut chats);
        let snapshot = chats.snapshot();
        assert_eq!(snapshot.friends.len(), 2);
        assert!(!snapshot.friends[0].online);
        assert!(snapshot.friends[1].online);
        assert_eq!(snapshot.friends[1].person.name, first.name);
        assert_eq!(
            chats.active().unwrap().peer.as_ref(),
            Some(&snapshot.friends[1].person)
        );
        assert_eq!(chats.active().unwrap().draft, "second");
        chats.open(Some(first));
        assert_eq!(chats.active().unwrap().draft, "first");
        assert!(chats.snapshot().recent.is_empty());
        sender.send(Event::Closed(CloseReason::LoggedOut)).unwrap();
        session.poll(&mut chats);
        assert!(!session.connection.friends_available);
        assert!(chats.snapshot().friends.is_empty());
    }

    #[test]
    fn stored_messages_preserve_ids_kinds_times_and_repeats_despite_uncertainty() {
        let (sender, events) = channel();
        let mut session = test_session(events);
        let mut chats = Conversations::default();
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        sender.send(Event::OfflineRequestUnconfirmed).unwrap();
        for (id, kind, timestamp) in [
            (a, SpeakerKind::Avatar, 123),
            (a, SpeakerKind::Avatar, 123),
            (b, SpeakerKind::Object, 0),
            (b, SpeakerKind::System, 456),
        ] {
            sender
                .send(Event::OfflineMessage {
                    from: Speaker {
                        id,
                        name: "Alex".into(),
                        kind,
                    },
                    text: "again".into(),
                    timestamp,
                })
                .unwrap();
        }
        sender
            .send(Event::Friends(Some(vec![entry(a, Some("A"), None, true)])))
            .unwrap();
        session.poll(&mut chats);
        assert!(session.connection.offline_unconfirmed);
        let recent = chats.snapshot().recent;
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].peer.id, b.to_string());
        assert_eq!(recent[1].peer.id, a.to_string());
        assert_eq!(recent[1].peer.name, "A");
        assert!(recent.iter().all(|r| r.unread == 2));
        let avatar = recent[1].peer.clone();
        chats.open(Some(recent[0].peer.clone()));
        let messages = &chats.active().unwrap().messages;
        assert_eq!(
            (messages[0].source, messages[0].timestamp),
            (Source::Object, 0)
        );
        assert_eq!(
            (messages[1].source, messages[1].timestamp),
            (Source::System, 456)
        );
        chats.open(Some(avatar));
        let messages = &chats.active().unwrap().messages;
        assert_eq!(messages.len(), 2);
        assert!(messages[0].id < messages[1].id);
        assert!(
            messages
                .iter()
                .all(|m| m.source == Source::Avatar && m.timestamp == 123 && m.text == "again")
        );
    }
}
