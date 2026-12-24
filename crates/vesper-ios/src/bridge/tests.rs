// SPDX-License-Identifier: MPL-2.0

#![allow(unsafe_code)]

use super::{session::*, *};
use serde_json::Value;
use std::time::{Duration, Instant};

const SAVED: &CStr = c"00000000-0000-4000-8000-000000000077";

fn snapshot(store: &mut Store) -> Value {
    vesper_poll(store);
    let data = unsafe { CStr::from_ptr(vesper_snapshot(store)) };
    serde_json::from_slice(data.to_bytes()).unwrap()
}

fn wait(store: &mut Store, check: impl Fn(&Value) -> bool) -> Value {
    let start = Instant::now();
    loop {
        let state = snapshot(store);
        if check(&state) {
            return state;
        }
        assert!(start.elapsed() < Duration::from_secs(75), "{state}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn login(name: &CStr, password: &CStr) -> Store {
    let mut store = begin_login(name, password);
    wait(&mut store, |s| s["connection"]["region"] == "Welcome Area");
    unsafe { vesper_start_inbox(&mut store, c"/tmp".as_ptr(), SAVED.as_ptr()) };
    assert!(snapshot(&mut store)["historyWarning"].is_null());
    store
}

fn begin_login(name: &CStr, password: &CStr) -> Store {
    let mut store = Store::default();
    assert!(unsafe {
        vesper_login(
            &mut store,
            name.as_ptr(),
            password.as_ptr(),
            false,
            c"".as_ptr(),
            false,
        )
    });
    store
}

fn edit(store: &mut Store, text: &str) {
    assert!(unsafe { vesper_edit(store, text.as_ptr(), text.len()) });
}

fn im(store: &mut Store, person: &Value) {
    let id = CString::new(person["id"].as_str().unwrap()).unwrap();
    let name = CString::new(person["name"].as_str().unwrap()).unwrap();
    unsafe { vesper_im(store, id.as_ptr(), name.as_ptr()) }
}

fn exchange(sender: &mut Store, receiver: &mut Store, text: &str) -> Value {
    let before = snapshot(receiver)["active"]["messages"]
        .as_array()
        .unwrap()
        .len();
    edit(sender, text);
    let state = wait(receiver, |s| {
        !s["active"]["typing"].as_array().unwrap().is_empty()
    });
    let speaker = &state["active"]["typing"][0];
    edit(sender, "");
    wait(receiver, |s| s["active"]["typing"] == serde_json::json!([]));
    for i in 0..2 {
        edit(sender, text);
        vesper_send(sender);
        let n = before + i;
        let received = wait(receiver, |s| s["active"]["messages"][n]["text"] == text);
        let line = &received["active"]["messages"][n];
        assert_eq!(line["sender"], *speaker);
        assert_eq!(line["source"], "avatar");
        let sent = wait(sender, |s| {
            s["active"]["messages"][n]["source"] == "acknowledged"
        });
        assert_eq!(sent["active"]["messages"][n]["text"], text);
        assert!(sent["active"]["messages"][n]["sender"].is_null());
        assert_eq!(sent["active"]["draft"], "");
        for state in [&sent, &received] {
            let lines = state["active"]["messages"].as_array().unwrap();
            assert_eq!(lines.len(), n + 1);
            assert!(
                lines
                    .windows(2)
                    .all(|pair| pair[0]["id"].as_u64() < pair[1]["id"].as_u64())
            );
        }
    }
    println!("{text} twice, typing and region acknowledgements for {speaker}");
    speaker.clone()
}

// Stage the missing ACK locally, then exercise real sends and receipts in both chats.
fn retry_once(sender: &mut Store, receiver: &mut Store, text: &str) {
    let before = snapshot(receiver)["active"]["messages"]
        .as_array()
        .unwrap()
        .len();
    sender.chats.edit(text.into());
    let pending = sender.chats.accepted(1);
    sender.chats.settle(pending, false);
    sender.chats.edit("next draft".into());
    let state = snapshot(sender);
    let row = state["active"]["messages"].as_array().unwrap().len() - 1;
    let original = &state["active"]["messages"][row];
    let ticket = original["retry"].as_u64().unwrap();
    vesper_retry(sender, ticket);
    vesper_retry(sender, ticket);
    let sent = wait(sender, |s| {
        s["active"]["messages"][row]["source"] == "acknowledged"
    });
    assert_eq!(sent["active"]["draft"], "next draft");
    assert_eq!(sent["active"]["messages"][row]["id"], original["id"]);
    assert_eq!(
        sent["active"]["messages"].as_array().unwrap().len(),
        row + 1
    );
    vesper_retry(sender, ticket);
    // A later distinct message exposes duplicate deliveries ahead of it.
    vesper_send(sender);
    let received = wait(receiver, |s| {
        s["active"]["messages"][before + 1]["text"].is_string()
    });
    assert_eq!(received["active"]["messages"][before]["text"], text);
    assert_eq!(
        received["active"]["messages"][before + 1]["text"],
        "next draft"
    );
    assert_eq!(
        received["active"]["messages"].as_array().unwrap().len(),
        before + 2
    );
}

fn logout(store: &mut Store) {
    vesper_logout(store);
    wait_for_close(store);
}

fn sign_out(store: &mut Store) {
    assert!(vesper_sign_out(store));
    wait_for_close(store);
}

fn wait_for_close(store: &mut Store) {
    let state = wait(store, |s| !s["connection"]["end"].is_null());
    println!("Closed {}", state["connection"]);
    let warning = &state["connection"]["warning"];
    assert!(warning.is_null() || warning == "The region didn’t confirm sign-out.");
    assert!(
        state["active"]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .all(|line| line["source"] != "pending")
    );
}

#[test]
fn disconnected_send_preserves_the_draft() {
    let mut store = Store::default();
    vesper_nearby(&mut store);
    edit(&mut store, "keep this");
    vesper_send(&mut store);
    let state = snapshot(&mut store);
    assert_eq!(state["active"]["draft"], "keep this");
    assert_eq!(state["active"]["messages"], serde_json::json!([]));
}

#[test]
#[ignore = "scripts/test-local-chat supplies a disposable region and synthetic accounts"]
fn local_chat() {
    let mut input = String::new();
    std::io::stdin().read_line(&mut input).unwrap();
    let password = CString::new(input.trim()).unwrap();
    let mut a = login(c"Ada Resident", &password);
    let mut b = login(c"Ben", &password);
    vesper_nearby(&mut a);
    vesper_nearby(&mut b);
    let ada = exchange(&mut a, &mut b, "Ada nearby 🌊");
    let ben = exchange(&mut b, &mut a, "Ben nearby 🌊");
    assert_ne!(ada["id"], ben["id"]);
    edit(&mut a, "nearby draft");
    let line = snapshot(&mut a)["active"]["messages"][2]["id"]
        .as_u64()
        .unwrap();
    vesper_profile(&mut a, line);
    vesper_profile(&mut a, 0);
    vesper_profile(&mut a, line);
    let state = wait(&mut a, |s| {
        s["connection"]["profile"]["status"] != "loading"
    });
    let profile = &state["connection"]["profile"];
    println!("Profile {profile}");
    assert_eq!(profile["id"], ben["id"]);
    assert_eq!(profile["status"], "ready");
    assert!(!profile["bornOn"].as_str().unwrap().is_empty());
    vesper_profile(&mut a, 0);
    let dismissed = snapshot(&mut a);
    assert!(dismissed["connection"]["profile"].is_null());
    assert_eq!(dismissed["active"]["draft"], "nearby draft");
    assert_eq!(dismissed["active"]["messages"].as_array().unwrap().len(), 4);
    assert_eq!(dismissed["recent"], serde_json::json!([]));
    switch_same_name_profiles(&mut a, line, &ben);
    retry_once(&mut a, &mut b, "Nearby retry 🌊");
    edit(&mut a, "nearby draft");
    im(&mut a, &ben);
    im(&mut b, &ada);
    edit(&mut a, "private draft");
    vesper_nearby(&mut a);
    assert_eq!(snapshot(&mut a)["active"]["draft"], "nearby draft");
    im(&mut a, &ben);
    assert_eq!(snapshot(&mut a)["active"]["draft"], "private draft");
    assert_eq!(exchange(&mut a, &mut b, "Ada IM"), ada);
    assert_eq!(exchange(&mut b, &mut a, "Ben IM"), ben);
    retry_once(&mut a, &mut b, "Private retry 🌊");
    let long = "🌊".repeat(256);
    edit(&mut a, &long);
    vesper_send(&mut a);
    let rejected = snapshot(&mut a);
    assert_eq!(rejected["active"]["draft"], long);
    assert!(
        rejected["active"]["error"]
            .as_str()
            .unwrap()
            .contains("1023")
    );
    edit(&mut b, "last before logout");
    vesper_send(&mut b);
    logout(&mut b);
    wait(&mut a, |s| {
        s["recent"][0]["last"]["text"] == "last before logout"
    });
    wait_for_removal(&ben, 1);
    edit(&mut a, "offline");
    vesper_send(&mut a);
    let failure = wait(&mut a, |s| s["recent"][0]["last"]["source"] == "system");
    assert_eq!(failure["recent"][0]["peer"], ben);
    assert!(
        failure["recent"][0]["last"]["text"]
            .as_str()
            .unwrap()
            .contains("not logged in")
    );
    vesper_nearby(&mut a);
    vesper_profile(&mut a, line);
    sign_out(&mut a);
    drop(a);
    wait_for_removal(&ada, 1);
    let mut fresh = login(c"Ada", &password);
    let ready = snapshot(&mut fresh);
    assert!(ready["active"].is_null());
    assert_eq!(ready["recent"], failure["recent"]);
    vesper_nearby(&mut fresh);
    let nearby = snapshot(&mut fresh);
    assert_eq!(nearby["active"]["draft"], "");
    assert_eq!(nearby["active"]["messages"], serde_json::json!([]));
    assert!(nearby["connection"]["profile"].is_null());
    logout(&mut fresh);
    wait_for_removal(&ada, 2);
    println!("Fresh sign-in restored DMs without Nearby, draft or profile. Both sessions removed.");
    let mut refused = begin_login(c"Ada", c"wrong");
    let state = wait(&mut refused, |s| !s["connection"]["end"].is_null());
    assert!(
        state["connection"]["warning"]
            .as_str()
            .unwrap()
            .contains("refused")
    );
    assert!(state["recent"].as_array().unwrap().is_empty());
}

fn wait_for_removal(avatar: &Value, count: usize) {
    let removed = format!("Remove caps for agent {}", avatar["id"].as_str().unwrap());
    let start = Instant::now();
    while std::fs::read_to_string("OpenSim.log")
        .unwrap()
        .matches(&removed)
        .count()
        < count
    {
        assert!(start.elapsed() < Duration::from_secs(30), "{removed}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn switch_same_name_profiles(store: &mut Store, real_line: u64, ben: &Value) {
    let missing = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    store.chats.receive(
        None,
        Person {
            id: missing.into(),
            name: ben["name"].as_str().unwrap().into(),
        },
        "Same name, unknown avatar".into(),
        0,
        vesper_core::Source::Avatar,
    );
    let missing_line = store.chats.active().unwrap().messages.last().unwrap().id;
    vesper_profile(store, real_line);
    vesper_profile(store, missing_line);
    let state = wait(store, |s| s["connection"]["profile"]["status"] != "loading");
    let profile = &state["connection"]["profile"];
    println!("Same name, missing profile {profile}");
    assert_eq!(
        profile,
        &serde_json::json!({"id": missing, "status": "unavailable"})
    );

    vesper_profile(store, missing_line);
    vesper_profile(store, real_line);
    let state = wait(store, |s| s["connection"]["profile"]["status"] != "loading");
    assert_eq!(state["connection"]["profile"]["id"], ben["id"]);
    assert_eq!(state["connection"]["profile"]["status"], "ready");
    vesper_profile(store, 0);
    let dismissed = snapshot(store);
    assert!(dismissed["connection"]["profile"].is_null());
    assert_eq!(dismissed["active"]["draft"], "nearby draft");
    assert_eq!(dismissed["recent"], serde_json::json!([]));
}

#[test]
#[ignore = "scripts/test-local-chat --friends supplies a region with offline storage"]
fn friends() {
    let mut input = String::new();
    std::io::stdin().read_line(&mut input).unwrap();
    let password = CString::new(input.trim()).unwrap();
    let mut ben = login(c"Ben", &password);
    let roster = wait(&mut ben, |s| s["friends"][0]["person"]["id"].is_string());
    assert_eq!(roster["friends"].as_array().unwrap().len(), 1);
    assert_eq!(roster["friends"][0]["online"], false);
    let peer = &roster["friends"][0]["person"];
    im(&mut ben, peer);
    for n in 0..2 {
        edit(&mut ben, "stored 🌊");
        vesper_send(&mut ben);
        wait(&mut ben, |s| {
            s["active"]["messages"][2 * n + 1]["text"] == "User is not logged in. Message saved."
        });
    }
    edit(&mut ben, "keep this");
    // A late login can reach the region while Cove is still deciding whether to accept it.
    let mut cancelled = begin_login(c"Ada", &password);
    wait(&mut cancelled, |s| s["connection"]["region"].is_string());
    wait(&mut ben, |s| s["friends"][0]["online"] == true);
    vesper_logout(&mut cancelled);
    unsafe { vesper_start_inbox(&mut cancelled, c"/tmp".as_ptr(), SAVED.as_ptr()) }; // A stale view task must also have no effect.
    wait(&mut cancelled, |s| !s["connection"]["end"].is_null());
    wait_for_removal(peer, 1);
    wait(&mut ben, |s| s["friends"][0]["online"] == false);
    let requests = std::fs::read_to_string("/tmp/inbox.log").unwrap();
    assert!(
        !requests.contains(peer["id"].as_str().unwrap()),
        "{requests}"
    );
    drop(cancelled);

    let mut ada = login(c"Ada", &password);
    let state = wait(&mut ben, |s| s["friends"][0]["online"] == true);
    assert_eq!(state["friends"][0]["person"]["id"], peer["id"]);
    assert_eq!(state["active"]["peer"]["id"], peer["id"]);
    assert_eq!(state["active"]["draft"], "keep this");
    let received = wait(&mut ada, |s| {
        s["friends"][0]["online"] == true
            && s["friends"][0]["resolved"] == true
            && s["friends"][0]["person"]["name"] == "Ben Resident"
            && s["recent"][0]["unread"] == 2
    });
    let sender = &received["friends"][0]["person"];
    assert_eq!(received["recent"][0]["peer"], *sender);
    im(&mut ada, sender);
    let opened = snapshot(&mut ada);
    let lines = opened["active"]["messages"].as_array().unwrap();
    assert_eq!(lines.len(), 2);
    assert_ne!(lines[0]["id"], lines[1]["id"]);
    for line in lines {
        assert_eq!(line["sender"]["id"], sender["id"]);
        assert_eq!(line["source"], "avatar");
        assert_eq!(line["text"], "stored 🌊");
        assert!(line["timestamp"].as_u64().unwrap() > 0);
    }
    println!("Two stored IMs from {sender} with original times: {lines:?}");
    edit(&mut ada, "private draft");
    let reconnect = |store: &mut Store| unsafe {
        vesper_login(
            store,
            c"Ada".as_ptr(),
            password.as_ptr(),
            false,
            c"".as_ptr(),
            false,
        )
    };
    assert!(!reconnect(&mut ada));
    logout(&mut ada);
    assert_eq!(snapshot(&mut ada)["friends"], serde_json::json!([]));
    wait_for_removal(peer, 2);
    wait(&mut ben, |s| s["friends"][0]["online"] == false);
    edit(&mut ben, "while away");
    vesper_send(&mut ben);
    wait(&mut ben, |s| {
        s["active"]["messages"][5]["text"] == "User is not logged in. Message saved."
    });
    assert!(unsafe {
        vesper_login(
            &mut ada,
            c"Ada".as_ptr(),
            c"wrong".as_ptr(),
            false,
            c"".as_ptr(),
            false,
        )
    });
    let refused = wait(&mut ada, |s| !s["connection"]["end"].is_null());
    assert!(
        refused["connection"]["warning"]
            .as_str()
            .unwrap()
            .contains("refused")
    );
    assert!(refused["active"].is_null());
    assert!(refused["recent"].as_array().unwrap().is_empty());
    assert!(reconnect(&mut ada));
    assert!(!reconnect(&mut ada));
    let retried = wait(&mut ada, |s| s["connection"]["region"].is_string());
    assert_eq!(retried["active"]["draft"], "private draft");
    assert_eq!(retried["active"]["messages"], opened["active"]["messages"]);
    wait(&mut ben, |s| s["friends"][0]["online"] == true);
    unsafe { vesper_start_inbox(&mut ada, c"/tmp".as_ptr(), SAVED.as_ptr()) };
    unsafe { vesper_start_inbox(&mut ada, c"/tmp".as_ptr(), SAVED.as_ptr()) };
    let resumed = wait(&mut ada, |s| {
        s["active"]["messages"][2]["text"] == "while away"
    });
    assert_eq!(resumed["active"]["draft"], "private draft");
    let resumed_lines = resumed["active"]["messages"].as_array().unwrap();
    assert_eq!(&resumed_lines[..2], lines);
    assert_eq!(resumed_lines.len(), 3);
    assert_eq!(resumed_lines[2]["sender"]["id"], sender["id"]);
    logout(&mut ada);
    wait_for_removal(peer, 3);
    wait(&mut ben, |s| s["friends"][0]["online"] == false);
    assert_eq!(
        snapshot(&mut ben)["active"]["messages"]
            .as_array()
            .unwrap()
            .len(),
        6
    );
    println!("Resumed with draft, both prior IMs and one new stored IM. No automatic send.");
    drop(ada);
    let id = CString::new(peer["id"].as_str().unwrap()).unwrap();
    let resume = || {
        let mut store = Store::default();
        assert!(unsafe {
            vesper_resume(
                &mut store,
                c"/tmp".as_ptr(),
                id.as_ptr(),
                SAVED.as_ptr(),
                false,
            )
        });
        store
    };
    let mut fresh = resume();
    let cold = snapshot(&mut fresh);
    assert_eq!(cold["connection"]["end"], "interrupted");
    assert_eq!(cold["active"]["peer"], *sender);
    assert_eq!(cold["active"]["draft"], "private draft");
    assert_eq!(cold["active"]["messages"], resumed["active"]["messages"]);
    assert!(unsafe {
        vesper_login(
            &mut fresh,
            c"Ada".as_ptr(),
            password.as_ptr(),
            false,
            c"".as_ptr(),
            true,
        )
    });
    edit(&mut fresh, "edited while reconnecting");
    vesper_send(&mut fresh);
    wait(&mut fresh, |s| s["connection"]["region"].is_string());
    unsafe { vesper_start_inbox(&mut fresh, c"/tmp".as_ptr(), SAVED.as_ptr()) };
    wait(&mut fresh, |s| s["friends"][0]["person"] == *sender);
    wait(&mut ben, |s| s["friends"][0]["online"] == true);
    edit(&mut ben, "live");
    vesper_send(&mut ben);
    let current = wait(&mut fresh, |s| s["active"]["messages"][3]["text"] == "live");
    let rows = current["active"]["messages"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    assert_eq!(&rows[..3], resumed_lines);
    assert_eq!(current["active"]["draft"], "edited while reconnecting");
    assert_eq!(current["recent"].as_array().unwrap().len(), 1);
    assert_eq!(
        snapshot(&mut ben)["active"]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|line| line["source"] == "avatar")
            .count(),
        0
    );
    sign_out(&mut fresh);
    let mut ended = resume();
    let home = snapshot(&mut ended);
    assert!(home["active"].is_null());
    assert_eq!(home["recent"][0]["last"]["text"], "live");
    im(&mut ended, sender);
    let chat = &snapshot(&mut ended)["active"];
    assert_eq!(chat["draft"], "");
    assert!(chat["reading"].is_null());
    assert_eq!(chat["messages"].as_array().unwrap().len(), 4);
    println!("Cold start restored the open IM and an offline edit. Sign-out removed both.");
    logout(&mut ben);
    println!("Presence changed offline, online, offline, online. No replay on reconnect.");
}
