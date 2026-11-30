//! A host and a guest, each a separate core in this process, driven only through the
//! functions of the C interface.

#![allow(unsafe_code)]

mod common;

use std::time::Duration;

use cc_runtime::abi;
use common::{wait_until, Core};

#[test]
fn a_whole_session_through_the_c_functions() {
    let host = Core::new("Host", 0);
    let guest = Core::new("Anna", 0);

    assert_eq!(host.shell.state(), abi::STATE_OFFLINE);
    assert_eq!(host.shell.host(), abi::OK);
    assert_eq!(host.shell.state(), abi::STATE_CONNECTING);
    assert_eq!(host.shell.host(), abi::ERR_BUSY);
    let invite = host.invite();
    assert!(invite.contains('#'), "{invite}");

    // A short buffer gets a truncated, terminated copy and the full length back.
    let mut small = [0x55u8; 8];
    let full = unsafe {
        host.shell
            .invite(small.as_mut_ptr().cast(), small.len() as u32)
    };
    assert_eq!(full as usize, invite.len());
    assert_eq!(&small[..7], &invite.as_bytes()[..7]);
    assert_eq!(small[7], 0);

    assert_eq!(guest.join(&invite), abi::OK);
    assert_eq!(guest.shell.state(), abi::STATE_CONNECTING);

    let t0 = std::time::Instant::now();
    let mut host_events = Vec::new();
    let mut guest_events = Vec::new();
    let mut ok = false;
    while t0.elapsed() < Duration::from_secs(12) {
        let t = t0.elapsed().as_secs_f32();
        for (core, base) in [(&host, 0.0f32), (&guest, 100.0)] {
            core.shell.local_f32(abi::F_POS_X, base + 2.0 * t);
            core.shell.local_f32(abi::F_POS_Y, 7.0);
            core.shell.local_f32(abi::F_VEL_X, 2.0);
            core.shell.local_u32(abi::F_HEALTH, 80);
            core.shell.local_u32(abi::F_MOVE, abi::MOVE_JOG);
            core.shell.local_u64(abi::F_VEH_RECORD, 5);
            core.shell.local_commit();
            core.shell.frame(0.016);
        }
        host_events.extend(host.events());
        guest_events.extend(guest.events());
        if host.shell.remote_count() == 1
            && guest.shell.remote_count() == 1
            && host.shell.remote_id_at(0) != 0
            && host.shell.remote_select(host.shell.remote_id_at(0)) == 1
            && host.shell.remote_u32(abi::F_HAS_STATE) == 1
            && guest.shell.remote_select(guest.shell.remote_id_at(0)) == 1
            && guest.shell.remote_u32(abi::F_HAS_STATE) == 1
        {
            ok = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    assert!(ok, "the players never saw each other");
    assert_eq!(host.shell.state(), abi::STATE_HOSTING);
    assert_eq!(guest.shell.state(), abi::STATE_JOINED);
    assert_eq!(host.shell.local_id(), 1);
    assert_eq!(guest.shell.local_id(), host.shell.remote_id_at(0));
    assert_eq!(host.shell.stat_u32(abi::STAT_PLAYERS), 2);

    // Keep moving and read what the getters say.
    let id = guest.shell.remote_id_at(0);
    assert_eq!(id, 1);
    assert_eq!(guest.shell.remote_select(id), 1);
    assert_eq!(guest.remote_name(), "Host");
    assert_eq!(guest.shell.remote_select(77), 0);
    assert_eq!(
        guest.shell.remote_f32(abi::F_POS_X),
        0.0,
        "no player selected"
    );
    assert_eq!(guest.shell.remote_select(id), 1);
    let first = guest.remote_x(id).unwrap();
    for _ in 0..40 {
        let t = t0.elapsed().as_secs_f32();
        host.shell.local_f32(abi::F_POS_X, 2.0 * t);
        host.shell.local_commit();
        host.shell.frame(0.016);
        guest.shell.local_commit();
        guest.shell.frame(0.016);
        host_events.extend(host.events());
        guest_events.extend(guest.events());
        std::thread::sleep(Duration::from_millis(16));
    }
    let later = guest.remote_x(id).unwrap();
    assert!(later > first + 0.5, "{first} -> {later}");
    assert_eq!(guest.shell.remote_u32(abi::F_HEALTH), 80);
    assert_eq!(guest.shell.remote_u32(abi::F_MOVE), abi::MOVE_JOG);
    assert_eq!(
        guest.shell.remote_u32(abi::F_PLATFORM),
        abi::PLATFORM_HEADLESS
    );
    assert_eq!(guest.shell.remote_f32(abi::F_POS_Y), 7.0);

    // Events carry the slots the header documents.
    let joined = guest_events
        .iter()
        .find(|e| e.code == abi::EV_PEER_JOINED && e.text == "Host")
        .expect("the guest is told about the host");
    assert_eq!(
        (joined.u32s[0], joined.u32s[1]),
        (1, abi::PLATFORM_HEADLESS)
    );
    let peer = host_events
        .iter()
        .find(|e| e.code == abi::EV_PEER_JOINED)
        .expect("the host is told about the guest");
    assert_eq!(peer.text, "Anna");
    assert_eq!(peer.u32s[0], guest.shell.local_id());
    assert!(guest_events
        .iter()
        .any(|e| e.code == abi::EV_STATE && e.u32s[0] == abi::STATE_JOINED as u32));

    // Chat.
    assert_eq!(guest.send_chat("hello from C"), abi::OK);
    assert_eq!(guest.send_chat(""), abi::ERR_BAD_ARGUMENT);
    assert_eq!(
        guest.shell.send_commit(),
        abi::ERR_BAD_ARGUMENT,
        "nothing was begun"
    );
    assert!(wait_until(Duration::from_secs(5), || {
        host.shell.frame(0.016);
        host.events()
            .iter()
            .any(|e| e.code == abi::EV_CHAT && e.text == "hello from C")
    }));

    // The host leaves; the guest learns why and the text is readable.
    host.shell.leave();
    assert_eq!(host.shell.state(), abi::STATE_OFFLINE);
    let mut why = None;
    assert!(wait_until(Duration::from_secs(8), || {
        guest.shell.frame(0.016);
        for e in guest.events() {
            if e.code == abi::EV_STATE && e.u32s[0] == abi::STATE_OFFLINE as u32 {
                why = Some(e.u32s[1] as i32);
            }
        }
        why.is_some()
    }));
    assert_eq!(why, Some(abi::ERR_HOST_LEFT));
    assert_eq!(guest.shell.last_error(), abi::ERR_HOST_LEFT);
    assert_eq!(
        guest.error_text(abi::ERR_HOST_LEFT),
        "The host ended the session."
    );
}

#[test]
fn config_and_errors_through_the_c_functions() {
    let core = Core::new("Anna", 2500);
    assert_eq!(core.get("name"), "Anna");
    assert_eq!(core.get("nope"), "");
    assert_eq!(core.set("name", "bad\u{1}"), abi::ERR_BAD_NAME);
    assert_eq!(core.set("settings", "1"), abi::OK);
    assert_eq!(core.get("settings"), "1");
    assert_eq!(core.join("garbage"), abi::ERR_BAD_INVITE);
    assert_eq!(core.shell.last_error(), abi::ERR_BAD_INVITE);
    assert_eq!(core.join("AAAAA-BBBBB-CCCCC-DDDDD"), abi::ERR_NO_HUB);
    assert_eq!(core.shell.state(), abi::STATE_OFFLINE);
    assert_eq!(core.shell.frame(0.016), 0);
    assert_eq!(core.invite(), "");
    // Every code has its own text.
    let texts: Vec<String> = (0..=20).map(|c| core.error_text(c)).collect();
    for (i, t) in texts.iter().enumerate() {
        assert!(!t.is_empty() && t != "Unknown error.", "code {i}");
        assert!(t.ends_with('.'), "code {i}: {t}");
        assert_eq!(
            texts.iter().filter(|o| *o == t).count(),
            1,
            "code {i} repeats a text"
        );
    }
    assert_eq!(core.error_text(999), "Unknown error.");
}
