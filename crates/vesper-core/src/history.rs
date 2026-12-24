// SPDX-License-Identifier: MPL-2.0

use super::{Conversation, Conversations, Message, Person, Source};
use rusqlite::{Connection, Error, OptionalExtension, Result, Row, params};
use std::{path::Path, time::Duration};
use uuid::Uuid;

pub(super) const PAGE: usize = 50;

#[derive(Default)]
pub(super) struct History {
    db: Option<Connection>,
    pub warning: Option<&'static str>,
    pub before: Option<u64>,
}

fn open(directory: &Path, service: &str, owner: Uuid) -> Result<Connection> {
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
        tx.execute_batch(
            "CREATE TABLE account(service TEXT NOT NULL, owner TEXT NOT NULL, version INTEGER NOT NULL);
             CREATE TABLE threads(peer TEXT PRIMARY KEY, name TEXT NOT NULL, last INTEGER UNIQUE NOT NULL,
                                  unread INTEGER NOT NULL CHECK(unread >= 0));
             CREATE TABLE messages(id INTEGER PRIMARY KEY, peer TEXT NOT NULL, sender TEXT, name TEXT,
                                   source TEXT NOT NULL, body TEXT NOT NULL, stamp INTEGER NOT NULL);
             CREATE INDEX timeline ON messages(peer, id);",
        )?;
        tx.execute(
            "INSERT INTO account VALUES (?, ?, 1)",
            (service, owner.to_string()),
        )?;
        tx.commit()?;
        db.close().map_err(|(_, error)| error)?;
        pending
            .persist_noclobber(&path)
            .map_err(|_| Error::InvalidPath(path.clone()))?;
    }
    let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    db.busy_timeout(Duration::from_millis(100))?;
    db.execute_batch(
        "PRAGMA secure_delete=ON; PRAGMA temp_store=MEMORY; PRAGMA trusted_schema=OFF;",
    )?;
    db.query_row(
        "SELECT 1 FROM account WHERE service=? AND owner=? AND version=1",
        (service, owner.to_string()),
        |_| Ok(()),
    )?;
    Ok(db)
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
    let id: String = row.get(6)?;
    if !Uuid::try_parse(&id).is_ok_and(|uuid| uuid.to_string() == id) {
        return Err(Error::InvalidQuery);
    }
    Ok(Conversation {
        peer: Some(Person {
            id,
            name: row.get(7)?,
        }),
        messages: vec![message(row)?],
        unread: row.get(8)?,
        earlier: row.get(9)?,
        direct: row.get(10)?,
        ..Conversation::default()
    })
}

impl History {
    fn run<T>(&mut self, action: impl FnOnce(&mut Connection) -> Result<T>) -> Option<T> {
        match action(self.db.as_mut()?) {
            Ok(value) => Some(value),
            Err(_) => {
                self.db = None;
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
        let Some(peer) = &chat.peer else { return };
        let row = chat.messages.last().unwrap();
        self.run(|db| {
            let tx = db.transaction()?;
            tx.execute("INSERT INTO messages VALUES (?, ?, ?, ?, ?, ?, ?)",
                params![row.id, peer.id, row.sender.as_ref().map(|p| &p.id),
                    row.sender.as_ref().map(|p| &p.name), source_name(row.source)?, row.text, row.timestamp])?;
            tx.execute(
                "INSERT INTO threads VALUES (?, ?, ?, ?)
                 ON CONFLICT(peer) DO UPDATE SET name=excluded.name, last=excluded.last, unread=excluded.unread",
                params![peer.id, peer.name, row.id, chat.unread])?;
            tx.commit()
        });
    }

    pub fn update(&mut self, peer: Option<&Person>, row: &Message) {
        let Some(peer) = peer else { return };
        self.run(|db| {
            let count = db.execute(
                "UPDATE messages SET source=? WHERE id=? AND peer=?",
                (source_name(row.source)?, row.id, &peer.id),
            )?;
            if count != 1 {
                return Err(Error::QueryReturnedNoRows);
            }
            Ok(())
        });
    }

    pub fn read(&mut self, peer: &Person) {
        self.run(|db| db.execute("UPDATE threads SET unread=0 WHERE peer=?", [&peer.id]));
    }
}

impl Conversations {
    /// Call once the service has confirmed the avatar and the app accepts the login.
    pub fn restore(&mut self, directory: &Path, service: &str, owner: Uuid) {
        if self.history.db.is_some() || self.history.warning.is_some() {
            return;
        }
        let Ok(db) = open(directory, service, owner) else {
            self.history.warning =
                Some("Can’t open DM history. New messages won’t be saved. Sign in again to retry.");
            return;
        };
        self.history.db = Some(db);
        if let Some((last, unread)) = self.history.run(|db| {
            db.query_row(
                "SELECT coalesce(max(last),0), coalesce(sum(unread),0) FROM threads",
                [],
                |row| Ok((row.get::<_, u64>(0)?, row.get(1)?)),
            )
        }) {
            self.last_id = self.last_id.max(last);
            self.unread = unread;
            self.history.before = Some(i64::MAX as u64);
            self.more_chats();
        }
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
            if let Some(friend) = self.friends.iter().find(|f| f.person.id == peer.id) {
                peer.name.clone_from(&friend.person.name);
            }
            self.conversations.push(chat);
        }
    }

    pub fn earlier(&mut self) {
        let Some(index) = self.active else { return };
        let chat = &mut self.conversations[index];
        if !chat.earlier {
            return;
        }
        let peer = &chat.peer.as_ref().unwrap().id;
        let before = chat.messages[0].id;
        if let Some(mut rows) = self.history.run(|db| {
            db.prepare(
                "SELECT id, sender, name, source, body, stamp FROM messages
                        WHERE peer=? AND id<? ORDER BY id DESC LIMIT ?",
            )?
            .query_map((peer, before, PAGE + 1), message)?
            .collect::<Result<Vec<_>>>()
        }) {
            chat.earlier = rows.len() > PAGE;
            rows.truncate(PAGE);
            rows.reverse();
            rows.append(&mut chat.messages);
            chat.messages = rows;
        }
    }

    pub fn clear_history(&mut self) {
        if self
            .history
            .run(|db| {
                let tx = db.transaction()?;
                tx.execute("DELETE FROM messages", [])?;
                tx.execute("DELETE FROM threads", [])?;
                tx.commit()
            })
            .is_none()
        {
            self.history.warning =
                Some("Couldn’t clear DM history. Changes won’t be saved. Sign in again to retry.");
            return;
        }
        for chat in &mut self.conversations {
            if chat.peer.is_some() {
                chat.messages.clear();
                chat.direct = false;
                chat.unread = 0;
                chat.earlier = false;
            }
        }
        self.history.before = None;
        self.unread = 0;
    }
}
