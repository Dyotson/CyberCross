//! Invite parsing, formatting and derivation.
use cc_wire::{split_host_port, Invite, InviteError};

const SECRET: [u8; 13] = [
    0, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xAA, 0xBB, 0xC0,
];
const CODE: &str = "AAJUE-N4ELX-VHRCE-3XL76";
const ROOM_ID: u64 = 0x4dcc_bb8a_0947_8a61;
const PSK: &str = "1ecfb05415eff82a1ed8f290b8c4e767d82b849f64fd27546f248db6eed208ba";

const SPEC_SECRET: [u8; 13] = [
    0x4f, 0x5d, 0xa5, 0xd7, 0x0d, 0x1f, 0xcf, 0x17, 0xcc, 0x19, 0x65, 0x03, 0xe0,
];
const SPEC_ROOM_ID: u64 = 12_954_735_732_248_579_242;
const SPEC_PSK: &str = "a8c2544f3e718d4668091c83fee318421664dbd483fa3bf44fb76032b236ac82";

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn derivation_vectors() {
    let inv = Invite::generate(SECRET);
    assert_eq!(inv.secret, SECRET);
    assert_eq!(inv.code(), CODE);
    assert_eq!(inv.room_id(), ROOM_ID);
    assert_eq!(hex(&inv.psk()), PSK);

    let spec = Invite::parse("K7Q4M-X2PD9-HTRVA-3NWB8").unwrap();
    assert_eq!(spec.secret, SPEC_SECRET);
    assert_eq!(spec.room_id(), SPEC_ROOM_ID);
    assert_eq!(hex(&spec.psk()), SPEC_PSK);
    assert_eq!(spec.code(), "K7Q4M-X2PD9-HTRVA-3NWB8");
}

#[test]
fn generate_clears_unused_bits() {
    let inv = Invite::generate([0xFF; 13]);
    assert_eq!(inv.secret[12], 0xF0);
    assert_eq!(Invite::parse(&inv.code()).unwrap(), inv);
    assert_eq!(inv.code(), "99999-99999-99999-99999");
}

#[test]
fn code_round_trips_for_many_secrets() {
    let mut x = 0x1234_5678_9abc_def0u64;
    for _ in 0..500 {
        let mut s = [0u8; 13];
        for b in &mut s {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *b = x as u8;
        }
        let inv = Invite::generate(s);
        assert_eq!(Invite::parse(&inv.code()).unwrap(), inv);
        assert_eq!(Invite::parse(&inv.to_string()).unwrap(), inv);
    }
}

#[test]
fn case_dash_and_whitespace_are_ignored() {
    let want = Invite::generate(SECRET);
    for s in [
        "AAJUE-N4ELX-VHRCE-3XL76",
        "aajue-n4elx-vhrce-3xl76",
        "AAJUEN4ELXVHRCE3XL76",
        "  aaJUE n4elx\tVHRCE--3xl76 \n",
        "A-A-J-U-E-N-4-E-L-X-V-H-R-C-E-3-X-L-7-6",
    ] {
        assert_eq!(Invite::parse(s).unwrap(), want, "{s:?}");
    }
}

#[test]
fn bad_codes_are_rejected_specifically() {
    assert_eq!(Invite::parse(""), Err(InviteError::BadLength(0)));
    assert_eq!(
        Invite::parse("AAJUE-N4ELX-VHRCE-3XL7"),
        Err(InviteError::BadLength(19))
    );
    assert_eq!(
        Invite::parse("AAJUE-N4ELX-VHRCE-3XL76A"),
        Err(InviteError::BadLength(21))
    );
    // I, O, L, 0 and 1 are not in the alphabet; neither is punctuation.
    for c in ['I', 'O', '0', '1', '_', '!', 'é', '/'] {
        let s = format!("AAJUE-N4ELX-VHRCE-3XL7{c}");
        assert_eq!(Invite::parse(&s), Err(InviteError::BadCharacter(c)), "{c}");
    }
}

