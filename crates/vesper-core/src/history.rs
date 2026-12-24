// SPDX-License-Identifier: MPL-2.0

use super::{Conversation, Conversations, Message, Person, Source};
use rusqlite::{Connection, Error, OptionalExtension, Result, Row, TransactionBehavior, params};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use uuid::Uuid;

pub(super) const PAGE: usize = 50;

const HISTORY: &str = "
    CREATE TABLE account(service TEXT NOT NULL, owner TEXT NOT NULL, version INTEGER NOT NULL);
    CREATE TABLE threads(peer TEXT PRIMARY KEY, name TEXT NOT NULL, last INTEGER UNIQUE NOT NULL,
                         unread INTEGER NOT NULL CHECK(unread >= 0));
    CREATE TABLE messages(id INTEGER PRIMARY KEY, peer TEXT NOT NULL, sender TEXT, name TEXT,
                          source TEXT NOT NULL, body TEXT NOT NULL, stamp INTEGER NOT NULL);
    CREATE INDEX timeline ON messages(peer, id);";

// Where the account's session left off. An empty peer means Nearby, here and in messages.
const PLACES: &str = "
    ALTER TABLE account ADD COLUMN session TEXT;
    ALTER TABLE account ADD COLUMN withheld INTEGER NOT NULL DEFAULT 0;
    CREATE TABLE places(peer TEXT PRIMARY KEY, name TEXT NOT NULL, draft TEXT NOT NULL,
                        reading INTEGER, open INTEGER NOT NULL);
    UPDATE account SET version=2;";

#[derive(Default)]
pub(super) struct History {
    db: Option<Connection>,
    pub warning: Option<&'static str>,
    pub before: Option<u64>,
    file: Option<(PathBuf, String, Uuid)>,
    ended: bool,
    optional: bool,
}

struct Place {
    peer: Option<Person>,
    draft: String,
    reading: Option<u64>,
    open: bool,
}

fn key(peer: Option<&Person>) -> &str {
    peer.map_or("", |peer| &peer.id)
}

fn person(id: String, name: String) -> Result<Person> {
    if !Uuid::try_parse(&id).is_ok_and(|uuid| uuid.to_string() == id) {
        return Err(Error::InvalidQuery);
    }
    Ok(Person { id, name })
}

/// An error from `enter` undoes the upgrade and anything `enter` changed.
fn open(
    directory: &Path,
    service: &str,
    owner: Uuid,
    enter: impl FnOnce(&Connection) -> Result<()>,
) -> Result<Connection> {
    if owner.is_nil()
        || service.is_empty()
        || !directory.is_absolute()
        || !service.chars().all(char::is_alphanumeric)
    {
        return Err(Error::InvalidQuery);
    }
    let path = directory.join(format!("{service}-{owner}.sqlite"));
    let path_error = |_| Error::InvalidPath(path.clone());
    if !path.try_exists().map_err(path_error)? {
        let pending = tempfile::NamedTempFile::new_in(directory).map_err(path_error)?;
        let mut db = Connection::open(pending.path())?;
        let tx = db.transaction()?;
        tx.execute_batch(HISTORY)?;
        tx.execute(
            "INSERT INTO account VALUES (?, ?, 1)",
            (service, owner.to_string()),
        )?;
        tx.execute_batch(PLACES)?;
        tx.commit()?;
        db.close().map_err(|(_, error)| error)?;
        pending
            .persist_noclobber(&path)
            .map_err(|_| Error::InvalidPath(path.clone()))?;
    }
    let mut db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    db.busy_timeout(Duration::from_millis(100))?;
    db.execute_batch(
        "PRAGMA secure_delete=ON; PRAGMA temp_store=MEMORY; PRAGMA trusted_schema=OFF;",
    )?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    match tx.query_row(
        "SELECT version FROM account WHERE service=? AND owner=?",
        (service, owner.to_string()),
        |row| row.get(0),
    )? {
        1 => tx.execute_batch(PLACES)?,
        2 => {}
        _ => return Err(Error::InvalidQuery),
    }
    enter(&tx)?;
    tx.commit()?;
    Ok(db)
}

