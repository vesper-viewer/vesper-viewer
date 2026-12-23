// SPDX-License-Identifier: MPL-2.0

use vesper_core::{Conversations, Friend, Person};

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
