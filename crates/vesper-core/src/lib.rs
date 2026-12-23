// SPDX-License-Identifier: MPL-2.0

use serde::Serialize;
use std::cmp::Reverse;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Person {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Friend {
    pub person: Person,
    pub online: bool,
    pub resolved: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    Avatar,
    Object,
    System,
    Sample,
    Pending,
    Acknowledged,
    Unconfirmed,
    Failed,
}

pub struct Pending {
    conversation: usize,
    message: usize,
}

#[derive(Serialize)]
pub struct Message {
    pub id: u64,
    pub sender: Option<Person>,
    pub source: Source,
    pub text: String,
    pub timestamp: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry: Option<u64>,
}

impl Message {
    // Unlike a conversation's message IDs, a button from another account or
    // an earlier attempt must never match, even after returning to this chat.
    fn refresh_retry(&mut self) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        self.retry = matches!(self.source, Source::Unconfirmed | Source::Failed)
            .then(|| NEXT.fetch_add(1, Ordering::Relaxed));
    }
}

#[derive(Default, Serialize)]
pub struct Conversation {
    pub peer: Option<Person>,
    pub messages: Vec<Message>,
    pub draft: String,
    pub typing: Vec<Person>,
    pub error: Option<String>,
    #[serde(skip)]
    unread: usize,
}

#[derive(Serialize)]
pub struct Recent<'a> {
    pub peer: &'a Person,
    pub last: &'a Message,
    pub unread: usize,
}

#[derive(Serialize)]
pub struct Snapshot<'a> {
    pub friends: &'a [Friend],
    pub recent: Vec<Recent<'a>>,
    pub active: Option<&'a Conversation>,
}

#[derive(Default)]
pub struct Conversations {
    friends: Vec<Friend>,
    conversations: Vec<Conversation>,
    active: Option<usize>,
    last_id: u64,
}

impl Conversations {
    pub fn replace_friends(&mut self, friends: Vec<Friend>) {
        self.friends = friends;
        for chat in &mut self.conversations {
            if let Some(peer) = &mut chat.peer
                && let Some(friend) = self.friends.iter().find(|f| f.person.id == peer.id)
            {
                peer.name.clone_from(&friend.person.name);
            }
        }
    }

    /// Presence and name changes belong to one avatar, even when labels match.
    pub fn update_friend(&mut self, friend: Friend) {
        if let Some(peer) = self
            .conversations
            .iter_mut()
            .filter_map(|c| c.peer.as_mut())
            .find(|p| p.id == friend.person.id)
        {
            peer.name.clone_from(&friend.person.name);
        }
        if let Some(entry) = self
            .friends
            .iter_mut()
            .find(|f| f.person.id == friend.person.id)
        {
            *entry = friend;
        } else {
            self.friends.push(friend);
        }
    }

    /// A missing peer means Nearby. A missing sender means the message is mine.
    /// The timestamp is in Unix seconds. Arrival order determines recency.
    pub fn record(
        &mut self,
        peer: Option<Person>,
        sender: Option<Person>,
        text: String,
        timestamp: i64,
    ) {
        self.append(peer, sender, text, timestamp, Source::Sample);
    }

    pub fn receive(
        &mut self,
        mut peer: Option<Person>,
        sender: Person,
        text: String,
        timestamp: i64,
        source: Source,
    ) {
        if source != Source::Avatar {
            if let Some(target) = &peer
                && let Some(known) = self
                    .conversations
                    .iter()
                    .filter_map(|c| c.peer.as_ref())
                    .find(|p| p.id == target.id)
            {
                peer = Some(known.clone());
            }
        } else {
            self.typing(peer.clone(), sender.clone(), false);
        }
        self.append(peer, Some(sender), text, timestamp, source);
    }

    fn append(
        &mut self,
        peer: Option<Person>,
        sender: Option<Person>,
        text: String,
        timestamp: i64,
        source: Source,
    ) {
        let index = self.find_or_create(peer);
        let conversation = &mut self.conversations[index];
        if conversation.peer.is_some() && sender.is_some() && self.active != Some(index) {
            conversation.unread += 1;
        }
        self.last_id += 1;
        conversation.messages.push(Message {
            id: self.last_id,
            sender,
            source,
            text,
            timestamp,
            retry: None,
        });
    }