/// Drafts, Nearby and places outlive only the session that wrote them. Another session, or none,
/// deletes them.
fn enter(db: &Connection, session: Option<Uuid>) -> Result<()> {
    if session.is_some_and(|id| id.is_nil()) {
        return Err(Error::InvalidQuery);
    }
    let session = session.map(|id| id.to_string());
    let previous: Option<String> =
        db.query_row("SELECT session FROM account", [], |row| row.get(0))?;
    if session.is_none() || session != previous {
        db.execute("DELETE FROM places", [])?;
        db.execute("DELETE FROM messages WHERE peer=''", [])?;
        db.execute("UPDATE account SET session=?", [session])?;
    }
    Ok(())
}

/// The service refused this session or asked for a code. Returns whether that is saved, so the
/// session can't reopen until the service accepts a login. Any other session is left alone.
pub fn withhold(directory: &Path, service: &str, owner: Uuid, session: Uuid) -> bool {
    open(directory, service, owner, |db| {
        let sql = "UPDATE account SET withheld=1 WHERE session=?";
        match db.execute(sql, [session.to_string()])? {
            1 => Ok(()),
            _ => Err(Error::QueryReturnedNoRows),
        }
    })
    .is_ok()
}

fn source_name(source: Source) -> Result<&'static str> {
    Ok(match source {
        Source::Avatar => "avatar",
        Source::Object => "object",
        Source::System => "system",
        Source::Pending => "pending",
        Source::Acknowledged => "acknowledged",
        Source::Unconfirmed => "unconfirmed",
        Source::Failed => "failed",
        Source::Sample => return Err(Error::InvalidQuery),
    })
}

fn message(row: &Row<'_>) -> Result<Message> {
    let source = match row.get::<_, String>(3)?.as_str() {
        "avatar" => Source::Avatar,
        "object" => Source::Object,
        "system" => Source::System,
        "pending" | "unconfirmed" => Source::Unconfirmed,
        "acknowledged" => Source::Acknowledged,
        "failed" => Source::Failed,
        _ => return Err(Error::InvalidQuery),
    };
    let sender = match row.get(1)? {
        Some(id) => Some(Person {
            id,
            name: row.get(2)?,
        }),
        None => None,
    };
    if sender.is_some() != matches!(source, Source::Avatar | Source::Object | Source::System) {
        return Err(Error::InvalidQuery);
    }
    let mut message = Message {
        id: row.get(0)?,
        sender,
        source,
        text: row.get(4)?,
        timestamp: row.get(5)?,
        retry: None,
    };
    message.refresh_retry();
    Ok(message)
}

const PREVIEW: &str =
    "SELECT m.id, m.sender, m.name, m.source, m.body, m.stamp, t.peer, t.name, t.unread,
            EXISTS(SELECT 1 FROM messages WHERE peer=t.peer AND id<t.last),
            EXISTS(SELECT 1 FROM messages WHERE peer=t.peer AND
                   ((source='avatar' AND sender=t.peer) OR
                    source IN ('pending','acknowledged','unconfirmed','failed')))
     FROM threads t LEFT JOIN messages m ON m.id=t.last AND m.peer=t.peer";

fn preview(row: &Row<'_>) -> Result<Conversation> {
    Ok(Conversation {
        peer: Some(person(row.get(6)?, row.get(7)?)?),
        messages: vec![message(row)?],
        unread: row.get(8)?,
        earlier: row.get(9)?,
        direct: row.get(10)?,
        ..Conversation::default()
    })
}

// Only a conversation that was opened has a place to update.
fn save_place(db: &Connection, chat: &Conversation) -> Result<()> {
    db.execute(
        "UPDATE places SET draft=?, reading=? WHERE peer=?",
        (&chat.draft, chat.reading, key(chat.peer.as_ref())),
    )?;
    Ok(())
}

