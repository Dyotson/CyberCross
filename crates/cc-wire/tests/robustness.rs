//! Randomised input must never panic, and whatever decodes must re-encode.
mod common;

use cc_wire::*;
use common::*;

/// xorshift64*, deterministic and dependency free.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn byte(&mut self) -> u8 {
        (self.next() >> 24) as u8
    }
}

const TYPES: [u8; 16] = [
    0x01, 0x02, 0x03, 0x04, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x20, 0x21, 0x22, 0x23,
];

fn check_message(buf: &[u8]) {
    if let Decoded::Message(m) = Message::decode(buf) {
        let again = m.encode().expect("a decoded message must re-encode");
        assert_eq!(Message::decode(&again), Decoded::Message(m));
    }
}

fn mutate(rng: &mut Rng, mut b: Vec<u8>) -> Vec<u8> {
    for _ in 0..1 + rng.below(4) {
        match rng.below(5) {
            0 if !b.is_empty() => {
                let i = rng.below(b.len());
                b[i] = rng.byte();
            }
            1 if !b.is_empty() => {
                let i = rng.below(b.len());
                b[i] ^= 1 << rng.below(8);
            }
            2 if !b.is_empty() => {
                let n = rng.below(b.len());
                b.truncate(n);
            }
            3 => b.push(rng.byte()),
            _ if !b.is_empty() => {
                let i = rng.below(b.len());
                b[i] = [0x00, 0xFF, 0x7F, 0x80][rng.below(4)];
            }
            _ => {}
        }
    }
    b
}

#[test]
fn random_buffers_never_panic() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for _ in 0..150_000 {
        let len = rng.below(80);
        let mut b: Vec<u8> = (0..len).map(|_| rng.byte()).collect();
        if !b.is_empty() && rng.below(4) != 0 {
            b[0] = TYPES[rng.below(TYPES.len())];
        }
        check_message(&b);
        let _ = Hello::decode(&b);
        let _ = Welcome::decode(&b);
    }
}

#[test]
fn mutated_valid_buffers_never_panic() {
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    let msgs: Vec<Vec<u8>> = samples().iter().map(|m| m.encode().unwrap()).collect();
    let hello = hello().encode().unwrap();
    let welcome = welcome().encode().unwrap();
    for _ in 0..150_000 {
        let base = msgs[rng.below(msgs.len())].clone();
        check_message(&mutate(&mut rng, base));
        let _ = Hello::decode(&mutate(&mut rng, hello.clone()));
        let _ = Welcome::decode(&mutate(&mut rng, welcome.clone()));
    }
}

#[test]
fn random_text_and_invites_never_panic() {
    let mut rng = Rng(0x0123_4567_89AB_CDEF);
    let pool: Vec<char> = "AAJUEN4ELX-@#:[]. \t\n\u{202E}\u{e9}\u{1F600}09zZ_/%"
        .chars()
        .collect();
    for _ in 0..60_000 {
        let n = rng.below(60);
        let s: String = (0..n).map(|_| pool[rng.below(pool.len())]).collect();
        let _ = Invite::parse(&s);
        let _ = validate_name(&s);
        let _ = validate_chat(&s);
        let _ = split_host_port(&s, 1);
        let valid = format!("AAJUE-N4ELX-VHRCE-3XL76{s}");
        if let Ok(inv) = Invite::parse(&valid) {
            assert_eq!(Invite::parse(&inv.to_string()).unwrap(), inv);
        }
    }
}
