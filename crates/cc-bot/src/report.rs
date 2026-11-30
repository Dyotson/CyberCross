//! What the bot prints.

use std::collections::BTreeMap;

use cc_runtime::{abi, error_text, Client};

/// An event as the C interface hands it out.
#[derive(Debug, Clone, Default)]
pub struct Slots {
    /// `CC_EV_*`.
    pub code: i32,
    /// Integer slots.
    pub u32s: [u32; abi::SLOTS_U32],
    /// 64-bit slots.
    pub u64s: [u64; abi::SLOTS_U64],
    /// Float slots; the first six are the ones events use.
    pub f32s: [f32; 6],
    /// Text.
    pub text: String,
}

/// Reads the event the client took last.
pub fn read_event(c: &Client, code: i32) -> Slots {
    Slots {
        code,
        u32s: std::array::from_fn(|i| c.event_u32(i as u32)),
        u64s: std::array::from_fn(|i| c.event_u64(i as u32)),
        f32s: std::array::from_fn(|i| c.event_f32(i as u32)),
        text: c.event_str().to_owned(),
    }
}

/// Name of a `CC_PLATFORM_*` value.
pub fn platform_name(n: u32) -> &'static str {
    match n {
        abi::PLATFORM_WINDOWS => "Windows",
        abi::PLATFORM_LINUX => "Linux",
        abi::PLATFORM_MACOS => "macOS",
        abi::PLATFORM_HEADLESS => "headless",
        _ => "unknown platform",
    }
}

/// Name of a `CC_STATE_*` value.
pub fn state_name(n: i32) -> &'static str {
    match n {
        abi::STATE_OFFLINE => "OFFLINE",
        abi::STATE_CONNECTING => "CONNECTING",
        abi::STATE_HOSTING => "HOSTING",
        abi::STATE_JOINED => "JOINED",
        _ => "?",
    }
}

fn close_reason(n: u32) -> &'static str {
    match n {
        0 => "left",
        1 => "timed out",
        2 => "protocol error",
        3 => "kicked",
        4 => "session ended",
        5 => "overflow",
        _ => "unknown reason",
    }
}

fn path_name(n: u32) -> &'static str {
    match n {
        1 => "direct",
        2 => "relayed",
        _ => "none",
    }
}

fn who(names: &BTreeMap<u32, String>, id: u32) -> String {
    match names.get(&id) {
        Some(n) => format!("{n} (#{id})"),
        None => format!("#{id}"),
    }
}

/// One line for an event. `names` maps player ids to the names announced so far.
pub fn describe(e: &Slots, names: &BTreeMap<u32, String>) -> String {
    let [a, b, c, d] = e.u32s;
    let f = e.f32s;
    match e.code {
        abi::EV_STATE => {
            let state = state_name(a as i32);
            if b == 0 {
                format!("state: {state}")
            } else {
                format!("state: {state} ({})", error_text(b as i32))
            }
        }
        abi::EV_PEER_JOINED => format!(
            "player #{a} joined: {} ({}{})",
            e.text,
            platform_name(b),
            if d == 1 { ", already here" } else { "" }
        ),
        abi::EV_PEER_LEFT => format!("player #{a} left: {} ({})", e.text, close_reason(b)),
        abi::EV_CHAT => format!("chat from {}: {}", who(names, a), e.text),
        abi::EV_EQUIP => format!(
            "{} equipped item {:#x} in slot {b}",
            who(names, a),
            e.u64s[0]
        ),
        abi::EV_FIRE => format!("{} fired weapon {:#x}", who(names, a), e.u64s[0]),
        abi::EV_HIT => format!("hit by {} for {:.1}", who(names, a), f[0]),
        abi::EV_HEALTH => format!("{} health {b}% (state {c})", who(names, a)),
        abi::EV_VEHICLE_ENTER => format!(
            "{} entered vehicle {:#x}, seat {b}",
            who(names, a),
            e.u64s[0]
        ),
        abi::EV_VEHICLE_EXIT => format!("{} left their vehicle", who(names, a)),
        abi::EV_WORLD_TIME => format!("host time: {a} s of game time"),
        abi::EV_SETTINGS => format!(
            "settings: friendly fire {}, host clock {}",
            if a & abi::SET_FRIENDLY_FIRE != 0 {
                "on"
            } else {
                "off"
            },
            if a & abi::SET_HOST_CLOCK != 0 {
                "on"
            } else {
                "off"
            }
        ),
        abi::EV_MARKER => format!(
            "marker {b} from {} at ({:.1}, {:.1}, {:.1})",
            who(names, a),
            f[0],
            f[1],
            f[2]
        ),
        abi::EV_APPEARANCE => format!(
            "{} appearance: body {b}, record {:#x}",
            who(names, a),
            e.u64s[0]
        ),
        abi::EV_PATH => format!("path to {}: {}", who(names, a), path_name(b)),
        other => format!("event {other}"),
    }
}