fn place(row: &Row<'_>) -> Result<Place> {
    let id: String = row.get(0)?;
    Ok(Place {
        peer: if id.is_empty() {
            None
        } else {
            Some(person(id, row.get(1)?)?)
        },
        draft: row.get(2)?,
        reading: row.get(3)?,
        open: row.get(4)?,
    })
}

impl History {
    fn run<T>(&mut self, action: impl FnOnce(&mut Connection) -> Result<T>) -> Option<T> {
        match action(self.db.as_mut()?) {
            Ok(value) => Some(value),
            Err(_) => {
                if !self.optional {
                    self.db = None;
                }
                self.warning = Some(
                    "DM history unavailable. Changes won’t be saved. Check storage and sign in again.",
                );
                None
            }
        }
    }

    pub fn lookup(&mut self, peer: &str) -> Option<Conversation> {
        self.before?;
        self.run(|db| {
            db.query_row(&format!("{PREVIEW} WHERE t.peer=?"), [peer], preview)
                .optional()
        })?
    }

    pub fn append(&mut self, chat: &Conversation) {
        let peer = chat.peer.as_ref();
        if self.ended && peer.is_none() {
            return;
        }
        let row = chat.messages.last().unwrap();
        self.run(|db| {
            let tx = db.transaction()?;
            tx.execute("INSERT INTO messages VALUES (?, ?, ?, ?, ?, ?, ?)",
                params![row.id, key(peer), row.sender.as_ref().map(|p| &p.id),
                    row.sender.as_ref().map(|p| &p.name), source_name(row.source)?, row.text, row.timestamp])?;
            if let Some(peer) = peer {
                tx.execute(
                    "INSERT INTO threads VALUES (?, ?, ?, ?)
                     ON CONFLICT(peer) DO UPDATE SET name=excluded.name, last=excluded.last, unread=excluded.unread",
                    params![peer.id, peer.name, row.id, chat.unread])?;
            }
            // Sending moves the draft into the message, so both commit together.
            save_place(&tx, chat)?;
            tx.commit()
        });
    }

    pub fn update(&mut self, peer: Option<&Person>, row: &Message) {
        if self.ended && peer.is_none() {
            return;
        }
        self.run(|db| {
            let count = db.execute(
                "UPDATE messages SET source=? WHERE id=? AND peer=?",
                (source_name(row.source)?, row.id, key(peer)),
            )?;
            if count != 1 {
                return Err(Error::QueryReturnedNoRows);
            }
            Ok(())
        });
    }

    /// Save the open conversation's draft and reading position.
    pub fn keep(&mut self, chat: &Conversation) {
        if !self.ended {
            self.run(|db| save_place(db, chat));
        }
    }

    /// Record which conversation is open, or none for Chats.
    pub fn show(&mut self, chat: Option<&Conversation>) {
        if self.ended {
            return;
        }
        self.run(|db| {
            let tx = db.transaction()?;
            tx.execute("UPDATE places SET open=0 WHERE open", [])?;
            if let Some(chat) = chat {
                let peer = chat.peer.as_ref();
                tx.execute(
                    "INSERT INTO places VALUES (?, ?, '', NULL, 1)
                     ON CONFLICT(peer) DO UPDATE SET name=excluded.name, open=1",
                    (key(peer), peer.map_or("", |peer| &peer.name)),
                )?;
                save_place(&tx, chat)?;
            }
            tx.execute(
                "DELETE FROM places WHERE draft='' AND reading IS NULL AND NOT open",
                [],
            )?;
            tx.commit()
        });
    }

    pub fn rename(&mut self, peer: &Person) {
        self.run(|db| {
            let tx = db.transaction()?;
            for table in ["threads", "places"] {
                tx.execute(
                    &format!("UPDATE {table} SET name=? WHERE peer=?"),
                    (&peer.name, &peer.id),
                )?;
            }
            tx.commit()
        });
    }

