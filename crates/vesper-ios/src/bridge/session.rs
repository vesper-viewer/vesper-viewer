// SPDX-License-Identifier: MPL-2.0

mod pictures;

use super::{CStr, Store, c_char};
use std::{
    collections::HashMap,
    sync::mpsc::{Receiver, Sender, TryRecvError, channel},
    time::{SystemTime, UNIX_EPOCH},
};
use vesper_core::{Conversation, Conversations, Friend, Pending, Person, Source};
use vesper_engine::{
    Client, CloseReason, Conversation as Target, Credentials, Event, LoginError, SendError, SendId,
    Speaker, SpeakerKind, Uuid,
};

/// Why a connection is over. The avatar's chats outlive all three.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
enum End {
    /// The network or service failed. The same login can try again.
    Interrupted,
    /// The region or the person ended it, or the service declined without a known reason.
    /// Only the person can try again.
    Ended,
    /// The service needs something from the person first.
    Refused,
}

#[derive(Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Connection {
    avatar: Option<String>,
    friends_available: bool,
    offline_unconfirmed: bool,
    region: Option<String>,
    end: Option<End>,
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

struct Accepted {
    id: Uuid,
    trust: Option<(String, i64)>,
}

#[derive(Debug, PartialEq, Eq)]
struct Failure {
    end: End,
    warning: &'static str,
}

impl Failure {
    fn new(error: &LoginError, warning: &'static str) -> Self {
        let end = match error {
            LoginError::Request(_) | LoginError::InvalidResponse(_) | LoginError::Socket(_) => {
                End::Interrupted
            }
            LoginError::Rejected { reason, .. } if reason == DECLINED => End::Ended,
            _ => End::Refused,
        };
        Self { end, warning }
    }
}

// The engine's name for every refusal it doesn't recognize.
const DECLINED: &str = "rejected";

enum LoginStep {
    Challenge(Sender<String>),
    Finished(Result<Accepted, Failure>),
}

fn ask_for_code(steps: &Sender<LoginStep>) -> Result<String, LoginError> {
    let (reply, code) = channel();
    steps
        .send(LoginStep::Challenge(reply))
        .map_err(|_| LoginError::Cancelled)?;
    code.recv().map_err(|_| LoginError::Cancelled)
}

struct Returning {
    owner: Uuid,
    chats: Conversations,
    interrupted: Vec<Received>,
}

#[derive(Clone)]
struct Received {
    peer: Option<Person>,
    sender: Person,
    text: String,
    timestamp: i64,
    source: Source,
}

pub(super) struct Session {
    pub(super) connection: Connection,
    /// Whose chats the store holds.
    avatar: Option<Uuid>,
    service: &'static str,
    deferred: Option<Vec<Event>>,
    /// Direct messages from a connection that ended before its login was accepted here.
    interrupted: Vec<Received>,
    returning: Option<Returning>,
    client: std::sync::Arc<Client>,
    login: Option<Receiver<LoginStep>>,
    reply: Option<Sender<String>>,
    trust: Option<(String, i64)>,
    cancelled: bool,
    signed_out: bool,
    inbox_pending: bool,
    events: Receiver<Event>,
    pending: HashMap<SendId, Pending>,
    pictures: pictures::Pictures,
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
    let display = entry.display_name.filter(|name| !name.trim().is_empty());
    Friend {
        resolved: display.is_some(),
        person: Person {
            id,
            name: display.unwrap_or_else(|| "Unknown".into()),
        },
        online: entry.online,
    }
}

fn received(to: Target, from: Speaker, text: String, timestamp: i64) -> Received {
    let source = match from.kind {
        SpeakerKind::Avatar => Source::Avatar,
        SpeakerKind::Object => Source::Object,
        SpeakerKind::System => Source::System,
    };
    let (peer, sender) = people(to, from);
    Received {
        peer,
        sender,
        text,
        timestamp,
        source,
    }
}

fn receive(chats: &mut Conversations, row: Received) {
    chats.receive(row.peer, row.sender, row.text, row.timestamp, row.source);
}