/// The one-line status.
pub fn status(c: &Client) -> String {
    let others: Vec<String> = c
        .remote_views()
        .iter()
        .map(|v| {
            if v.has_state {
                format!(
                    "{} #{} at ({:.1}, {:.1}, {:.1})",
                    v.name, v.id, v.pos[0], v.pos[1], v.pos[2]
                )
            } else {
                format!("{} #{} (no state yet)", v.name, v.id)
            }
        })
        .collect();
    let mut s = format!("status: {}", state_name(c.state()));
    // The ping and the path are a guest's view of its host; a host has neither.
    if c.local_id() != 1 {
        s.push_str(&format!(
            " | ping {} ms | path {}",
            c.stat_u32(abi::STAT_PING_MS),
            path_name(c.stat_u32(abi::STAT_PATH)),
        ));
    }
    s.push_str(&format!(
        " | players {} | in {} B/s out {} B/s",
        c.stat_u32(abi::STAT_PLAYERS),
        c.stat_u32(abi::STAT_BYTES_IN),
        c.stat_u32(abi::STAT_BYTES_OUT),
    ));
    if c.local_id() == 1 && c.stat_u32(abi::STAT_HUB_OK) == 1 {
        s.push_str(" | hub ok");
    }
    if !others.is_empty() {
        s.push_str(" | ");
        s.push_str(&others.join("; "));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(code: i32, u32s: [u32; 4], text: &str) -> Slots {
        Slots {
            code,
            u32s,
            text: text.to_owned(),
            ..Slots::default()
        }
    }

    #[test]
    fn events_read_as_sentences() {
        let mut names = BTreeMap::new();
        names.insert(2, "Anna".to_owned());
        let line = |e: Slots| describe(&e, &names);
        assert_eq!(
            line(ev(abi::EV_PEER_JOINED, [2, 1, 0, 0], "Anna")),
            "player #2 joined: Anna (Windows)"
        );
        assert_eq!(
            line(ev(abi::EV_PEER_JOINED, [3, 4, 0, 1], "Bot")),
            "player #3 joined: Bot (headless, already here)"
        );
        assert_eq!(
            line(ev(abi::EV_PEER_LEFT, [2, 4, 0, 0], "Anna")),
            "player #2 left: Anna (session ended)"
        );
        assert_eq!(
            line(ev(abi::EV_CHAT, [2, 0, 0, 0], "hi")),
            "chat from Anna (#2): hi"
        );
        assert_eq!(
            line(ev(abi::EV_CHAT, [9, 0, 0, 0], "hi")),
            "chat from #9: hi"
        );
        assert_eq!(
            line(ev(abi::EV_PATH, [1, 2, 0, 0], "")),
            "path to #1: relayed"
        );
        assert_eq!(
            line(ev(
                abi::EV_STATE,
                [abi::STATE_OFFLINE as u32, abi::ERR_HOST_LEFT as u32, 0, 0],
                ""
            )),
            "state: OFFLINE (The host ended the session.)"
        );
        assert_eq!(
            line(ev(abi::EV_STATE, [abi::STATE_JOINED as u32, 0, 0, 0], "")),
            "state: JOINED"
        );
        assert_eq!(line(ev(999, [0; 4], "")), "event 999");
    }
}