    pub fn read(&mut self, peer: &Person) {
        self.run(|db| db.execute("UPDATE threads SET unread=0 WHERE peer=?", [&peer.id]));
    }
}

impl Conversations {
    /// Call once the service has confirmed the avatar and the app accepts the login.
    /// Keep the session ID with the saved login and drop it at sign-out.
    pub fn restore(&mut self, directory: &Path, service: &str, owner: Uuid, session: Uuid) {
        if self.history.db.is_some() {
            self.history.warning = None;
        } else if self.history.warning.is_none() {
            let db = open(directory, service, owner, |db| enter(db, Some(session)));
            self.load(directory, service, owner, db);
        }
        self.history
            .run(|db| db.execute("UPDATE account SET withheld=0 WHERE withheld", []));
    }

    /// Continue a session before any login. False if its login is withheld or its file can't open,
    /// which changes nothing.
    pub fn reopen(&mut self, directory: &Path, service: &str, owner: Uuid, session: Uuid) -> bool {
        let db = open(directory, service, owner, |db| {
            if db.query_row("SELECT withheld FROM account", [], |row| row.get(0))? {
                return Err(Error::InvalidQuery);
            }
            enter(db, Some(session))
        });
        if db.is_err() {
            return false;
        }
        self.load(directory, service, owner, db);
        self.saving()
    }

    fn load(&mut self, directory: &Path, service: &str, owner: Uuid, db: Result<Connection>) {
        self.history.file = Some((directory.into(), service.into(), owner));
        let Ok(db) = db else {
            self.history.warning =
                Some("Can’t open DM history. New messages won’t be saved. Sign in again to retry.");
            return;
        };
        self.history.db = Some(db);
        if let Some((last, unread)) = self.history.run(|db| {
            db.query_row(
                "SELECT (SELECT coalesce(max(id),0) FROM messages), coalesce(sum(unread),0) FROM threads",
                [],
                |row| Ok((row.get::<_, u64>(0)?, row.get(1)?)),
            )
        }) {
            self.last_id = self.last_id.max(last);
            self.unread = unread;
            self.history.before = Some(i64::MAX as u64);
            self.more_chats();
            self.resume();
        }
    }

    fn resume(&mut self) {
        let Some((nearby, places)) = self.history.run(|db| {
            let nearby = db
                .query_row(
                    "SELECT id, sender, name, source, body, stamp,
                            EXISTS(SELECT 1 FROM messages e WHERE e.peer='' AND e.id<m.id)
                     FROM messages m WHERE peer='' ORDER BY id DESC LIMIT 1",
                    [],
                    |row| {
                        Ok(Conversation {
                            messages: vec![message(row)?],
                            earlier: row.get(6)?,
                            ..Conversation::default()
                        })
                    },
                )
                .optional()?;
            let places = db
                .prepare(
                    "SELECT p.peer, coalesce(t.name, p.name), p.draft, p.reading, p.open
                     FROM places p LEFT JOIN threads t ON t.peer=p.peer",
                )?
                .query_map([], place)?
                .collect::<Result<Vec<_>>>()?;
            Ok((nearby, places))
        }) else {
            return;
        };
        self.conversations.extend(nearby);
        let mut open = None;
        for place in places {
            if place.open {
                open = Some(place.peer.clone());
            }
            let index = self.find_or_create(place.peer);
            let chat = &mut self.conversations[index];
            chat.draft = place.draft;
            chat.reading = place.reading;
        }
        if let Some(peer) = open {
            self.open(peer);
        }
    }

    /// Explicit sign-out keeps only direct messages. Returns whether the rest is off this device.
    pub fn end_session(&mut self) -> bool {
        self.history.ended = true;
        // An earlier failure can have closed the connection with drafts still on disk.
        self.history
            .file
            .as_ref()
            .is_none_or(|(directory, service, owner)| {
                open(directory, service, *owner, |db| enter(db, None)).is_ok()
            })
    }

