// SPDX-License-Identifier: MPL-2.0

use rusqlite::Connection;
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};
use uuid::Uuid;
use vesper_core::{Conversations, Friend, Person, Source};

const SESSION: Uuid = Uuid::from_u128(77);

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "vesper-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn login(&self, service: &str, account: u128) -> Conversations {
        self.login_with(service, account, SESSION)
    }

    fn login_with(&self, service: &str, account: u128, session: Uuid) -> Conversations {
        let mut chats = Conversations::default();
        chats.restore(&self.0, service, Uuid::from_u128(account), session);
        assert!(chats.snapshot().history_warning.is_none());
        chats
    }

    fn database(&self) -> PathBuf {
        fs::read_dir(&self.0)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn peer(id: u128) -> Person {
    Person {
        id: Uuid::from_u128(id).to_string(),
        name: "Same name".into(),
    }
}

fn incoming(chats: &mut Conversations, id: u128, text: &str) {
    chats.receive(Some(peer(id)), peer(id), text.into(), 42, Source::Avatar);
}

#[test]
fn private_per_owner_service_and_peer_even_with_matching_labels() {
    let dir = Folder::new();
    let mut first = dir.login("proof", 1);
    incoming(&mut first, 2, "first");
    incoming(&mut first, 2, "first");
    incoming(&mut first, 3, "second");
    first.open(None);
    first.receive(None, peer(2), "nearby only".into(), 0, Source::Avatar);
    first.edit("draft only".into());
    first.open(Some(peer(4)));
    first.edit("draft only".into());
    drop(first);

    let mut other = dir.login("proof", 4);
    assert_eq!(other.snapshot().unread, 0);
    assert!(other.active().is_none());
    for chat in [None, Some(peer(4))] {
        other.open(chat);
        assert!(other.active().unwrap().draft.is_empty());
        assert!(other.active().unwrap().messages.is_empty());
    }
    incoming(&mut other, 2, "separate");
    assert!(dir.login("proofTLS", 1).snapshot().recent.is_empty());

    let mut restored = dir.login("proof", 1);
    let snapshot = restored.snapshot();
    assert_eq!(snapshot.unread, 3);
    assert_eq!(snapshot.recent.len(), 2);
    assert_eq!(snapshot.recent[0].peer, &peer(3));
    assert_eq!(snapshot.recent[1].unread, 2);
    restored.open(Some(peer(2)));
    let rows = &restored.active().unwrap().messages;
    assert_eq!(rows.len(), 2);
    assert!(rows[0].id < rows[1].id);
    assert!(rows.iter().all(|m| m.text == "first" && m.timestamp == 42));
    restored.restore(&dir.0, "proof", Uuid::from_u128(1), SESSION);
    assert_eq!(restored.active().unwrap().messages.len(), 2);
    assert_eq!(dir.login("proof", 1).snapshot().unread, 1);
    restored.clear_history();
    assert!(dir.login("proof", 1).snapshot().recent.is_empty());
    assert_eq!(
        dir.login("proof", 4).snapshot().recent[0].last.text,
        "separate"
    );
}

#[test]
fn pending_is_uncertain_after_restart_and_retry_updates_only_the_original() {
    let dir = Folder::new();
    let mut chats = dir.login("proof", 1);
    chats.open(Some(peer(2)));
    chats.edit("exact  🌊 ".into());
    chats.accepted(52);
    chats.edit("second".into());
    let pending = chats.accepted(51);
    chats.refused(pending);
    chats.edit("temporary".into());
    let old = chats.active().unwrap().messages[1].retry.unwrap();
    drop(chats);
    let mut chats = dir.login("proof", 1);
    chats.open(Some(peer(2)));
    assert_eq!(chats.active().unwrap().draft, "temporary");
    assert!(chats.retry::<()>(old, |_| panic!()).is_none());
    let rows = &chats.active().unwrap().messages;
    assert_eq!(rows[1].source, Source::Failed);
    assert_eq!(rows[0].source, Source::Unconfirmed);
    let ticket = rows[0].retry.unwrap();
    let (_, pending) = chats
        .retry(ticket, |s| {
            assert_eq!(s, "exact  🌊 ");
            Some(())
        })
        .unwrap();
    chats.settle(pending, true);
    let mut restored = dir.login("proof", 1);
    restored.open(Some(peer(2)));
    let rows = &restored.active().unwrap().messages;
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].id, rows[0].source), (1, Source::Acknowledged));
    assert_eq!((rows[1].id, rows[1].source), (2, Source::Failed));
}

