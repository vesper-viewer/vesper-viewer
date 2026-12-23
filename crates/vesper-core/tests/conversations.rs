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
        resolved: true,
        online: false,
    };
    let second = Friend {
        person: person("b", "Ari"),
        resolved: true,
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

#[test]
fn outcomes_follow_the_accepted_draft_across_switches_and_repeats() {
    use vesper_core::Source;
    let mut chats = Conversations::default();
    let alex = person("a", "Alex");
    chats.open(Some(alex.clone()));
    chats.edit("again".into());
    let first = chats.accepted(10);
    chats.edit("again".into());
    let second = chats.accepted(10);
    chats.edit("next".into());
    chats.rejected("offline".into());
    chats.open(None);
    chats.settle(second, true);
    chats.settle(first, false);
    chats.receive(
        Some(person("a", "System")),
        person("a", "System"),
        "offline".into(),
        11,
        Source::System,
    );
    assert_eq!(chats.snapshot().recent[0].peer, &alex);
    chats.open(Some(alex));
    let active = chats.active().unwrap();
    assert_eq!(active.messages.len(), 3);
    assert_eq!(active.messages[0].source, Source::Unconfirmed);
    assert_eq!(active.messages[1].source, Source::Acknowledged);
    assert_eq!(active.messages[2].source, Source::System);
    assert_eq!(active.draft, "next");
    assert_eq!(active.error.as_deref(), Some("offline"));
}

#[test]
fn typing_follows_identity_without_creating_unread_messages() {
    use vesper_core::Source;
    let mut chats = Conversations::default();
    let a = person("a", "Alex");
    let b = person("b", "Alex");
    chats.typing(Some(a.clone()), a.clone(), true);
    assert!(chats.snapshot().recent.is_empty());
    chats.open(None);
    for speaker in [&a, &a, &b] {
        chats.typing(None, speaker.clone(), true);
    }
    chats.receive(None, a.clone(), "Hi".into(), 10, Source::Avatar);
    assert_eq!(chats.active().unwrap().typing, [b]);
    chats.open(Some(a.clone()));
    assert_eq!(chats.active().unwrap().typing, [a]);
    chats.disconnected();
    assert!(chats.active().unwrap().typing.is_empty());
    chats.open(None);
    assert!(chats.active().unwrap().typing.is_empty());
}

#[test]
fn nearby_actions_select_the_exact_avatar_and_never_an_object_or_system_label() {
    use vesper_core::Source;
    let mut chats = Conversations::default();
    chats.open(None);
    let first = person("a", "Alex");
    let second = person("b", "Alex");
    for (speaker, source) in [
        (&first, Source::Avatar),
        (&second, Source::Avatar),
        (&first, Source::Object),
        (&second, Source::System),
    ] {
        chats.receive(None, speaker.clone(), "Hi".into(), 1, source);
    }
    let lines = &chats.active().unwrap().messages;
    let ids: Vec<_> = lines.iter().map(|line| line.id).collect();
    assert_eq!(chats.nearby_avatar(ids[0]), Some(&first));
    assert_eq!(chats.nearby_avatar(ids[1]), Some(&second));
    assert_eq!(chats.nearby_avatar(ids[2]), None);
    assert_eq!(chats.nearby_avatar(ids[3]), None);
    chats.open(Some(first.clone()));
    chats.edit("For the first Alex".into());
    chats.open(Some(second));
    assert!(chats.active().unwrap().draft.is_empty());
    assert_eq!(chats.nearby_avatar(ids[0]), None);
    chats.open(Some(first));
    assert_eq!(chats.active().unwrap().draft, "For the first Alex");
    assert!(chats.snapshot().recent.is_empty());
}

#[test]
fn incoming_account_name_cannot_replace_a_resolved_friend_or_move_another_chat() {
    let mut chats = Conversations::default();
    let display = person("a", "Zoë Moon");
    let other = person("b", "Zoë Moon");
    let account = person("a", "Alpha Resident");
    chats.replace_friends(vec![Friend {
        person: display.clone(),
        resolved: true,
        online: false,
    }]);
    chats.open(Some(display.clone()));
    chats.edit("keep this".into());
    chats.receive(
        Some(account.clone()),
        account,
        "hello".into(),
        1,
        vesper_core::Source::Avatar,
    );
    assert_eq!(chats.active().unwrap().peer.as_ref(), Some(&display));
    chats.record(Some(other.clone()), None, "newer".into(), 2);
    chats.update_friend(Friend {
        person: display.clone(),
        resolved: true,
        online: true,
    });
    let snapshot = chats.snapshot();
    assert_eq!(snapshot.recent[0].peer, &other);
    assert_eq!(snapshot.recent[1].peer, &display);
    assert_eq!(snapshot.active.unwrap().peer.as_ref(), Some(&display));
    assert_eq!(snapshot.active.unwrap().draft, "keep this");
}

#[test]
fn retry_keeps_one_row_and_rejects_stale_actions() {
    use vesper_core::Source;
    let mut chats = Conversations::default();
    let peer = person("a", "Alex");
    let text = "  again 🌊\n";
    chats.open(Some(peer.clone()));
    chats.edit(text.into());
    let first = chats.accepted(20);
    chats.edit(text.into());
    let second = chats.accepted(21);
    chats.settle(first, false);
    chats.settle(second, true);
    chats.edit("next message".into());
    let ticket = |c: &Conversations| c.active().unwrap().messages[0].retry.unwrap();
    let stale = ticket(&chats);
    let reject = |c: &mut Conversations, token| {
        assert!(c.retry::<()>(token, |_| panic!("stale retry")).is_none());
    };
    chats.open(None);
    chats.edit("nearby draft".into());
    let pending = chats.accepted(22);
    chats.refused(pending);
    let nearby = ticket(&chats);
    reject(&mut chats, stale);
    chats.open(Some(person("b", "Alex")));
    reject(&mut chats, stale);
    chats.open(Some(peer.clone()));
    reject(&mut chats, stale);
    reject(&mut chats, nearby);
    let previous = ticket(&chats);
    chats.disconnected();
    reject(&mut chats, previous);
    let current = ticket(&chats);
    let mut other = Conversations::default();
    other.open(Some(peer.clone()));
    other.edit(text.into());
    let pending = other.accepted(20);
    other.refused(pending);
    reject(&mut other, current);
    assert!(chats.retry::<()>(current, |_| None).is_none());
    reject(&mut chats, current);
    assert_eq!(
        chats.active().unwrap().messages[0].source,
        Source::Unconfirmed
    );
    let retry = ticket(&chats);
    let (_, pending) = chats
        .retry(retry, |original| {
            assert_eq!(original, text);
            Some(())
        })
        .unwrap();
    reject(&mut chats, retry);
    assert_eq!(chats.active().unwrap().messages[0].source, Source::Pending);
    chats.open(None);
    chats.settle(pending, false);
    let (_, near) = chats
        .retry(ticket(&chats), |s| {
            assert_eq!(s, "nearby draft");
            Some(())
        })
        .unwrap();
    chats.open(Some(peer));
    chats.settle(near, true);
    reject(&mut chats, retry);
    let (_, pending) = chats.retry(ticket(&chats), |_| Some(())).unwrap();
    chats.settle(pending, true);
    let active = chats.active().unwrap();
    assert_eq!(active.draft, "next message");
    assert_eq!(active.messages.len(), 2);
    assert_eq!(active.messages[0].timestamp, 20);
    assert_eq!(active.messages[0].id, 1);
    assert_eq!(active.messages[1].id, 2);
    assert!(
        active
            .messages
            .iter()
            .all(|m| m.source == Source::Acknowledged && m.retry.is_none() && m.text == text)
    );
}