    pub fn more_chats(&mut self) {
        let Some(before) = self.history.before else {
            return;
        };
        let Some(mut page) = self.history.run(|db| {
            db.prepare(&format!(
                "{PREVIEW} WHERE t.last<? ORDER BY t.last DESC LIMIT ?"
            ))?
            .query_map((before, PAGE + 1), preview)?
            .collect::<Result<Vec<_>>>()
        }) else {
            return;
        };
        self.history.before = (page.len() > PAGE).then(|| page[PAGE - 1].messages[0].id);
        page.truncate(PAGE);
        for mut chat in page {
            let peer = chat.peer.as_mut().unwrap();
            if self
                .conversations
                .iter()
                .filter_map(|c| c.peer.as_ref())
                .any(|p| p.id == peer.id)
            {
                continue;
            }
            if let Some(friend) = self
                .friends
                .iter()
                .find(|f| f.resolved && f.person.id == peer.id)
            {
                peer.name.clone_from(&friend.person.name);
            }
            self.conversations.push(chat);
        }
    }

    /// Returns whether a page loaded.
    pub fn earlier(&mut self) -> bool {
        let Some(index) = self.active else {
            return false;
        };
        let chat = &mut self.conversations[index];
        if !chat.earlier {
            return false;
        }
        let before = chat.messages[0].id;
        let Some(mut rows) = self.history.run(|db| {
            db.prepare(
                "SELECT id, sender, name, source, body, stamp FROM messages
                        WHERE peer=? AND id<? ORDER BY id DESC LIMIT ?",
            )?
            .query_map((key(chat.peer.as_ref()), before, PAGE + 1), message)?
            .collect::<Result<Vec<_>>>()
        }) else {
            return false;
        };
        chat.earlier = rows.len() > PAGE;
        rows.truncate(PAGE);
        rows.reverse();
        rows.append(&mut chat.messages);
        chat.messages = rows;
        true
    }

    /// Receive a message only if it can be saved. A failure warns and changes nothing else, so the
    /// caller can try again.
    pub fn receive_saved(
        &mut self,
        peer: Option<Person>,
        sender: Person,
        text: String,
        timestamp: i64,
        source: Source,
    ) -> bool {
        if self.history.db.is_none() {
            return false;
        }
        let (count, last_id, unread) = (self.conversations.len(), self.last_id, self.unread);
        self.history.warning = None;
        self.history.optional = true;
        self.receive(peer, sender, text, timestamp, source);
        self.history.optional = false;
        if self.saving() {
            return true;
        }
        self.conversations.truncate(count);
        for chat in &mut self.conversations {
            if chat.messages.pop_if(|row| row.id > last_id).is_some() {
                chat.unread -= self.unread - unread;
            }
        }
        (self.last_id, self.unread) = (last_id, unread);
        false
    }

    /// Returns whether every direct message is deleted.
    pub fn clear_history(&mut self) -> bool {
        if self
            .history
            .run(|db| {
                let tx = db.transaction()?;
                tx.execute("DELETE FROM messages WHERE peer<>''", [])?;
                tx.execute("DELETE FROM threads", [])?;
                tx.execute("UPDATE places SET reading=NULL WHERE peer<>''", [])?;
                tx.commit()
            })
            .is_none()
        {
            self.history.warning =
                Some("Couldn’t clear DM history. Changes won’t be saved. Sign in again to retry.");
            return false;
        }
        for chat in &mut self.conversations {
            if chat.peer.is_some() {
                chat.messages.clear();
                chat.direct = false;
                chat.unread = 0;
                chat.earlier = false;
                chat.reading = None;
            }
        }
        self.history.before = None;
        self.history.warning = None;
        self.unread = 0;
        true
    }
}
