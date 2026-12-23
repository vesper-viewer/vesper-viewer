// SPDX-License-Identifier: MPL-2.0

use serde::Serialize;
use std::cmp::Reverse;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Person {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Friend {
    pub person: Person,
    pub online: bool,
}

#[derive(Serialize)]
pub struct Message {
    pub id: u64,
    pub sender: Option<Person>,
    pub text: String,
    pub timestamp: i64,
}

#[derive(Default, Serialize)]
pub struct Conversation {
    pub peer: Option<Person>,
    pub messages: Vec<Message>,
    pub draft: String,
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
        let index = self.find_or_create(peer);
        let conversation = &mut self.conversations[index];
        if conversation.peer.is_some() && sender.is_some() && self.active != Some(index) {
            conversation.unread += 1;
        }
        self.last_id += 1;
        conversation.messages.push(Message {
            id: self.last_id,
            sender,
            text,
            timestamp,
        });
    }

    pub fn open(&mut self, peer: Option<Person>) {
        let index = self.find_or_create(peer);
        self.conversations[index].unread = 0;
        self.active = Some(index);
    }

    pub fn close(&mut self) {
        self.active = None;
    }

    pub fn edit(&mut self, text: String) {
        if let Some(index) = self.active {
            self.conversations[index].draft = text;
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
            active: self.active.map(|index| &self.conversations[index]),
        }
    }

    fn find_or_create(&mut self, peer: Option<Person>) -> usize {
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
