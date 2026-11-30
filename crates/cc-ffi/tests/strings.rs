//! The string conventions of the header, tested on raw buffers.

#![allow(unsafe_code)]

use std::ffi::c_char;

use cybercross_core::strings::{read, write};

const CANARY: u8 = 0x5A;

fn write_into(text: &str, cap: usize, buf_len: usize) -> (u32, Vec<u8>) {
    let mut buf = vec![CANARY; buf_len];
    let n = unsafe { write(text, buf.as_mut_ptr().cast::<c_char>(), cap as u32) };
    (n, buf)
}

#[test]
fn measuring_writes_nothing() {
    assert_eq!(unsafe { write("hello", std::ptr::null_mut(), 0) }, 5);
    assert_eq!(unsafe { write("hello", std::ptr::null_mut(), 64) }, 5);
    let (n, buf) = write_into("hello", 0, 8);
    assert_eq!(n, 5);
    assert!(buf.iter().all(|b| *b == CANARY));
}

#[test]
fn the_text_is_terminated_and_the_length_is_the_full_one() {
    let (n, buf) = write_into("hello", 16, 16);
    assert_eq!(n, 5);
    assert_eq!(&buf[..6], b"hello\0");
    assert!(buf[6..].iter().all(|b| *b == CANARY));

    // Exactly fitting: cap - 1 bytes of text.
    let (n, buf) = write_into("hello", 6, 8);
    assert_eq!(n, 5);
    assert_eq!(&buf[..6], b"hello\0");
    assert_eq!(buf[6], CANARY);

    // One byte short.
    let (n, buf) = write_into("hello", 5, 8);
    assert_eq!(n, 5);
    assert_eq!(&buf[..5], b"hell\0");
    assert_eq!(buf[5], CANARY);

    // Room for the terminator only.
    let (n, buf) = write_into("hello", 1, 4);
    assert_eq!(n, 5);
    assert_eq!(buf[0], 0);
    assert_eq!(buf[1], CANARY);

    let (n, buf) = write_into("", 4, 4);
    assert_eq!(n, 0);
    assert_eq!(buf[0], 0);
    assert_eq!(buf[1], CANARY);
}

#[test]
fn text_is_never_cut_inside_a_character() {
    // 'é' is two bytes, '€' three.
    let text = "é€x";
    assert_eq!(text.len(), 6);
    for cap in 1..=8usize {
        let (n, buf) = write_into(text, cap, 10);
        assert_eq!(n, 6);
        let end = buf.iter().position(|b| *b == 0).expect("terminated");
        assert!(end < cap.max(1), "cap {cap}: wrote {end} bytes");
        assert!(std::str::from_utf8(&buf[..end]).is_ok(), "cap {cap}");
        assert!(text.starts_with(std::str::from_utf8(&buf[..end]).unwrap()));
        assert!(buf[cap..].iter().all(|b| *b == CANARY), "cap {cap} overran");
    }
    let (_, buf) = write_into(text, 4, 6);
    assert_eq!(
        &buf[..3],
        "é".as_bytes()
            .iter()
            .chain(&[0])
            .copied()
            .collect::<Vec<_>>()
            .as_slice()
    );
}

#[test]
fn a_nul_inside_the_text_cannot_end_it_early() {
    let (n, buf) = write_into("a\0b", 8, 8);
    assert_eq!(n, 3);
    assert_eq!(&buf[..4], b"a b\0");
}

#[test]
fn input_is_read_until_the_nul_and_never_trusted_to_be_utf8() {
    assert_eq!(unsafe { read(std::ptr::null()) }, "");
    assert_eq!(unsafe { read(c"".as_ptr()) }, "");
    assert_eq!(unsafe { read(c"plain".as_ptr()) }, "plain");
    assert_eq!(unsafe { read(c"é€".as_ptr()) }, "é€");
    // A stray continuation byte, a truncated sequence and an overlong '/'.
    assert_eq!(unsafe { read(c"a\x80z".as_ptr()) }, "a\u{FFFD}z");
    assert_eq!(unsafe { read(c"\xE2\x82".as_ptr()) }, "\u{FFFD}");
    assert!(!unsafe { read(c"\xC0\xAF".as_ptr()) }.contains('/'));
    assert_eq!(unsafe { read(c"\xFF\xFE".as_ptr()) }, "\u{FFFD}\u{FFFD}");
}