#[test]
fn lazy_pages_include_unlisted_peers_and_do_not_shift_receipts_or_revive_cleared_messages() {
    let dir = Folder::new();
    let mut chats = dir.login("proof", 1);
    for i in 0..106 {
        incoming(&mut chats, 2, &i.to_string());
    }
    for i in 3..60 {
        incoming(&mut chats, i, "later");
    }
    drop(chats);
    let mut chats = dir.login("proof", 1);
    assert_eq!(chats.snapshot().recent.len(), 50);
    assert_eq!(chats.snapshot().unread, 163);
    incoming(&mut chats, 2, "new");
    assert_eq!(chats.snapshot().recent[0].unread, 107);
    chats.more_chats();
    assert_eq!(chats.snapshot().recent.len(), 58);
    chats.open(Some(peer(2)));
    assert_eq!(chats.active().unwrap().messages.len(), 52);
    chats.edit("pending".into());
    let send = chats.accepted(50);
    while chats.active().unwrap().earlier {
        chats.earlier();
    }
    chats.settle(send, true);
    let rows = &chats.active().unwrap().messages;
    assert_eq!(rows.len(), 108);
    assert_eq!(rows[0].text, "0");
    assert_eq!(rows[107].source, Source::Acknowledged);
    chats.edit("cleared before receipt".into());
    let late = chats.accepted(50);
    chats.edit("unsent".into());
    chats.clear_history();
    assert_eq!(chats.active().unwrap().draft, "unsent");
    incoming(&mut chats, 2, "new after clear");
    chats.settle(late, true);
    let mut after = dir.login("proof", 1);
    after.open(Some(peer(2)));
    let rows = &after.active().unwrap().messages;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].source, Source::Avatar);
}

#[test]
fn failures_are_visible_and_never_replace_history() {
    let dir = Folder::new();
    let mut chats = dir.login("proof", 1);
    incoming(&mut chats, 2, "saved");
    let path = dir.database();
    let db = Connection::open(&path).unwrap();
    db.execute_batch("BEGIN EXCLUSIVE").unwrap();
    incoming(&mut chats, 2, "locked");
    assert!(chats.snapshot().history_warning.is_some());
    chats.clear_history();
    assert_eq!(chats.snapshot().recent[0].last.text, "locked");
    db.execute_batch("ROLLBACK").unwrap();
    drop(db);
    assert_eq!(
        dir.login("proof", 1).snapshot().recent[0].last.text,
        "saved"
    );
    fs::write(&path, b"unreadable").unwrap();
    let mut chats = Conversations::default();
    chats.restore(&dir.0, "proof", Uuid::from_u128(1), SESSION);
    assert!(chats.snapshot().history_warning.is_some());
    incoming(&mut chats, 2, "temporary");
    assert_eq!(fs::read(&path).unwrap(), b"unreadable");
}