fn id(text: &CStr) -> Option<Uuid> {
    text.to_str().ok().and_then(|id| Uuid::parse_str(id).ok())
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

// Each service keeps separate history files under these names.
#[cfg(feature = "preview")]
const LOCAL: &str = "proof";
#[cfg(feature = "preview")]
const LOCAL_HTTPS: &str = "proofTLS";
#[cfg(feature = "ios-login")]
const SECOND_LIFE: &str = "secondLife";

enum Service {
    #[cfg(feature = "preview")]
    Local { https: bool, remembered: String },
    #[cfg(feature = "ios-login")]
    SecondLife { id0: [u8; 16], remembered: String },
}

impl Service {
    fn login(
        self,
        client: &Client,
        credentials: Credentials,
        steps: &Sender<LoginStep>,
    ) -> Result<Accepted, Failure> {
        let prompt = || ask_for_code(steps);
        let login = match self {
            #[cfg(feature = "ios-login")]
            Self::SecondLife { id0, remembered } => client
                .log_in_ios_with_trust(credentials, id0, Some(&remembered), prompt)
                .map_err(second_life_error)?,
            #[cfg(feature = "preview")]
            Self::Local { https, remembered } => {
                let result = if https {
                    client.log_in_ios_fixture(9443, credentials, Some(&remembered), prompt)
                } else {
                    client
                        .log_in("http://127.0.0.1:9000/", credentials)
                        .map(|person| vesper_engine::IosLogin {
                            person,
                            new_trust: None,
                        })
                };
                result.map_err(|error| {
                    let warning = match &error {
                        LoginError::Rejected { reason, .. } if reason == DECLINED => {
                            "The local simulator isn’t accepting this login right now. Try again soon."
                        }
                        LoginError::Rejected { .. } if https => {
                            "Local login refused. Check your login details."
                        }
                        LoginError::Rejected { .. } => {
                            "Local login refused. Check your name and password."
                        }
                        LoginError::MfaRequired if https => {
                            "Another code was requested. Log in again."
                        }
                        LoginError::Request(_) if https => {
                            "Couldn’t connect. Check the local server and its certificate."
                        }
                        _ => "Couldn’t connect to the local simulator.",
                    };
                    Failure::new(&error, warning)
                })?
            }
        };
        Ok(Accepted {
            id: login.person.id,
            trust: login.new_trust.map(|value| (value, now())),
        })
    }
}

#[cfg(feature = "ios-login")]
fn second_life_error(error: LoginError) -> Failure {
    let warning = match &error {
        LoginError::Rejected { reason, .. } if reason == "tos" => {
            "Review the Second Life terms in the official viewer before logging in."
        }
        LoginError::Rejected { reason, .. } if reason == "critical" => {
            "Review the Second Life notice in the official viewer before logging in."
        }
        LoginError::Rejected { reason, .. } if reason == DECLINED => {
            "Second Life isn’t accepting this login right now. Try again soon."
        }
        LoginError::Rejected { .. } => "Second Life refused login. Check your login details.",
        LoginError::MfaRequired | LoginError::InvalidCode => {
            "Couldn’t verify the code. Log in again."
        }
        _ => "Couldn’t connect to Second Life.",
    };
    Failure::new(&error, warning)
}

impl Session {
    fn start(credentials: Credentials, service: Service) -> Self {
        let (client, events) = Client::new();
        let (send, login) = channel();
        let client = std::sync::Arc::new(client);
        let namespace = match service {
            #[cfg(feature = "preview")]
            Service::Local { https: true, .. } => LOCAL_HTTPS,
            #[cfg(feature = "preview")]
            Service::Local { https: false, .. } => LOCAL,
            #[cfg(feature = "ios-login")]
            Service::SecondLife { .. } => SECOND_LIFE,
        };
        let worker = client.clone();
        std::thread::spawn(move || {
            let result = service.login(&worker, credentials, &send);
            let _ = send.send(LoginStep::Finished(result));
        });
        Self {
            deferred: Some(Vec::new()),
            login: Some(login),
            ..Self::new(client, events, namespace)
        }
    }

    fn new(client: std::sync::Arc<Client>, events: Receiver<Event>, service: &'static str) -> Self {
        Self {
            client,
            avatar: None,
            service,
            deferred: None,
            interrupted: Vec::new(),
            returning: None,
            login: None,
            reply: None,
            trust: None,
            cancelled: false,
            signed_out: false,
            inbox_pending: false,
            events,
            connection: Connection::default(),
            pending: HashMap::new(),
            pictures: pictures::Pictures::default(),
            typing: None,
        }
    }

    pub(super) fn typing(&mut self, chat: Option<&Conversation>) {
        let online = self.connection.region.is_some() && !self.inbox_pending;
        let next = chat.filter(|_| online).and_then(target);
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
                _ => Err(Failure {
                    end: End::Interrupted,
                    warning: "Login ended unexpectedly.",
                }),
            };
            self.login = None;
            match result {
                Ok(Accepted { id, trust }) => {
                    if !self.cancelled {
                        self.trust = trust;
                    }
                    self.show(id, chats);
                    // Logout can precede the worker starting its login.
                    if self.cancelled {
                        self.client.log_out();
                    }
                }
                Err(Failure { end, warning }) => {
                    self.connection = Connection {
                        end: Some(end),
                        warning: Some(warning),
                        ..Connection::default()
                    };
                    return true;
                }
            }
        }
        self.events(chats, Vec::new())
    }

    /// The service confirmed this avatar. Never leave another's chats in view.
    fn show(&mut self, id: Uuid, chats: &mut Conversations) {
        if self.avatar == Some(id) {
            return;
        }
        let hidden = self.avatar.replace(id).map(|owner| Returning {
            owner,
            chats: std::mem::take(chats),
            interrupted: std::mem::take(&mut self.interrupted),
        });
        self.returning = self.returning.take().or(hidden);
        if let Some(previous) = self.returning.take_if(|previous| previous.owner == id) {
            *chats = previous.chats;
            self.interrupted = previous.interrupted;
        }
    }

    fn events(&mut self, chats: &mut Conversations, deferred: Vec<Event>) -> bool {
        let mut changed = false;
        let waiting: Vec<_> = self.events.try_iter().collect();
        for event in deferred.into_iter().chain(waiting) {
            changed = true;
            match event {
                Event::Active { .. } if self.cancelled => continue,
                Event::Active { region } => {
                    self.connection.region = Some(region);
                    self.connection.avatar = self.avatar.map(|id| id.to_string());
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
                Event::FriendPicture {
                    request,
                    avatar,
                    image,
                } => {
                    self.pictures.finish(avatar, request, image);
                }
                Event::FriendChanged(entry) => {
                    self.connection.friends_available = true;
                    chats.update_friend(friend(entry));
                }
                Event::OfflineRequestUnconfirmed => self.connection.offline_unconfirmed = true,
                Event::OfflineMessage { .. } | Event::Message { .. } | Event::Typing { .. }
                    if self.deferred.is_some() =>
                {
                    if !self.cancelled {
                        self.deferred.as_mut().unwrap().push(event);
                    }
                }
                Event::OfflineMessage {
                    from,
                    text,
                    timestamp,
                } => {
                    let to = Target::Im(from.id);
                    receive(chats, received(to, from, text, i64::from(timestamp)));
                }
                Event::Message {
                    conversation,
                    from,
                    text,
                } => {
                    receive(chats, received(conversation, from, text, now()));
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
                    self.pictures = pictures::Pictures::default();
                    self.trust = None;
                    self.hold();
                    self.inbox_pending = false;
                    for (_, pending) in self.pending.drain() {
                        chats.settle(pending, false);
                    }
                    chats.disconnected();
                    self.typing = None;
                    let end = match reason {
                        CloseReason::TimedOut | CloseReason::Unreachable if !self.cancelled => {
                            End::Interrupted
                        }
                        _ => End::Ended,
                    };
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
                        end: Some(end),
                        warning,
                        offline_unconfirmed: self.connection.offline_unconfirmed,
                        ..Connection::default()
                    };
                }
            }
        }
        self.save_held(chats);
        changed
    }

    fn hold(&mut self) {
        if !self.inbox_pending || self.cancelled {
            return;
        }
        for event in self.deferred.iter_mut().flat_map(std::mem::take) {
            self.interrupted.push(match event {
                Event::Message {
                    conversation: to @ Target::Im(_),
                    from,
                    text,
                } => received(to, from, text, now()),
                Event::OfflineMessage {
                    from,
                    text,
                    timestamp,
                } => received(Target::Im(from.id), from, text, i64::from(timestamp)),
                _ => continue,
            });
        }
    }

    /// iOS can end the app before the next login, so save held messages once history is open.
    fn save_held(&mut self, chats: &mut Conversations) {
        while let Some(row) = self.interrupted.first().cloned()
            && chats.receive_saved(row.peer, row.sender, row.text, row.timestamp, row.source)
        {
            self.interrupted.remove(0);
        }
    }
}

