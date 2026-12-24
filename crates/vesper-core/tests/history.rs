// SPDX-License-Identifier: MPL-2.0

use rusqlite::Connection;
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};
use uuid::Uuid;
use vesper_core::{Conversations, Person, Source};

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
        let mut chats = Conversations::default();
        chats.restore(&self.0, service, Uuid::from_u128(account));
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
    let bytes = fs::read(dir.database()).unwrap();
    for private in [b"nearby only".as_slice(), b"draft only"] {
        assert!(!bytes.windows(private.len()).any(|s| s == private));
    }
    drop(first);

    let mut other = dir.login("proof", 4);
    assert_eq!(other.snapshot().unread, 0);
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
    restored.restore(&dir.0, "proof", Uuid::from_u128(1));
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
    assert!(chats.active().unwrap().draft.is_empty());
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
    chats.restore(&dir.0, "proof", Uuid::from_u128(1));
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
    wrong.restore(&dir.0, "proof", Uuid::from_u128(3));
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
        chats.restore(std::path::Path::new(&folder), "proof", Uuid::from_u128(1));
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