#[test]
fn a_misplaced_database_is_never_opened_as_another_avatar() {
    let dir = Folder::new();
    let mut chats = dir.login("proof", 1);
    incoming(&mut chats, 2, "private");
    drop(chats);
    let original = dir.database();
    let other = dir.0.join(format!("proof-{}.sqlite", Uuid::from_u128(3)));
    fs::copy(&original, &other).unwrap();
    let mut wrong = Conversations::default();
    wrong.restore(&dir.0, "proof", Uuid::from_u128(3), SESSION);
    assert!(wrong.snapshot().history_warning.is_some());
    assert!(wrong.snapshot().recent.is_empty());
    incoming(&mut wrong, 2, "temporary");
    assert_eq!(fs::read(&original).unwrap(), fs::read(&other).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
fn first_open_recovers_after_running_out_of_space() {
    const FOLDER: &str = "VESPER_LIMITED_TEST_FOLDER";
    if let Some(folder) = std::env::var_os(FOLDER) {
        let mut chats = Conversations::default();
        chats.restore(
            std::path::Path::new(&folder),
            "proof",
            Uuid::from_u128(1),
            SESSION,
        );
        assert!(chats.snapshot().history_warning.is_some());
        return;
    }
    let dir = Folder::new();
    let child = std::process::Command::new("sh")
        .args(["-ec", "trap '' XFSZ; ulimit -f 1; exec \"$0\" --exact first_open_recovers_after_running_out_of_space"])
        .arg(std::env::current_exe().unwrap())
        .env(FOLDER, &dir.0)
        .output().unwrap();
    assert!(child.status.success(), "{child:?}");
    incoming(&mut dir.login("proof", 1), 2, "saved");
    assert_eq!(dir.login("proof", 1).snapshot().unread, 1);
}

#[test]
fn a_picture_needs_a_direct_avatar_exchange_even_after_restore() {
    let dir = Folder::new();
    let mut chats = dir.login("proof", 1);
    let id = peer(2).id;
    chats.open(Some(peer(2)));
    chats.edit("a draft".into());
    chats.receive(None, peer(2), "nearby".into(), 1, Source::Avatar);
    for source in [Source::System, Source::Object] {
        chats.receive(Some(peer(2)), peer(2), "notice".into(), 2, source);
    }
    assert!(!chats.has_direct_messages(&id));
    assert!(!chats.snapshot().recent[0].direct);
    incoming(&mut chats, 2, "/me waves");
    let snapshot = chats.snapshot();
    assert_eq!(snapshot.recent.len(), 1);
    assert_eq!(snapshot.recent[0].peer.id, id);
    assert!(snapshot.recent[0].direct);
    chats.open(Some(peer(3)));
    chats.edit("/me nods".into());
    let sent = chats.accepted(3);
    chats.settle(sent, true);
    chats.receive(Some(peer(3)), peer(1), "notice".into(), 4, Source::System);
    drop(chats);

    let mut restored = dir.login("proof", 1);
    assert!(restored.snapshot().recent.iter().all(|row| row.direct));
    assert!(restored.has_direct_messages(&id));
    assert!(restored.has_direct_messages(&peer(3).id));
    assert!(!restored.has_direct_messages(&peer(4).id));
    restored.open(Some(peer(2)));
    assert_eq!(
        restored.active().unwrap().messages.last().unwrap().text,
        "/me waves"
    );
    restored.open(Some(peer(3)));
    assert_eq!(restored.active().unwrap().messages[0].text, "/me nods");
    restored.clear_history();
    assert!(!restored.has_direct_messages(&id));
}

#[test]
fn an_interrupted_account_reopens_where_it_was() {
    let dir = Folder::new();
    let mut chats = dir.login("proof", 1);
    chats.receive(None, peer(2), "nearby line".into(), 7, Source::Avatar);
    chats.open(None);
    chats.edit("nearby draft".into());
    incoming(&mut chats, 2, "hello");
    chats.open(Some(peer(2)));
    chats.edit("private draft".into());
    chats.open(Some(peer(3)));
    chats.edit("first words 🌊".into());
    drop(chats);

    let mut chats = dir.login("proof", 1);
    let open = chats.active().expect("the conversation that was open");
    assert_eq!(open.peer, Some(peer(3)));
    assert!(open.messages.is_empty());
    assert_eq!(open.draft, "first words 🌊");
    chats.open(Some(peer(2)));
    assert_eq!(chats.active().unwrap().draft, "private draft");
    chats.open(None);
    let nearby = chats.active().unwrap();
    assert_eq!(nearby.draft, "nearby draft");
    assert_eq!(nearby.messages[0].text, "nearby line");
    assert_eq!(nearby.messages[0].sender, Some(peer(2)));
    chats.close();
    drop(chats);
    assert!(dir.login("proof", 1).active().is_none());
}

#[test]
fn a_reader_returns_to_the_same_older_message() {
    let dir = Folder::new();
    let mut chats = dir.login("proof", 1);
    for i in 0..230 {
        incoming(&mut chats, 2, &i.to_string());
        chats.receive(None, peer(3), format!("near {i}"), 1, Source::Avatar);
    }
    chats.open(None);
    chats.earlier();
    let nearby = chats.active().unwrap().messages[10].id;
    chats.reading(Some(nearby));
    chats.open(Some(peer(2)));
    while chats.earlier() {}
    let place = chats.active().unwrap().messages[60].id;
    chats.reading(Some(place));
    chats.edit("while reading back".into());
    drop(chats);

    let mut chats = dir.login("proof", 1);
    let chat = chats.active().unwrap();
    assert_eq!(chat.reading, Some(place));
    assert_eq!(chat.draft, "while reading back");
    let row = chat.messages.iter().position(|m| m.id == place).unwrap();
    assert_eq!(chat.messages[row].text, "60");
    assert!(row >= 25, "{row} messages above the reading position");
    chats.open(None);
    let chat = chats.active().unwrap();
    assert_eq!(chat.reading, Some(nearby));
    assert!(chat.messages.iter().any(|m| m.id == nearby));

    chats.open(Some(peer(2)));
    let newest = chats.active().unwrap().messages.last().unwrap().id;
    chats.reading(Some(newest));
    assert_eq!(chats.active().unwrap().reading, None);
    chats.reading(Some(place));
    chats.reading(Some(nearby));
    assert_eq!(chats.active().unwrap().reading, Some(place));
    chats.close();
    incoming(&mut chats, 2, "unseen");
    chats.open(Some(peer(2)));
    assert_eq!(chats.active().unwrap().reading, None);
    chats.reading(Some(place));
    chats.clear_history();
    drop(chats);
    let chats = dir.login("proof", 1);
    let chat = chats.active().unwrap();
    assert_eq!(chat.reading, None);
    assert!(chat.messages.is_empty());
    assert_eq!(chat.draft, "while reading back");
}

#[test]
fn a_send_cut_off_in_nearby_returns_once_and_unconfirmed() {
    let dir = Folder::new();
    let mut chats = dir.login("proof", 1);
    chats.open(None);
    chats.edit("anyone here?".into());
    chats.accepted(5);
    drop(chats);
    let mut chats = dir.login("proof", 1);
    let chat = chats.active().unwrap();
    assert!(chat.draft.is_empty());
    assert_eq!(chat.messages.len(), 1);
    assert_eq!(chat.messages[0].source, Source::Unconfirmed);
    assert!(chat.messages[0].retry.is_some());
    let previous = chat.messages[0].id;
    chats.receive(None, peer(2), "yes".into(), 6, Source::Avatar);
    assert!(chats.active().unwrap().messages[1].id > previous);
    assert!(chats.snapshot().history_warning.is_none());
}

const PRIVATE: [&str; 6] = [
    "nearby draft",
    "nearby line",
    "private draft",
    "nearby late",
    "private late",
    "private unsaved",
];

fn assert_deleted(dir: &Folder) {
    let bytes = fs::read(dir.database()).unwrap();
    for gone in PRIVATE {
        let found = bytes.windows(gone.len()).any(|s| s == gone.as_bytes());
        assert!(!found, "{gone}");
    }
}

fn assert_only_direct_messages(dir: &Folder, mut chats: Conversations) {
    assert!(chats.active().is_none());
    chats.open(None);
    let nearby = chats.active().unwrap();
    assert!(nearby.messages.is_empty() && nearby.draft.is_empty());
    chats.open(Some(peer(2)));
    let chat = chats.active().unwrap();
    assert_eq!(chat.messages[0].text, "kept");
    assert!(chat.draft.is_empty() && chat.reading.is_none());
    assert_deleted(dir);
}

#[test]
fn a_signed_out_session_never_returns_even_when_it_could_not_be_deleted() {
    #[derive(Debug, PartialEq)]
    enum Cut {
        AfterFailedEdit,
        AfterFailedLogin,
        Locked,
        LockedSinceLogin,
        BeforeDeletion,
    }
    for cut in [
        Cut::AfterFailedEdit,
        Cut::AfterFailedLogin,
        Cut::Locked,
        Cut::LockedSinceLogin,
        Cut::BeforeDeletion,
    ] {
        let dir = Folder::new();
        let mut chats = dir.login("proof", 1);
        for text in ["kept", "newer"] {
            incoming(&mut chats, 2, text);
        }
        chats.receive(None, peer(2), "nearby line".into(), 1, Source::Avatar);
        chats.open(None);
        chats.edit("nearby draft".into());
        chats.open(Some(peer(2)));
        chats.edit("private draft".into());
        let first = chats.active().unwrap().messages[0].id;
        chats.reading(Some(first));
        assert!(chats.saving());

        let lock = Connection::open(dir.database()).unwrap();
        if cut != Cut::BeforeDeletion {
            lock.execute_batch("BEGIN IMMEDIATE").unwrap();
        }
        if matches!(cut, Cut::AfterFailedLogin | Cut::LockedSinceLogin) {
            chats = Conversations::default();
            chats.restore(&dir.0, "proof", Uuid::from_u128(1), SESSION);
            assert!(!chats.saving());
        }
        if cut == Cut::AfterFailedEdit {
            chats.edit("private unsaved".into());
            assert!(!chats.saving());
        }
        let recovered = matches!(cut, Cut::AfterFailedEdit | Cut::AfterFailedLogin);
        if recovered {
            lock.execute_batch("ROLLBACK").unwrap();
        }
        // The failure is reported, unless storage recovered in time to finish the job.
        if cut != Cut::BeforeDeletion {
            assert_eq!(chats.end_session(), recovered, "{cut:?}");
        }
        if recovered {
            assert_deleted(&dir);
        }
        drop((chats, lock));
        let next = dir.login_with("proof", 1, Uuid::from_u128(78));
        assert_only_direct_messages(&dir, next);
        // Not even for the login that was signed out.
        assert_only_direct_messages(&dir, dir.login("proof", 1));
    }
}

#[test]
fn sign_out_removes_the_interrupted_session_but_keeps_direct_messages() {
    let dir = Folder::new();
    let mut chats = dir.login("proof", 1);
    incoming(&mut chats, 2, "kept");
    chats.open(None);
    chats.edit("nearby draft".into());
    chats.receive(None, peer(2), "nearby line".into(), 1, Source::Avatar);
    chats.open(Some(peer(2)));
    chats.edit("private draft".into());
    assert!(chats.end_session());
    chats.receive(None, peer(2), "nearby late".into(), 1, Source::Avatar);
    chats.edit("private late".into());
    incoming(&mut chats, 2, "late");
    drop(chats);
    let chats = dir.login("proof", 1);
    assert_eq!(chats.snapshot().recent[0].last.text, "late");
    assert_only_direct_messages(&dir, chats);
}

#[test]
fn a_nearby_reader_returns_to_any_message_since_signing_in() {
    let dir = Folder::new();
    let mut chats = dir.login("proof", 1);
    for i in 0..1200 {
        chats.receive(None, peer(3), i.to_string(), 1, Source::Avatar);
    }
    chats.open(None);
    while chats.earlier() {}
    let place = chats.active().unwrap().messages[40].id;
    chats.reading(Some(place));
    drop(chats);
    for _ in 0..2 {
        let mut chats = dir.login("proof", 1);
        let nearby = chats.active().unwrap();
        assert_eq!(nearby.reading, Some(place));
        let row = nearby.messages.iter().find(|m| m.id == place).unwrap();
        assert_eq!(row.text, "40");
        while chats.earlier() {}
        let rows = &chats.active().unwrap().messages;
        assert!(
            rows.iter()
                .map(|m| &m.text)
                .eq((0..1200).map(|i| i.to_string()).collect::<Vec<_>>().iter())
        );
    }
}

fn first_version(dir: &Folder, version: u32) -> PathBuf {
    let owner = Uuid::from_u128(1);
    let path = dir.0.join(format!("proof-{owner}.sqlite"));
    let db = Connection::open(&path).unwrap();
    db.execute_batch(&format!(
        "CREATE TABLE account(service TEXT NOT NULL, owner TEXT NOT NULL, version INTEGER NOT NULL);
         CREATE TABLE threads(peer TEXT PRIMARY KEY, name TEXT NOT NULL, last INTEGER UNIQUE NOT NULL,
                              unread INTEGER NOT NULL CHECK(unread >= 0));
         CREATE TABLE messages(id INTEGER PRIMARY KEY, peer TEXT NOT NULL, sender TEXT, name TEXT,
                               source TEXT NOT NULL, body TEXT NOT NULL, stamp INTEGER NOT NULL);
         CREATE INDEX timeline ON messages(peer, id);
         INSERT INTO account VALUES ('proof', '{owner}', {version});
         INSERT INTO threads VALUES ('{0}', 'Same name', 9, 1);
         INSERT INTO messages VALUES (4, '{0}', NULL, NULL, 'acknowledged', 'mine', 41);
         INSERT INTO messages VALUES (9, '{0}', '{0}', 'Same name', 'avatar', 'theirs', 42);",
        peer(2).id
    ))
    .unwrap();
    path
}

#[test]
fn existing_history_upgrades_in_place() {
    let dir = Folder::new();
    let path = first_version(&dir, 1);
    let before = fs::read(&path).unwrap();
    let lock = Connection::open(&path).unwrap();
    lock.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let mut blocked = Conversations::default();
    blocked.restore(&dir.0, "proof", Uuid::from_u128(1), SESSION);
    assert!(blocked.snapshot().history_warning.is_some());
    lock.execute_batch("ROLLBACK").unwrap();
    drop(lock);
    assert_eq!(fs::read(&path).unwrap(), before);

    let mut chats = dir.login("proof", 1);
    assert!(chats.active().is_none());
    assert_eq!(chats.snapshot().unread, 1);
    chats.open(Some(peer(2)));
    let rows = &chats.active().unwrap().messages;
    assert_eq!((rows[0].id, rows[0].source), (4, Source::Acknowledged));
    assert_eq!((rows[1].id, rows[1].text.as_str()), (9, "theirs"));
    chats.edit("new draft".into());
    drop(chats);
    let chats = dir.login("proof", 1);
    assert_eq!(chats.active().unwrap().draft, "new draft");
    assert_eq!(chats.active().unwrap().messages.len(), 2);
}

#[test]
fn history_from_a_newer_version_is_left_alone() {
    let dir = Folder::new();
    let path = first_version(&dir, 3);
    let before = fs::read(&path).unwrap();
    let mut chats = Conversations::default();
    chats.restore(&dir.0, "proof", Uuid::from_u128(1), SESSION);
    assert!(chats.snapshot().history_warning.is_some());
    assert!(chats.snapshot().recent.is_empty());
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn an_unresolved_friend_never_replaces_a_known_name() {
    let dir = Folder::new();
    let friend = |name: &str, resolved| Friend {
        person: Person {
            name: name.into(),
            ..peer(2)
        },
        online: true,
        resolved,
    };
    let names = |chats: &Conversations| {
        (
            chats.active().unwrap().peer.as_ref().unwrap().name.clone(),
            chats.snapshot().recent[0].peer.name.clone(),
        )
    };
    let known = ("Same name".to_owned(), "Same name".to_owned());
    let mut chats = dir.login("proof", 1);
    incoming(&mut chats, 2, "hello");
    chats.open(Some(peer(2)));
    chats.replace_friends(vec![friend("Unknown", false)]);
    assert_eq!(names(&chats), known);
    incoming(&mut chats, 2, "again");
    chats.open(Some(friend("Unknown", false).person));
    assert_eq!(names(&chats), known);
    drop(chats);
    let mut chats = dir.login("proof", 1);
    assert_eq!(names(&chats), known);
    chats.update_friend(friend("New name", true));
    drop(chats);
    let renamed = ("New name".to_owned(), "New name".to_owned());
    assert_eq!(names(&dir.login("proof", 1)), renamed);
}

#[test]
fn a_refused_or_outdated_request_never_ends_the_saved_session() {
    let dir = Folder::new();
    let mut chats = dir.login("proof", 1);
    chats.receive(None, peer(2), "nearby line".into(), 1, Source::Avatar);
    chats.open(None);
    chats.edit("unsent".into());
    drop(chats);
    let (owner, other) = (Uuid::from_u128(1), Uuid::from_u128(78));
    let reopens = |session| {
        let saved = fs::read(dir.database()).unwrap();
        let opened = Conversations::default().reopen(&dir.0, "proof", owner, session);
        assert_eq!(saved == fs::read(dir.database()).unwrap(), !opened);
        opened
    };

    let saved = fs::read(dir.database()).unwrap();
    assert!(!vesper_core::withhold(&dir.0, "proof", owner, other));
    assert_eq!(saved, fs::read(dir.database()).unwrap());
    assert!(vesper_core::withhold(&dir.0, "proof", owner, SESSION));
    assert!(!reopens(other) && !reopens(SESSION));

    let chats = dir.login("proof", 1);
    assert_eq!(chats.active().unwrap().draft, "unsent");
    assert_eq!(chats.active().unwrap().messages.len(), 1);
}

#[test]
fn a_message_that_could_not_be_saved_can_be_received_again() {
    let dir = Folder::new();
    let mut chats = dir.login("proof", 1);
    incoming(&mut chats, 2, "saved");
    let receive = |chats: &mut Conversations, id, text: &str| {
        chats.receive_saved(Some(peer(id)), peer(id), text.into(), 42, Source::Avatar)
    };
    let lock = Connection::open(dir.database()).unwrap();
    for level in ["IMMEDIATE", "EXCLUSIVE"] {
        lock.execute_batch(&format!("BEGIN {level}")).unwrap();
        for id in [2, 3] {
            assert!(!receive(&mut chats, id, "held"));
            assert!(!chats.saving());
        }
        let state = chats.snapshot();
        assert_eq!((state.unread, state.recent.len()), (1, 1));
        assert_eq!(state.recent[0].last.text, "saved");
        lock.execute_batch("ROLLBACK").unwrap();
    }
    for id in [2, 3] {
        assert!(receive(&mut chats, id, "held"));
        assert!(chats.saving());
    }
    for chats in [chats, dir.login("proof", 1)] {
        let state = chats.snapshot();
        assert_eq!((state.unread, state.recent.len()), (3, 2));
        assert!(state.recent.iter().all(|row| row.last.text == "held"));
    }
    assert!(!receive(&mut Conversations::default(), 2, "no history"));
}

#[test]
fn a_message_is_not_saved_over_a_conversation_that_could_not_load() {
    let dir = Folder::new();
    let mut chats = dir.login("proof", 1);
    for id in 2..=52 {
        incoming(&mut chats, id, "older");
    }
    drop(chats);
    // The oldest conversation is on the next page, so receiving a message loads it first.
    let mut chats = dir.login("proof", 1);
    let file = Connection::open(dir.database()).unwrap();
    let mark = |source: &str| {
        let sql = "UPDATE messages SET source=? WHERE id=1";
        file.execute(sql, [source]).unwrap();
    };
    let receive = |chats: &mut Conversations, text: &str| {
        chats.receive_saved(Some(peer(2)), peer(2), text.into(), 42, Source::Avatar)
    };
    mark("unreadable");
    assert!(!receive(&mut chats, "first") && !chats.saving());
    assert_eq!(chats.snapshot().unread, 51);
    let count = "SELECT count(*) FROM messages";
    let rows: u32 = file.query_row(count, [], |row| row.get(0)).unwrap();
    assert_eq!(rows, 51);

    mark("avatar");
    assert!(receive(&mut chats, "first") && receive(&mut chats, "second"));
    assert!(chats.saving());
    drop(chats);
    let mut chats = dir.login("proof", 1);
    assert_eq!(chats.snapshot().unread, 53);
    chats.open(Some(peer(2)));
    let texts = chats.active().unwrap().messages.iter().map(|row| &row.text);
    assert_eq!(texts.collect::<Vec<_>>(), ["older", "first", "second"]);
}