    pub fn accepted(&mut self, timestamp: i64) -> Pending {
        let index = self.active.expect("a send requires an open conversation");
        let active = &mut self.conversations[index];
        let text = std::mem::take(&mut active.draft);
        active.error = None;
        let message = active.messages.len();
        let peer = active.peer.clone();
        self.append(peer, None, text, timestamp, Source::Pending);
        Pending {
            conversation: index,
            message,
        }
    }

    pub fn settle(&mut self, pending: Pending, acknowledged: bool) {
        let message = &mut self.conversations[pending.conversation].messages[pending.message];
        message.source = if acknowledged {
            Source::Acknowledged
        } else {
            Source::Unconfirmed
        };
        message.refresh_retry();
    }

    /// The transport refused this send before it could reach the region.
    pub fn failed(&mut self, timestamp: i64) {
        let pending = self.accepted(timestamp);
        let message = &mut self.conversations[pending.conversation].messages[pending.message];
        message.source = Source::Failed;
        message.refresh_retry();
    }

    /// Consume a single retry from the current chat. An immediate refusal
    /// cannot rule out delivery of an earlier attempt, so retain that status.
    pub fn retry<T>(
        &mut self,
        ticket: u64,
        send: impl FnOnce(&str) -> Option<T>,
    ) -> Option<(T, Pending)> {
        let conversation = self.active?;
        let (message, row) = self.conversations[conversation]
            .messages
            .iter_mut()
            .enumerate()
            .find(|(_, row)| row.retry == Some(ticket) && row.sender.is_none())?;
        let Some(id) = send(&row.text) else {
            row.refresh_retry();
            return None;
        };
        row.source = Source::Pending;
        row.retry = None;
        Some((
            id,
            Pending {
                conversation,
                message,
            },
        ))
    }

    pub fn rejected(&mut self, error: String) {
        if let Some(index) = self.active {
            self.conversations[index].error = Some(error);
        }
    }

    pub fn typing(&mut self, peer: Option<Person>, sender: Person, typing: bool) {
        let index = self.find_or_create(peer);
        let people = &mut self.conversations[index].typing;
        people.retain(|person| person.id != sender.id);
        if typing {
            people.push(sender);
        }
    }

    pub fn disconnected(&mut self) {
        self.friends.clear();
        for conversation in &mut self.conversations {
            conversation.typing.clear();
            conversation
                .messages
                .iter_mut()
                .for_each(Message::refresh_retry);
        }
    }

    pub fn nearby_avatar(&self, message: u64) -> Option<&Person> {
        let active = self.active()?;
        if active.peer.is_some() {
            return None;
        }
        active
            .messages
            .iter()
            .find(|m| m.id == message && m.source == Source::Avatar)?
            .sender
            .as_ref()
    }

    pub fn active(&self) -> Option<&Conversation> {
        self.active.map(|index| &self.conversations[index])
    }

    pub fn open(&mut self, peer: Option<Person>) {
        let index = self.find_or_create(peer);
        self.conversations[index].unread = 0;
        self.conversations[index]
            .messages
            .iter_mut()
            .for_each(Message::refresh_retry);
        self.active = Some(index);
    }

    pub fn close(&mut self) {
        self.active = None;
    }

    pub fn edit(&mut self, text: String) {
        if let Some(index) = self.active {
            self.conversations[index].draft = text;
            self.conversations[index].error = None;
        }
    }

    pub fn snapshot(&self) -> Snapshot<'_> {
        let mut recent: Vec<_> = self
            .conversations
            .iter()
            .filter_map(|conversation| {
                Some(Recent {
                    peer: conversation.peer.as_ref()?,
                    last: conversation.messages.last()?,
                    unread: conversation.unread,
                })
            })
            .collect();
        recent.sort_unstable_by_key(|row| Reverse(row.last.id));
        Snapshot {
            friends: &self.friends,
            recent,
            active: self.active(),
        }
    }

    fn find_or_create(&mut self, mut peer: Option<Person>) -> usize {
        if let Some(person) = &mut peer
            && let Some(friend) = self.friends.iter().find(|f| f.person.id == person.id)
        {
            person.name.clone_from(&friend.person.name);
        }
        let id = peer.as_ref().map(|person| &person.id);
        if let Some(index) = self
            .conversations
            .iter()
            .position(|conversation| conversation.peer.as_ref().map(|person| &person.id) == id)
        {
            self.conversations[index].peer = peer;
            return index;
        }
        self.conversations.push(Conversation {
            peer,
            ..Conversation::default()
        });
        self.conversations.len() - 1
    }
}