#[test]
fn address_forms() {
    let hub = |s: &str| Invite::parse(&format!("{CODE}{s}")).unwrap();

    let i = hub("");
    assert_eq!((i.hub, i.direct), (None, None));

    let i = hub("@hub.example.org");
    assert_eq!(
        (i.hub.as_deref(), i.direct.as_deref()),
        (Some("hub.example.org"), None)
    );
    let i = hub("@hub.example.org:9000");
    assert_eq!(i.hub.as_deref(), Some("hub.example.org:9000"));
    let i = hub("@203.0.113.7:1");
    assert_eq!(i.hub.as_deref(), Some("203.0.113.7:1"));
    let i = hub("@[2001:db8::1]");
    assert_eq!(i.hub.as_deref(), Some("[2001:db8::1]"));
    let i = hub("@[2001:db8::1]:65535");
    assert_eq!(i.hub.as_deref(), Some("[2001:db8::1]:65535"));

    let i = hub("#192.168.1.20");
    assert_eq!(
        (i.hub.as_deref(), i.direct.as_deref()),
        (None, Some("192.168.1.20"))
    );
    let i = hub("#[::1]:27078");
    assert_eq!(i.direct.as_deref(), Some("[::1]:27078"));
    let i = hub("#my-host.lan:1234");
    assert_eq!(i.direct.as_deref(), Some("my-host.lan:1234"));

    let i = hub("@hub.example.org#[fe80::2]:5");
    assert_eq!(i.hub.as_deref(), Some("hub.example.org"));
    assert_eq!(i.direct.as_deref(), Some("[fe80::2]:5"));
    let i = hub("@[2001:db8::1]:1#10.0.0.5");
    assert_eq!(i.hub.as_deref(), Some("[2001:db8::1]:1"));
    assert_eq!(i.direct.as_deref(), Some("10.0.0.5"));

    // Display reproduces what was parsed.
    for s in ["@h.example", "#1.2.3.4:5", "@h.example:7#[::1]", "@[::1]#x"] {
        let full = format!("{CODE}{s}");
        assert_eq!(Invite::parse(&full).unwrap().to_string(), full);
    }
}

#[test]
fn bad_addresses_are_rejected_specifically() {
    let p = |s: &str| Invite::parse(&format!("{CODE}{s}"));
    assert_eq!(p("@"), Err(InviteError::EmptyAddress));
    assert_eq!(p("#"), Err(InviteError::EmptyAddress));
    assert_eq!(p("@hub#"), Err(InviteError::EmptyAddress));
    assert_eq!(p("@#host"), Err(InviteError::EmptyAddress));
    assert_eq!(p("#host@hub"), Err(InviteError::BadHost));
    assert_eq!(p("@a@b"), Err(InviteError::BadHost));
    assert_eq!(p("@a#b#c"), Err(InviteError::BadHost));
    assert_eq!(p("@host:0"), Err(InviteError::BadPort));
    assert_eq!(p("@host:65536"), Err(InviteError::BadPort));
    assert_eq!(p("@host:"), Err(InviteError::BadPort));
    assert_eq!(p("@host:80a"), Err(InviteError::BadPort));
    assert_eq!(p("@host:-1"), Err(InviteError::BadPort));
    assert_eq!(p("@[::1]:"), Err(InviteError::BadPort));
    assert_eq!(p("@2001:db8::1"), Err(InviteError::BadIpv6));
    assert_eq!(p("@[2001:db8::1"), Err(InviteError::BadIpv6));
    assert_eq!(p("@[nope]"), Err(InviteError::BadIpv6));
    assert_eq!(p("@[::1]x"), Err(InviteError::BadHost));
    assert_eq!(p("@ho st"), Err(InviteError::BadHost));
    assert_eq!(p("@-host"), Err(InviteError::BadHost));
    assert_eq!(p("@a..b"), Err(InviteError::BadHost));
    assert_eq!(p("@:80"), Err(InviteError::BadHost));
    assert_eq!(p("@ho/st"), Err(InviteError::BadHost));
    assert_eq!(p("@h\u{e9}st"), Err(InviteError::BadHost));
    assert_eq!(
        p(&format!("@{}", "a".repeat(64))),
        Err(InviteError::BadHost)
    );
}

#[test]
fn split_host_port_applies_defaults() {
    assert_eq!(
        split_host_port("h.example", 27077),
        Ok(("h.example".to_owned(), 27077))
    );
    assert_eq!(
        split_host_port("h.example:5", 27077),
        Ok(("h.example".to_owned(), 5))
    );
    assert_eq!(
        split_host_port("[::1]", 27078),
        Ok(("::1".to_owned(), 27078))
    );
    assert_eq!(split_host_port("[::1]:9", 27078), Ok(("::1".to_owned(), 9)));
    assert!(split_host_port("", 1).is_err());
}

#[test]
fn setters_validate() {
    let mut inv = Invite::generate(SECRET);
    assert!(inv.set_hub(" hub.example:1 ").is_ok());
    assert_eq!(inv.hub.as_deref(), Some("hub.example:1"));
    assert!(inv.set_direct("bad host").is_err());
    assert_eq!(inv.direct, None);
}
