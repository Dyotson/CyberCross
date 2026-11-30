# cc-wire

Wire formats of CyberCross, as specified in `docs/PROTOCOL.md`:

- a bounded little-endian `Reader` and `Writer` and the quantisation helpers (`quant`);
- invites: generating, parsing and formatting codes, and deriving the room id and the
  pre-shared key with BLAKE2s-256;
- the `Hello` and `Welcome` handshake payloads and every session message (`Message`),
  with validation of everything that can be checked without session context;
- text rules for names and chat, usable on local input too.

The crate does no I/O, has no unsafe code and does not panic on any input. `Message::decode`
answers with a message, `Unknown` (ignore it) or `Malformed` (a strike).

## Golden vectors

Fields are little-endian. Other implementations can check themselves against these.

`PlayerState`: id 2, `t_ms` 0x01020304, flags crouching + aiming, position (1.5, -2.25,
100.0), velocity (300, -300, 0) cm/s, yaw 16384, pitch -8192, health 200, move jog,
on foot.

```
2002040302010a000000c03f000010c00000c8422c01d4fe0000004000e0c802ff00
```

`Hello`: wire 1, min wire 1, mod 0.1.0, Linux, patch 2500, build `2.50`, caps
0x0102030405060708, install id `a0..af`, name `V`, feminine body, record
0x1122334455667788.

```
434358310100010000010002c40904322e35300807060504030201a0a1a2a3a4a5a6a7a8a9aaabacadaeaf0156028877665544332211
```

## Invite vectors

Secret `00 11 22 33 44 55 66 77 88 99 aa bb c0` is written `AAJUE-N4ELX-VHRCE-3XL76`;
its `room_id` is `0x4dccbb8a09478a61` and its `psk` is
`1ecfb05415eff82a1ed8f290b8c4e767d82b849f64fd27546f248db6eed208ba`.