#[cfg(feature = "preview")]
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn vesper_login(
    store: &mut Store,
    username: *const c_char,
    password: *const c_char,
    https: bool,
    remembered: *const c_char,
    reconnect: bool,
) -> bool {
    // SAFETY: Swift lends both null-terminated strings until this call returns.
    let (username, password) = unsafe { (CStr::from_ptr(username), CStr::from_ptr(password)) };
    // SAFETY: The caller lends a null-terminated grant or an empty string.
    let Ok(remembered) = unsafe { CStr::from_ptr(remembered) }.to_str() else {
        return false;
    };
    begin(
        store,
        username,
        password,
        Service::Local {
            https,
            remembered: remembered.into(),
        },
        reconnect,
    )
}

#[cfg(feature = "ios-login")]
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn vesper_login_ios(
    store: &mut Store,
    username: *const c_char,
    password: *const c_char,
    id0: *const [u8; 16],
    remembered: *const c_char,
    reconnect: bool,
) -> bool {
    // SAFETY: Swift lends two null-terminated strings and 16 bytes until this call returns.
    let (username, password, id0) =
        unsafe { (CStr::from_ptr(username), CStr::from_ptr(password), *id0) };
    // SAFETY: The caller lends a null-terminated grant or an empty string.
    let Ok(remembered) = unsafe { CStr::from_ptr(remembered) }.to_str() else {
        return false;
    };
    begin(
        store,
        username,
        password,
        Service::SecondLife {
            id0,
            remembered: remembered.into(),
        },
        reconnect,
    )
}

// Transfer once, outside the serializable UI snapshot, after Swift accepts the login.
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn vesper_take_trust(
    store: &mut Store,
    output: *mut u8,
    capacity: usize,
) -> i64 {
    let Some(session) = store.session.as_mut() else {
        return 0;
    };
    if session.connection.region.is_none() || session.cancelled {
        return 0;
    }
    let Some((value, issued)) = session.trust.take() else {
        return 0;
    };
    if value.len() >= capacity {
        return 0;
    }
    // SAFETY: Swift lends a writable buffer of capacity bytes including the terminator.
    unsafe {
        std::ptr::copy_nonoverlapping(value.as_ptr(), output, value.len());
        *output.add(value.len()) = 0;
    }
    issued
}

