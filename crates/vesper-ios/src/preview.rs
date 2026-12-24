// SPDX-License-Identifier: MPL-2.0

use std::sync::Mutex;
use vesper_core::{Conversations, Friend, Pending, Person, Source};

pub fn populate(chats: &mut Conversations, now: i64, roster_only: bool) {
    let people = [
        "Mira Vale",
        "Theo Lake",
        "Mira Vale",
        "Éva North",
        "Ali Reed",
    ]
    .into_iter()
    .enumerate()
    .map(|(index, name)| Person {
        id: (100 + index).to_string(),
        name: name.into(),
    })
    .collect::<Vec<_>>();
    chats.replace_friends(
        people
            .iter()
            .enumerate()
            .map(|(i, person)| Friend {
                person: if i == 1 && !roster_only {
                    Person {
                        id: person.id.clone(),
                        name: "Unknown".into(),
                    }
                } else {
                    person.clone()
                },
                online: i != 1 && i != 4,
                resolved: i != 1 || roster_only,
            })
            .collect(),
    );
    if roster_only {
        return;
    }
    for (index, mine, minutes, text) in [
        (4, true, 58, "Thanks, Ali!"),
        (3, false, 44, "Back after dinner."),
        (2, true, 19, "See you there!"),
        (1, false, 5, "I saved you a seat."),
        (0, true, 4, "Is the ferry still running?"),
        (0, false, 2, "Yes, we can catch the next one."),
        (0, false, 1, "Meet us at the pier?"),
    ] {
        let peer = Some(people[index].clone());
        if index == 0 {
            chats.close();
        } else {
            chats.open(peer.clone());
        }
        chats.record(
            peer.clone(),
            if mine { None } else { peer },
            text.into(),
            now - minutes * 60,
        );
    }
    chats.close();
    for (i, (speaker, text)) in [
        (Some(1), "Is the ferry running tonight?"),
        (Some(0), "Just saw it leave the island."),
        (Some(3), "Where do we board?"),
        (None, "By the red lighthouse."),
        (Some(1), "I see you on the pier!"),
        (Some(0), "Give me a minute, I'm on my way."),
    ]
    .into_iter()
    .enumerate()
    {
        chats.record(
            None,
            speaker.map(|index| people[index].clone()),
            text.into(),
            now - (5 - i as i64) * 60,
        );
    }
}

static SENT: Mutex<Option<Pending>> = Mutex::new(None);

/// Send, then type, answer, retry, lose or acknowledge the message as a region would.
pub fn exchange(chats: &mut Conversations, now: i64, step: u8) {
    let Some(active) = chats.snapshot().active else {
        return;
    };
    let peer = active.peer.clone();
    let answer = active
        .messages
        .last()
        .map(|sent| format!("Aye, {}", sent.text));
    let mira = Person {
        id: "00000000-0000-4000-8000-000000000100".into(),
        name: "Mira Vale".into(),
    };
    let mut sent = SENT.lock().expect("one thread runs the sample");
    match step {
        0 => *sent = Some(chats.accepted(now)),
        1 => chats.typing(peer, mira, true),
        2 => {
            chats.typing(peer.clone(), mira.clone(), false);
            chats.receive(peer, mira, answer.unwrap_or_default(), now, Source::Avatar);
        }
        3 => {
            let ticket = active_retry(chats);
            *sent = chats
                .retry(ticket, |_| Some(()))
                .map(|(_, retried)| retried);
        }
        _ => {
            if let Some(sent) = sent.take() {
                chats.settle(sent, step == 5);
            }
        }
    }
}

fn active_retry(chats: &Conversations) -> u64 {
    chats
        .active()
        .and_then(|chat| chat.messages.last()?.retry)
        .unwrap_or_default()
}

/// Conversations long enough to read back through after a restart, with Nearby left far back.
pub fn populate_history(chats: &mut Conversations, now: i64) {
    let mira = Person {
        id: "00000000-0000-4000-8000-000000000100".into(),
        name: "Mira Vale".into(),
    };
    for line in 1..=120 {
        let text = format!("Harbor log {line}");
        let time = now - (120 - line) * 60;
        chats.receive(Some(mira.clone()), mira.clone(), text, time, Source::Avatar);
    }
    for line in 1..=700 {
        let time = now - (700 - line) * 60;
        chats.receive(
            None,
            mira.clone(),
            format!("Tide log {line}"),
            time,
            Source::Avatar,
        );
    }
    chats.open(None);
    while chats.earlier() {}
    let place = chats.active().map(|nearby| nearby.messages[59].id);
    chats.reading(place);
    chats.close();
}
