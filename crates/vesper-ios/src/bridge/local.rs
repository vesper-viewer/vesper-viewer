// SPDX-License-Identifier: MPL-2.0

use super::{CStr, Store, c_char};
use std::{
    collections::HashMap,
    sync::mpsc::{Receiver, TryRecvError, channel},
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

pub(super) struct Session {
    pub(super) connection: Connection,
    client: std::sync::Arc<Client>,
    login: Option<Receiver<Result<(), LoginError>>>,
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
    fn start(credentials: Credentials) -> Self {
        let (client, events) = Client::new();
        let (send, login) = channel();
        let client = std::sync::Arc::new(client);
        let worker = client.clone();
        std::thread::spawn(move || {
            let result = worker.log_in("http://127.0.0.1:9000/", credentials);
            let _ = send.send(result.map(|_| ()));
        });
        Self {
            client,
            login: Some(login),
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
                Ok(Ok(())) => None,
                Ok(Err(LoginError::Rejected { .. })) => {
                    Some("Local login refused. Check your name and password.")
                }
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
    store.local = Some(Session::start(Credentials {
        first_name: first.into(),
        last_name: last.into(),
        password: password.to_string_lossy().into_owned(),
    }));
    true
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
        let mut session = Session {
            connection: Connection::default(),
            client: Client::new().0.into(),
            login: None,
            events,
            pending: HashMap::new(),
            typing: None,
        };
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