fn account_name(username: &str) -> Option<(&str, &str)> {
    let username = username.trim();
    let (first, last) = if let Some(parts) = username.split_once('.') {
        parts
    } else {
        let mut names = username.split_whitespace();
        let first = names.next()?;
        let last = names.next().unwrap_or("Resident");
        if names.next().is_some() {
            return None;
        }
        (first, last)
    };
    let valid =
        |name: &str| !name.is_empty() && !name.contains('.') && !name.contains(char::is_whitespace);
    (valid(first) && valid(last)).then_some((first, last))
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn vesper_same_account(a: *const c_char, b: *const c_char) -> bool {
    // SAFETY: Swift lends both null-terminated strings until this call returns.
    let (a, b) = unsafe { (CStr::from_ptr(a), CStr::from_ptr(b)) };
    let (Ok(a), Ok(b)) = (a.to_str(), b.to_str()) else {
        return false;
    };
    account_name(a).is_some_and(|account| account_name(b) == Some(account))
}

fn begin(
    store: &mut Store,
    username: &CStr,
    password: &CStr,
    service: Service,
    reconnect: bool,
) -> bool {
    if store
        .session
        .as_ref()
        .is_some_and(|s| s.connection.end.is_none())
    {
        return false;
    }
    let (Ok(username), Ok(password)) = (username.to_str(), password.to_str()) else {
        return false;
    };
    let Some((first, last)) = account_name(username) else {
        return false;
    };
    if password.is_empty() {
        return false;
    }
    let session = Session::start(
        Credentials {
            first_name: first.into(),
            last_name: last.into(),
            password: password.into(),
        },
        service,
    );
    replace_session(store, session, reconnect);
    true
}

/// Reconnecting with the login saved for these chats keeps them in view.
/// Any other login hides them until the service confirms the avatar. Signing out ends them.
fn replace_session(store: &mut Store, mut session: Session, reconnect: bool) {
    if let Some(previous) = store.session.take() {
        if previous.signed_out {
            store.chats = Conversations::default();
            store.session = Some(session);
            return;
        }
        if reconnect && session.service == previous.service {
            session.avatar = previous.avatar;
            session.interrupted = previous.interrupted;
            session.returning = previous.returning;
            store.session = Some(session);
            return;
        }
        let history = std::mem::take(&mut store.chats);
        if session.service == previous.service {
            session.returning = previous.returning.or_else(|| {
                previous.avatar.map(|owner| Returning {
                    owner,
                    chats: history,
                    interrupted: previous.interrupted,
                })
            });
        }
    }
    store.session = Some(session);
}

/// Open the session this saved login last reached, before any connection.
fn resume(
    store: &mut Store,
    service: &'static str,
    directory: *const c_char,
    avatar: *const c_char,
    saved: *const c_char,
) -> bool {
    // SAFETY: Swift lends all three null-terminated strings until this call returns.
    #[expect(unsafe_code)]
    let (directory, avatar, saved) = unsafe {
        (
            CStr::from_ptr(directory),
            CStr::from_ptr(avatar),
            CStr::from_ptr(saved),
        )
    };
    let (Ok(directory), Some(owner), Some(saved)) = (directory.to_str(), id(avatar), id(saved))
    else {
        return false;
    };
    if store.session.is_some() {
        return false;
    }
    let mut chats = Conversations::default();
    if !chats.reopen(std::path::Path::new(directory), service, owner, saved) {
        return false;
    }
    let (client, events) = Client::new();
    let mut session = Session::new(client.into(), events, service);
    session.avatar = Some(owner);
    session.connection.end = Some(End::Interrupted);
    store.chats = chats;
    store.session = Some(session);
    true
}

#[cfg(feature = "preview")]
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn vesper_resume(
    store: &mut Store,
    directory: *const c_char,
    avatar: *const c_char,
    saved: *const c_char,
    https: bool,
) -> bool {
    let service = if https { LOCAL_HTTPS } else { LOCAL };
    resume(store, service, directory, avatar, saved)
}

#[cfg(feature = "ios-login")]
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn vesper_resume_ios(
    store: &mut Store,
    directory: *const c_char,
    avatar: *const c_char,
    saved: *const c_char,
) -> bool {
    resume(store, SECOND_LIFE, directory, avatar, saved)
}

/// Returns whether these chats stay closed until the service accepts a login.
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn vesper_withhold(
    store: &Store,
    directory: *const c_char,
    avatar: *const c_char,
    saved: *const c_char,
) -> bool {
    // SAFETY: Swift lends all three null-terminated strings until this call returns.
    let (directory, avatar, saved) = unsafe {
        (
            CStr::from_ptr(directory),
            CStr::from_ptr(avatar),
            CStr::from_ptr(saved),
        )
    };
    let (Some(session), Ok(directory), Some(owner), Some(saved)) =
        (&store.session, directory.to_str(), id(avatar), id(saved))
    else {
        return false;
    };
    vesper_core::withhold(
        std::path::Path::new(directory),
        session.service,
        owner,
        saved,
    )
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
pub(super) extern "C" fn vesper_needs_code(store: &Store) -> bool {
    store
        .session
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
        .session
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
pub(super) unsafe extern "C" fn vesper_start_inbox(
    store: &mut Store,
    directory: *const c_char,
    saved: *const c_char,
) {
    // SAFETY: Swift lends the saved session ID and the protected directory path for this call,
    // or an empty path on failure.
    let (path, saved) = unsafe { (CStr::from_ptr(directory), CStr::from_ptr(saved)) };
    let path = path.to_str().unwrap_or_default();
    start_inbox(
        store,
        std::path::Path::new(path),
        id(saved).unwrap_or_default(),
    );
}

fn start_inbox(store: &mut Store, directory: &std::path::Path, saved: Uuid) {
    if let Some(session) = &mut store.session
        && !session.cancelled
        && std::mem::take(&mut session.inbox_pending)
    {
        session.returning = None;
        if let Some(owner) = session.avatar {
            store
                .chats
                .restore(directory, session.service, owner, saved);
        }
        for row in std::mem::take(&mut session.interrupted) {
            receive(&mut store.chats, row);
        }
        let deferred = session.deferred.take().unwrap_or_default();
        session.connection.offline_unconfirmed = session.client.start_inbox().is_err();
        session.events(&mut store.chats, deferred);
    }
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn vesper_clear_history(store: &mut Store) {
    if let Some(session) = &mut store.session
        && !session.cancelled
        && !session.inbox_pending
        && session.avatar.is_some()
    {
        session.poll(&mut store.chats);
        if store.chats.clear_history() {
            session.interrupted.clear();
        }
    }
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
pub(super) extern "C" fn vesper_poll(store: &mut Store) -> bool {
    store
        .session
        .as_mut()
        .is_some_and(|s| s.poll(&mut store.chats))
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
pub(super) extern "C" fn vesper_send(store: &mut Store) {
    let Some(session) = &mut store.session else {
        return;
    };
    if session.cancelled || session.connection.region.is_none() || session.inbox_pending {
        return;
    }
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
    let invalid = if active.draft.len() > 1023 {
        Some(SendError::TooLong)
    } else if active.draft.contains('\0') {
        Some(SendError::InvalidText)
    } else {
        None
    };
    if let Some(error) = invalid {
        store.chats.rejected(format!("Not sent, {error}."));
        return;
    }
    let text = active.draft.clone();
    let pending = store.chats.accepted(now());
    match session.client.send(to, &text) {
        Ok(id) => {
            session.pending.insert(id, pending);
        }
        Err(_) => store.chats.refused(pending),
    }
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
pub(super) extern "C" fn vesper_retry(store: &mut Store, ticket: u64) {
    let Some(session) = &mut store.session else {
        return;
    };
    session.poll(&mut store.chats);
    if session.cancelled || session.connection.region.is_none() || session.inbox_pending {
        return;
    }
    let Some(to) = store.chats.active().and_then(target) else {
        return;
    };
    if let Some((id, pending)) = store
        .chats
        .retry(ticket, |text| session.client.send(to, text).ok())
    {
        session.pending.insert(id, pending);
    }
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
pub(super) extern "C" fn vesper_logout(store: &mut Store) {
    if let Some(session) = &mut store.session {
        session.typing(None);
        session.client.log_out();
        session.cancelled = true;
        session.pictures = pictures::Pictures::default();
        session.trust = None;
        session.reply = None;
    }
}

/// Returns whether only direct messages remain on this device.
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
pub(super) extern "C" fn vesper_sign_out(store: &mut Store) -> bool {
    if let Some(session) = &mut store.session {
        // Keep the direct messages that have already arrived.
        session.poll(&mut store.chats);
        session.hold();
        session.save_held(&mut store.chats);
    }
    let mut cleared = store.chats.end_session();
    if let Some(session) = &mut store.session {
        session.signed_out = true;
        // Storage may have recovered in the meantime.
        session.save_held(&mut store.chats);
        if let Some(hidden) = &mut session.returning {
            cleared &= hidden.chats.end_session();
        }
    }
    vesper_logout(store);
    cleared
}

#[expect(unsafe_code)]
#[unsafe(no_mangle)]
pub(super) extern "C" fn vesper_profile(store: &mut Store, message: u64) {
    let Some(session) = &mut store.session else {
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
const SAVED: Uuid = Uuid::from_u128(77);

#[cfg(test)]
const TEST_SERVICE: &str = "proof";

#[cfg(test)]
fn test_session(events: Receiver<Event>) -> Session {
    Session::new(Client::new().0.into(), events, TEST_SERVICE)
}

#[cfg(test)]
mod login_tests {
    #![allow(unsafe_code)]

    use super::*;
    use std::sync::mpsc::TryRecvError;

    #[test]
    fn refusal_keeps_invalid_text_editable_and_sign_out_stops_retry() {
        // The bridge still has a region when the underlying link has gone away.
        let mut session = test_session(channel().1);
        session.connection.region = Some("test".into());
        let mut store = Store {
            session: Some(session),
            ..Store::default()
        };
        store.chats.open(None);
        for invalid in ["a\0b".into(), "a".repeat(1024)] {
            store.chats.edit(invalid.clone());
            vesper_send(&mut store);
            let chat = store.chats.active().unwrap();
            assert_eq!(chat.draft, invalid);
            assert!(chat.error.is_some());
            assert!(chat.messages.is_empty());
        }
        store.chats.edit("original".into());
        vesper_send(&mut store);
        let first = &store.chats.active().unwrap().messages[0];
        assert_eq!(first.source, Source::Failed);
        let ticket = first.retry.unwrap();
        store.chats.edit("independent".into());
        vesper_logout(&mut store);
        vesper_retry(&mut store, ticket);
        vesper_send(&mut store);
        let chat = store.chats.active().unwrap();
        assert_eq!(chat.messages.len(), 1);
        assert_eq!(chat.messages[0].retry, Some(ticket));
        assert_eq!(chat.draft, "independent");
    }

    #[test]
    fn single_and_legacy_account_names_reach_the_same_identity() {
        let same = |a: &CStr, b: &CStr| unsafe { vesper_same_account(a.as_ptr(), b.as_ptr()) };
        for name in [c"Ada", c"Ada Resident", c" Ada.Resident "] {
            assert_eq!(
                account_name(name.to_str().unwrap()),
                Some(("Ada", "Resident"))
            );
            assert!(same(c"Ada Resident", name));
            assert!(!same(c"Ada Lane", name) && !same(name, c"Ben Resident"));
        }
        assert!(!same(c"", c""));
        assert_eq!(account_name("Lex.Lane"), Some(("Lex", "Lane")));
        for invalid in [
            "",
            ".Lane",
            "Lex.",
            "Lex .Lane",
            "Lex..Lane",
            "a b c",
            "a.b c",
        ] {
            assert_eq!(account_name(invalid), None);
        }
    }

    #[cfg(feature = "ios-login")]
    #[test]
    fn service_errors_never_display_server_text_or_accept_terms() {
        let rejected = |reason: &str| {
            second_life_error(LoginError::Rejected {
                reason: reason.into(),
                message: "untrusted content".into(),
            })
        };
        for (reason, end, warning) in [
            ("tos", End::Refused, "terms"),
            ("critical", End::Refused, "notice"),
            ("key", End::Refused, "Check your login details"),
            ("rejected", End::Ended, "Try again soon"),
        ] {
            let failure = rejected(reason);
            assert_eq!(failure.end, end);
            assert!(failure.warning.contains(warning));
        }
        for error in [
            LoginError::Request("untrusted content".into()),
            LoginError::InvalidResponse("not XML"),
        ] {
            assert_eq!(
                second_life_error(error),
                Failure {
                    end: End::Interrupted,
                    warning: "Couldn’t connect to Second Life."
                }
            );
        }
        for error in [LoginError::MfaRequired, LoginError::InvalidCode] {
            assert_eq!(second_life_error(error).end, End::Refused);
        }
    }

    #[cfg(all(feature = "ios-login", target_os = "linux"))]
    #[test]
    fn ios_login_cannot_fall_back_to_a_test_region_on_linux() {
        let mut store = Store::default();
        let login = |store: &mut Store, name: &CStr| unsafe {
            vesper_login_ios(
                store,
                name.as_ptr(),
                c"synthetic".as_ptr(),
                &[1; 16],
                c"".as_ptr(),
                false,
            )
        };
        assert!(!login(&mut store, c"Ada..Resident"));
        assert!(store.session.is_none());
        assert!(login(&mut store, c"Ada.Resident"));
        assert!(!login(&mut store, c"Ben"));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !vesper_poll(&mut store) {
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
        let session = store.session.unwrap();
        assert!(session.connection.end.is_some());
        assert_eq!(
            session.connection.warning,
            Some("Couldn’t connect to Second Life.")
        );
        assert!(session.avatar.is_none());
        assert!(!session.inbox_pending);
    }

    fn challenged() -> (Store, Receiver<String>) {
        let mut session = test_session(channel().1);
        let (steps, login) = channel();
        let (reply, code) = channel();
        steps.send(LoginStep::Challenge(reply)).unwrap();
        session.login = Some(login);
        (
            Store {
                session: Some(session),
                ..Store::default()
            },
            code,
        )
    }

    #[test]
    fn grant_is_private_one_shot_and_discarded_on_cancel() {
        for cancel in [false, true] {
            let mut session = test_session(channel().1);
            session.trust = Some(("synthetic-grant".into(), 42));
            let mut store = Store {
                session: Some(session),
                ..Store::default()
            };
            let mut output = [0u8; 64];
            let take = |store: &mut Store, bytes: &mut [u8]| unsafe {
                vesper_take_trust(store, bytes.as_mut_ptr(), bytes.len())
            };
            assert_eq!(take(&mut store, &mut output), 0);
            store.session.as_mut().unwrap().connection.region = Some("test".into());
            let snapshot = unsafe { CStr::from_ptr(super::super::vesper_snapshot(&mut store)) };
            assert!(!snapshot.to_str().unwrap().contains("synthetic-grant"));
            if cancel {
                vesper_logout(&mut store);
            }
            assert_eq!(take(&mut store, &mut output), if cancel { 0 } else { 42 });
            assert_eq!(take(&mut store, &mut output), 0);
        }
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
        session.returning = Some(Returning {
            owner,
            chats: history,
            interrupted: Vec::new(),
        });
        let mut chats = Conversations::default();
        session.poll(&mut chats);
        assert!(chats.active().is_none());
        sender
            .send(LoginStep::Finished(Ok(Accepted { id, trust: None })))
            .unwrap();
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
fn only_a_committed_account_switch_discards_the_previous_chat() {
    let owner = Uuid::from_u128(1);
    let other = Uuid::from_u128(2);
    enum Switch {
        CancelEarly,
        CancelLate,
        Accept,
    }
    for action in [Switch::CancelEarly, Switch::CancelLate, Switch::Accept] {
        let mut store = Store::default();
        let mut previous = test_session(channel().1);
        previous.avatar = Some(owner);
        store.session = Some(previous);
        store.chats.open(None);
        store.chats.edit("private draft".into());
        store.chats.record(None, None, "previous".into(), 1);

        for id in [other, owner] {
            let (sender, login) = channel();
            let (events, receiver) = channel();
            let mut session = test_session(receiver);
            session.login = Some(login);
            replace_session(&mut store, session, false);
            if id == other && matches!(action, Switch::CancelEarly) {
                vesper_logout(&mut store);
            }
            sender
                .send(LoginStep::Finished(Ok(Accepted { id, trust: None })))
                .unwrap();
            events
                .send(Event::Active {
                    region: "test".into(),
                })
                .unwrap();
            vesper_poll(&mut store);
            if id == other {
                assert!(store.chats.active().is_none());
                if matches!(action, Switch::CancelLate) {
                    vesper_logout(&mut store);
                }
                start_inbox(&mut store, std::path::Path::new(""), SAVED);
                events.send(Event::Closed(CloseReason::LoggedOut)).unwrap();
                vesper_poll(&mut store);
            }
        }
        if matches!(action, Switch::Accept) {
            assert!(store.chats.active().is_none());
        } else {
            let chat = store.chats.active().expect("original chat");
            assert_eq!(chat.draft, "private draft");
            assert_eq!(chat.messages[0].text, "previous");
        }
    }
}

#[test]
fn only_transport_loss_can_recover_without_the_person() {
    for (reason, cancel, end) in [
        (CloseReason::TimedOut, false, End::Interrupted),
        (CloseReason::Unreachable, false, End::Interrupted),
        (CloseReason::TimedOut, true, End::Ended),
        (CloseReason::Kicked("test".into()), false, End::Ended),
        (CloseReason::ClosedBySimulator, false, End::Ended),
        (CloseReason::LoggedOut, false, End::Ended),
        (CloseReason::LogoutUnconfirmed, false, End::Ended),
    ] {
        let (sender, events) = channel();
        let mut session = test_session(events);
        session.cancelled = cancel;
        sender.send(Event::Closed(reason)).unwrap();
        assert!(session.poll(&mut Conversations::default()));
        assert_eq!(session.connection.end, Some(end));
    }
}

#[cfg(test)]
mod reconnect_tests {
    #![allow(unsafe_code)]

    use super::*;

    const ADA: Uuid = Uuid::from_u128(1);
    const BEN: Uuid = Uuid::from_u128(2);

    struct Folder(std::path::PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("vesper-{name}-{}", std::process::id()));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn resume(&self, owner: Uuid) -> Option<Store> {
            let mut store = Store::default();
            self.resume_into(&mut store, owner, SAVED).then_some(store)
        }

        fn text(&self, owner: Uuid, saved: Uuid) -> [std::ffi::CString; 3] {
            [
                self.0.to_str().unwrap().into(),
                owner.to_string(),
                saved.to_string(),
            ]
            .map(|text| std::ffi::CString::new(text).unwrap())
        }

        fn withhold(&self, store: &Store, owner: Uuid) -> bool {
            let [directory, avatar, saved] = self.text(owner, SAVED);
            unsafe { vesper_withhold(store, directory.as_ptr(), avatar.as_ptr(), saved.as_ptr()) }
        }

        fn resume_into(&self, store: &mut Store, owner: Uuid, saved: Uuid) -> bool {
            let [directory, avatar, saved] = self.text(owner, saved);
            resume(
                store,
                TEST_SERVICE,
                directory.as_ptr(),
                avatar.as_ptr(),
                saved.as_ptr(),
            )
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }

    struct Attempt {
        steps: Sender<LoginStep>,
        events: Sender<Event>,
    }

    impl Attempt {
        fn start(store: &mut Store, reconnect: bool) -> Self {
            let (events, receiver) = channel();
            let (steps, login) = channel();
            let mut session = test_session(receiver);
            session.login = Some(login);
            session.deferred = Some(Vec::new());
            replace_session(store, session, reconnect);
            Self { steps, events }
        }

        fn accept(&self, store: &mut Store, id: Uuid) {
            self.steps
                .send(LoginStep::Finished(Ok(Accepted { id, trust: None })))
                .unwrap();
            self.events
                .send(Event::Active {
                    region: "test".into(),
                })
                .unwrap();
            vesper_poll(store);
        }

        fn say(&self, text: &str) {
            let conversation = match text {
                "nearby" => Target::Nearby,
                _ => Target::Im(BEN),
            };
            let from = Speaker {
                id: BEN,
                name: "Ben".into(),
                kind: SpeakerKind::Avatar,
            };
            let text = text.into();
            self.events
                .send(Event::Message {
                    conversation,
                    from,
                    text,
                })
                .unwrap();
        }

        fn fail(&self, store: &mut Store, end: End) {
            let warning = "synthetic";
            self.steps
                .send(LoginStep::Finished(Err(Failure { end, warning })))
                .unwrap();
            vesper_poll(store);
        }
    }

    fn draft(store: &Store) -> Option<&str> {
        store.chats.active().map(|chat| chat.draft.as_str())
    }

    fn interrupted(folder: &Folder) -> Store {
        let mut store = Store::default();
        let attempt = Attempt::start(&mut store, false);
        attempt.accept(&mut store, ADA);
        let session = store.session.as_ref().unwrap();
        assert_eq!(session.connection.avatar, Some(ADA.to_string()));
        start_inbox(&mut store, &folder.0, SAVED);
        store.chats.open(None);
        store.chats.edit("unsent".into());
        attempt
            .events
            .send(Event::Closed(CloseReason::TimedOut))
            .unwrap();
        vesper_poll(&mut store);
        store
    }

    #[test]
    fn chats_stay_open_and_editable_from_a_cold_start_to_the_next_connection() {
        let folder = Folder::new("resume");
        drop(interrupted(&folder));
        let mut store = folder.resume(ADA).unwrap();
        assert_eq!(draft(&store), Some("unsent"));
        for end in [End::Interrupted, End::Refused, End::Interrupted] {
            let attempt = Attempt::start(&mut store, true);
            let state = &store.session.as_ref().unwrap().connection;
            assert!(state.end.is_none() && state.region.is_none());
            attempt.fail(&mut store, end);
            assert_eq!(store.session.as_ref().unwrap().connection.end, Some(end));
            assert_eq!(draft(&store), Some("unsent"));
        }
        let attempt = Attempt::start(&mut store, true);
        store.chats.edit("written while reconnecting".into());
        vesper_send(&mut store);
        attempt.accept(&mut store, ADA);
        vesper_send(&mut store);
        start_inbox(&mut store, &folder.0, SAVED);
        let chat = store.chats.active().unwrap();
        assert_eq!(chat.draft, "written while reconnecting");
        assert!(chat.messages.is_empty());
        drop(store);
        assert_eq!(
            draft(&folder.resume(ADA).unwrap()),
            Some("written while reconnecting")
        );
    }

    #[test]
    fn another_avatar_never_sees_the_resumed_chats() {
        let folder = Folder::new("other");
        drop(interrupted(&folder));
        assert!(folder.resume(BEN).unwrap().chats.active().is_none());
        for reconnect in [true, false] {
            let mut store = folder.resume(ADA).unwrap();
            let attempt = Attempt::start(&mut store, reconnect);
            assert_eq!(draft(&store).is_some(), reconnect);
            attempt.accept(&mut store, BEN);
            assert!(store.chats.active().is_none());
            vesper_logout(&mut store);
            attempt
                .events
                .send(Event::Closed(CloseReason::LoggedOut))
                .unwrap();
            vesper_poll(&mut store);
            Attempt::start(&mut store, false).accept(&mut store, ADA);
            assert_eq!(draft(&store), Some("unsent"));
        }
    }

    #[test]
    fn a_withheld_session_reopens_only_after_an_accepted_login() {
        let folder = Folder::new("withheld");
        let mut store = interrupted(&folder);
        Attempt::start(&mut store, true).fail(&mut store, End::Refused);
        assert!(folder.withhold(&store, ADA));
        // The app can end here. Nothing in memory may be needed to keep the chats closed.
        for _ in 0..2 {
            assert!(folder.resume(ADA).is_none());
        }
        assert!(folder.resume(BEN).is_some());

        // Logging in again, in the same launch or a later one, brings the drafts back.
        for mut store in [store, Store::default()] {
            let attempt = Attempt::start(&mut store, false);
            assert!(folder.withhold(&store, ADA));
            attempt.accept(&mut store, ADA);
            start_inbox(&mut store, &folder.0, SAVED);
            assert_eq!(draft(&store), Some("unsent"));
            drop(store);
            assert_eq!(draft(&folder.resume(ADA).unwrap()), Some("unsent"));
        }

        let file = folder.0.join(format!("{TEST_SERVICE}-{ADA}.sqlite"));
        std::fs::write(file, b"unreadable").unwrap();
        assert!(!folder.withhold(&interrupted(&Folder::new("other-file")), ADA));
    }

    #[test]
    fn a_declined_resume_changes_nothing() {
        let folder = Folder::new("declined");
        let mut store = Store::default();
        let blocked = folder.0.join(format!("{TEST_SERVICE}-{ADA}.sqlite"));
        std::fs::create_dir(&blocked).unwrap();
        assert!(!folder.resume_into(&mut store, ADA, SAVED));
        assert!(store.session.is_none());
        std::fs::remove_dir(&blocked).unwrap();

        // Another session ID would delete these drafts.
        let mut store = interrupted(&folder);
        assert!(!folder.resume_into(&mut store, ADA, BEN));
        assert_eq!(draft(&store), Some("unsent"));
        drop(store);
        assert_eq!(draft(&folder.resume(ADA).unwrap()), Some("unsent"));
    }

    /// Enter the region, receive two direct messages and one nearby, and stop before the inbox.
    fn enter_with_messages(store: &mut Store, id: Uuid) -> Attempt {
        let attempt = Attempt::start(store, true);
        attempt
            .steps
            .send(LoginStep::Finished(Ok(Accepted { id, trust: None })))
            .unwrap();
        attempt
            .events
            .send(Event::Active {
                region: "test".into(),
            })
            .unwrap();
        for text in ["first", "nearby", "second"] {
            attempt.say(text);
        }
        attempt
    }

    fn direct(store: &mut Store) -> Vec<String> {
        store.chats.open(Some(Person {
            id: BEN.to_string(),
            name: "Ben".into(),
        }));
        let chat = store.chats.active().unwrap();
        chat.messages.iter().map(|row| row.text.clone()).collect()
    }

    #[test]
    fn signing_out_while_reconnecting_keeps_messages_that_already_arrived() {
        for polled in [false, true] {
            for (id, kept) in [(ADA, true), (BEN, false)] {
                let folder = Folder::new("sign-out");
                let mut store = interrupted(&folder);
                let attempt = enter_with_messages(&mut store, id);
                if polled {
                    vesper_poll(&mut store);
                }
                assert!(vesper_sign_out(&mut store));
                // iOS may end the app before it polls again.
                if polled {
                    attempt.say("late");
                    let closed = Event::Closed(CloseReason::LoggedOut);
                    attempt.events.send(closed).unwrap();
                    vesper_poll(&mut store);
                }
                drop(store);
                let mut store = Store::default();
                assert!(folder.resume_into(&mut store, ADA, BEN));
                assert_eq!(draft(&store), None);
                let expected: &[&str] = if kept { &["first", "second"] } else { &[] };
                assert_eq!(direct(&mut store), expected);
                store.chats.open(None);
                let nearby = store.chats.active().unwrap();
                assert!(nearby.draft.is_empty() && nearby.messages.is_empty());
            }
        }
    }

    #[test]
    fn a_message_waits_for_storage_that_fails_briefly() {
        enum Then {
            Reconnect,
            SignOut,
            Clear,
        }
        for then in [Then::Reconnect, Then::SignOut, Then::Clear] {
            let folder = Folder::new("brief");
            let mut store = interrupted(&folder);
            let attempt = enter_with_messages(&mut store, ADA);
            let closed = Event::Closed(CloseReason::ClosedBySimulator);
            attempt.events.send(closed).unwrap();
            // Nothing can be written while the folder is gone.
            let moved = folder.0.with_extension("moved");
            std::fs::rename(&folder.0, &moved).unwrap();
            vesper_poll(&mut store);
            assert!(!store.chats.saving());
            std::fs::rename(&moved, &folder.0).unwrap();
            let (saved, expected): (_, &[&str]) = match then {
                Then::Reconnect => (SAVED, &["first", "second"]),
                Then::SignOut => (BEN, &["first", "second"]),
                Then::Clear => (SAVED, &[]),
            };
            match then {
                Then::Reconnect => {}
                Then::SignOut => assert!(vesper_sign_out(&mut store)),
                Then::Clear => vesper_clear_history(&mut store),
            }
            Attempt::start(&mut store, true).accept(&mut store, ADA);
            start_inbox(&mut store, &folder.0, saved);
            assert!(store.chats.saving());
            if !matches!(then, Then::SignOut) {
                assert_eq!(draft(&store), Some("unsent"));
            }
            assert_eq!(direct(&mut store), expected);
            drop(store);
            let mut store = Store::default();
            assert!(folder.resume_into(&mut store, ADA, saved));
            assert_eq!(direct(&mut store), expected);
        }
    }

    #[test]
    fn a_held_message_survives_only_a_failed_clear() {
        for blocked in [true, false] {
            let folder = Folder::new(if blocked { "unclear" } else { "clear" });
            let mut store = interrupted(&folder);
            let attempt = Attempt::start(&mut store, true);
            attempt.say("held");
            attempt.accept(&mut store, ADA);
            attempt
                .events
                .send(Event::Closed(CloseReason::TimedOut))
                .unwrap();
            vesper_poll(&mut store);
            if blocked {
                let file = folder.0.join(format!("{TEST_SERVICE}-{ADA}.sqlite"));
                std::fs::write(file, b"unreadable").unwrap();
            }
            vesper_clear_history(&mut store);
            assert_eq!(store.chats.saving(), !blocked);
            Attempt::start(&mut store, true).accept(&mut store, ADA);
            start_inbox(&mut store, &folder.0, SAVED);
            let recent = store.chats.snapshot().recent;
            assert_eq!(recent.iter().any(|chat| chat.last.text == "held"), blocked);
        }
    }

    #[test]
    fn sign_out_ends_the_interrupted_session_even_while_its_chats_are_hidden() {
        for hidden in [false, true] {
            let folder = Folder::new(if hidden { "hidden" } else { "shown" });
            let mut store = interrupted(&folder);
            if hidden {
                Attempt::start(&mut store, false).fail(&mut store, End::Refused);
                assert_eq!(draft(&store), None);
            }
            // The history file can't open while its path is gone.
            let moved = folder.0.with_extension("moved");
            std::fs::rename(&folder.0, &moved).unwrap();
            assert!(!vesper_sign_out(&mut store));
            std::fs::rename(&moved, &folder.0).unwrap();
            assert!(vesper_sign_out(&mut store));
            assert_eq!(draft(&folder.resume(ADA).unwrap()), None);
            for reconnect in [true, false] {
                Attempt::start(&mut store, reconnect).accept(&mut store, ADA);
                start_inbox(&mut store, &folder.0, BEN);
                assert_eq!(draft(&store), None);
                store.chats.open(None);
                assert_eq!(draft(&store), Some(""));
                store.chats.edit("new session".into());
                assert!(vesper_sign_out(&mut store));
                store.session.as_mut().unwrap().connection.end = Some(End::Ended);
            }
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
        assert_eq!(state["end"], "ended");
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
            .send(Event::FriendChanged(entry(
                b,
                None,
                Some("Beta Resident"),
                false,
            )))
            .unwrap();
        session.poll(&mut chats);
        let first = chats.snapshot().friends[0].person.clone();
        let second = chats.snapshot().friends[1].person.clone();
        assert_eq!(first.name, "Alex");
        assert_eq!(second.name, "Unknown");
        assert!(!chats.snapshot().friends[1].resolved);
        chats.open(Some(first.clone()));
        chats.edit("first".into());
        chats.open(Some(second.clone()));
        chats.edit("second".into());
        sender
            .send(Event::FriendChanged(entry(
                b,
                Some("Alex"),
                Some("Beta Resident"),
                true,
            )))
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
        sender
            .send(Event::FriendChanged(entry(
                b,
                Some("Zoë Moon"),
                Some("Beta Resident"),
                false,
            )))
            .unwrap();
        session.poll(&mut chats);
        assert!(!chats.snapshot().friends[1].online);
        assert_eq!(
            chats.active().unwrap().peer.as_ref().unwrap().name,
            "Zoë Moon"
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
    fn a_dm_survives_a_reconnect_that_closes_before_inbox_acceptance() {
        for then in ["first login", "reconnect", "relaunch", "sign out"] {
            survives(then);
        }
    }

    fn survives(then: &str) {
        let folder = std::env::temp_dir().join(format!("vesper-{then}-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let owner = Uuid::from_u128(1);
        let mut store = Store::default();
        for attempt in 0..3 {
            if attempt == 2 && then == "sign out" {
                assert!(vesper_sign_out(&mut store));
            }
            if attempt == 2 && matches!(then, "relaunch" | "sign out") {
                store = Store::default();
            }
            let (sender, events) = channel();
            let (steps, login) = channel();
            let mut session = test_session(events);
            session.login = Some(login);
            session.deferred = Some(Vec::new());
            replace_session(&mut store, session, false);
            steps
                .send(LoginStep::Finished(Ok(Accepted {
                    id: owner,
                    trust: None,
                })))
                .unwrap();
            sender
                .send(Event::Active {
                    region: "test".into(),
                })
                .unwrap();
            if attempt < 2 {
                sender
                    .send(Event::Message {
                        conversation: Target::Im(Uuid::from_u128(2)),
                        from: Speaker {
                            id: Uuid::from_u128(2),
                            name: "Alex".into(),
                            kind: SpeakerKind::Avatar,
                        },
                        text: format!("entry {attempt}"),
                    })
                    .unwrap();
            }
            if attempt == 1 || attempt == 0 && then == "first login" {
                sender.send(Event::Closed(CloseReason::TimedOut)).unwrap();
            }
            vesper_poll(&mut store);
            assert!(attempt > 0 || store.chats.snapshot().recent.is_empty());
            start_inbox(&mut store, &folder, SAVED);
            if attempt == 0 {
                sender.send(Event::Closed(CloseReason::TimedOut)).unwrap();
                vesper_poll(&mut store);
            }
        }
        let mut restored = Conversations::default();
        restored.restore(&folder, "proof", owner, SAVED);
        std::fs::remove_dir_all(folder).unwrap();
        assert_eq!(restored.snapshot().unread, 2, "{then}");
        assert_eq!(restored.snapshot().recent[0].last.text, "entry 1");
    }

    #[test]
    fn messages_during_entry_wait_for_acceptance_and_follow_saved_history() {
        let folder = std::env::temp_dir().join(format!("vesper-entry-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let owner = Uuid::from_u128(1);
        let peer = Uuid::from_u128(2);
        for (cancel, count) in [(false, 1), (true, 0), (false, 2)] {
            let (sender, events) = channel();
            let mut session = test_session(events);
            session.avatar = Some(owner);
            session.deferred = Some(Vec::new());
            let mut store = Store {
                session: Some(session),
                ..Store::default()
            };
            sender
                .send(Event::Active {
                    region: "test".into(),
                })
                .unwrap();
            sender
                .send(Event::Message {
                    conversation: Target::Im(peer),
                    from: Speaker {
                        id: peer,
                        name: "Alex".into(),
                        kind: SpeakerKind::Avatar,
                    },
                    text: "arrived".into(),
                })
                .unwrap();
            vesper_poll(&mut store);
            assert!(store.chats.snapshot().recent.is_empty());
            if cancel {
                vesper_logout(&mut store);
            }
            start_inbox(&mut store, &folder, SAVED);
            start_inbox(&mut store, &folder, SAVED);
            assert_eq!(store.chats.snapshot().unread, count);
        }
        std::fs::remove_dir_all(folder).unwrap();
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
