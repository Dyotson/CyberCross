//! Golden vectors, also published in the README.
mod common;

use cc_wire::{Decoded, Hello, Message};
use common::*;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

const PLAYER_STATE_HEX: &str =
    "2002040302010a000000c03f000010c00000c8422c01d4fe0000004000e0c802ff00";
const HELLO_HEX: &str = "434358310100010000010002c40904322e35300807060504030201a0a1a2a3a4a5a6a7a8a9aaabacadaeaf0156028877665544332211";

#[test]
fn player_state_golden() {
    let m = Message::PlayerState(player_state());
    assert_eq!(hex(&m.encode().unwrap()), PLAYER_STATE_HEX);
    assert_eq!(
        Message::decode(&unhex(PLAYER_STATE_HEX)),
        Decoded::Message(m)
    );
}

#[test]
fn hello_golden() {
    assert_eq!(hex(&hello().encode().unwrap()), HELLO_HEX);
    assert_eq!(Hello::decode(&unhex(HELLO_HEX)).unwrap(), hello());
}

#[test]
fn readme_carries_the_vectors() {
    let readme = include_str!("../README.md");
    assert!(readme.contains(PLAYER_STATE_HEX));
    assert!(readme.contains(HELLO_HEX));
}
