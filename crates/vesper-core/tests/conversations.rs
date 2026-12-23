// SPDX-License-Identifier: MPL-2.0

use vesper_core::{Conversations, Friend, Person};

fn person(id: &str, name: &str) -> Person {
    Person {
        id: id.into(),
        name: name.into(),
    }
}

#[test]
fn friends_replace_in_supplied_order_without_creating_or_removing_chats() {
    let mut chats = Conversations::default();
    let empty = chats.snapshot();
    assert!(empty.friends.is_empty());
    assert!(empty.recent.is_empty());
    assert!(empty.active.is_none());

    let first = Friend {
        person: person("a", "Zoe"),
        online: false,
    };
    let second = Friend {
        person: person("b", "Ari"),
        online: true,
    };
    chats.replace_friends(vec![first.clone(), second.clone()]);
    assert_eq!(chats.snapshot().friends, &[first.clone(), second.clone()]);
    assert!(chats.snapshot().recent.is_empty());

    chats.record(Some(first.person.clone()), None, "Hello".into(), 50);
    chats.replace_friends(vec![second.clone()]);
    let snapshot = chats.snapshot();
    assert_eq!(snapshot.friends, &[second]);
    assert_eq!(snapshot.recent[0].peer, &first.person);
}

#[test]
fn recent_ims_follow_arrival_and_count_only_unseen_incoming_messages() {
    let mut chats = Conversations::default();
    let a = person("a", "Alex");
    let b = person("b", "Alex");
    chats.record(Some(a.clone()), Some(a.clone()), "One".into(), 20);
    chats.record(Some(b.clone()), Some(b.clone()), "Two".into(), 30);
    chats.record(Some(a.clone()), Some(a.clone()), "Three".into(), 10);
    chats.record(Some(a.clone()), None, "Four".into(), 10);
    chats.record(None, Some(b.clone()), "Nearby".into(), 40);

    let snapshot = chats.snapshot();
    assert_eq!(snapshot.recent.len(), 2);
    let newest = &snapshot.recent[0];
    assert_eq!(newest.peer, &a);
    assert_eq!(newest.last.text, "Four");
    assert_eq!(newest.last.timestamp, 10);
    assert!(newest.last.sender.is_none());
    assert_eq!(newest.unread, 2);
    assert_eq!(snapshot.recent[1].peer, &b);
    assert_eq!(snapshot.recent[1].unread, 1);
    let last_id = newest.last.id;

    chats.open(Some(a.clone()));
    chats.record(Some(a.clone()), Some(a.clone()), "Five".into(), 10);
    let snapshot = chats.snapshot();
    assert_eq!(snapshot.recent[0].unread, 0);
    assert_eq!(snapshot.recent[1].unread, 1);
    let messages = &snapshot.active.unwrap().messages;
    assert_eq!(messages.len(), 4);
    assert_eq!(messages[0].text, "One");
    assert_eq!(messages[1].text, "Three");
    assert_eq!(messages[2].id, last_id);
    assert_ne!(messages[3].id, last_id);
    assert_eq!(messages[3].sender.as_ref(), Some(&a));
    assert_eq!(messages[3].text, "Five");

    chats.close();
    chats.record(Some(a.clone()), Some(a), "Six".into(), 60);
    assert_eq!(chats.snapshot().recent[0].unread, 1);
}

#[test]
fn nearby_and_each_peer_keep_their_drafts_across_switches_and_close() {
    let mut chats = Conversations::default();
    chats.open(None);
    chats.edit("Anyone here?".into());
    chats.open(Some(person("a", "Alex")));
    chats.edit("  🌊\n".into());
    chats.open(Some(person("b", "Alex")));
    assert!(chats.snapshot().active.unwrap().draft.is_empty());
    chats.edit("Later".into());
    chats.close();
    chats.edit("No conversation".into());
    assert!(chats.snapshot().active.is_none());
    assert!(chats.snapshot().recent.is_empty());

    let renamed = person("a", "Lex");
    chats.record(None, Some(renamed.clone()), "Hi".into(), 20);
    chats.open(Some(renamed.clone()));
    let active = chats.snapshot().active.unwrap();
    assert_eq!(active.peer.as_ref(), Some(&renamed));
    assert_eq!(active.draft, "  🌊\n");
    assert!(active.messages.is_empty());

    chats.open(None);
    let nearby = chats.snapshot().active.unwrap();
    assert!(nearby.peer.is_none());
    assert_eq!(nearby.draft, "Anyone here?");
    assert_eq!(nearby.messages[0].text, "Hi");
    assert_eq!(nearby.messages[0].sender.as_ref(), Some(&renamed));
    chats.open(Some(person("b", "Alex")));
    assert_eq!(chats.snapshot().active.unwrap().draft, "Later");
}

#[test]
fn repeating_the_same_words_in_the_same_second_keeps_both_messages() {
    let mut chats = Conversations::default();
    for _ in 0..2 {
        chats.record(None, Some(person("a", "Alex")), "Again".into(), 10);
    }
    chats.open(None);
    let messages = &chats.snapshot().active.unwrap().messages;
    assert_eq!(messages.len(), 2);
    assert_ne!(messages[0].id, messages[1].id);
    assert_eq!(messages[0].text, "Again");
    assert_eq!(messages[1].text, "Again");
}
