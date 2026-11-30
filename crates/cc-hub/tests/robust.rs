//! Randomized input must never panic a decoder or break a hub invariant.

mod common;

use std::time::Duration;

use cc_hub::proto::{self, Request, RequestBody, Response};
use cc_hub::server::HubConfig;
use common::{addr, Net, Rng};

#[test]
fn decoders_survive_random_bytes() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for _ in 0..50_000 {
        let len = rng.below(1300) as usize;
        let mut data = rng.bytes(len);
        // Make the interesting prefixes common so the deeper paths get exercised.
        if len > 2 && rng.below(4) != 0 {
            data[0] = [1u8, 2, 3, 0x13][rng.below(4) as usize];
            data[1] = rng.below(8) as u8;
        }
        let _ = Request::decode(&data);
        let _ = Response::decode(&data);
        let _ = proto::parse_relay(&data);
        let _ = proto::parse_punch(&data);
        let _ = proto::read_addr(&data);
        if let Ok(h) = proto::RequestHeader::decode(&data) {
            let _ = RequestBody::decode(h.op, h.body);
        }
    }
}

#[test]
fn decoders_survive_mutated_valid_datagrams() {
    let mut rng = Rng(42);
    let mut seeds = Vec::new();
    for body in [
        common::register(1, 2, 4),
        common::join(3),
        RequestBody::Leave {
            room_id: 1,
            link: 2,
            host_token: 3,
        },
    ] {
        let mut v = Vec::new();
        Request {
            cookie: [1; 8],
            body,
        }
        .encode(&mut v);
        seeds.push(v);
    }
    for _ in 0..50_000 {
        let mut d = seeds[rng.below(3) as usize].clone();
        for _ in 0..rng.below(4) {
            let i = rng.below(d.len() as u64) as usize;
            d[i] = rng.next() as u8;
        }
        d.truncate(rng.below(d.len() as u64 + 1) as usize);
        let _ = Request::decode(&d);
    }
}

#[test]
fn hub_holds_its_invariants_under_random_traffic() {
    let cfg = HubConfig {
        max_rooms: 32,
        max_sources: 64,
        ..HubConfig::default()
    };
    let mut net = Net::with(cfg);
    let mut rng = Rng(0xC0FF_EE00_DEAD_BEEF);
    // A pool of addresses, some of which hold real cookies.
    let sources: Vec<_> = (0..40u8).map(|i| addr(i, 1000 + u16::from(i))).collect();
    let mut cookies: Vec<[u8; 8]> = Vec::new();
    for s in &sources {
        cookies.push(net.cookie(*s));
    }

    for step in 0..200_000u32 {
        if rng.below(500) == 0 {
            net.advance(Duration::from_millis(rng.below(40_000)));
        }
        let si = rng.below(sources.len() as u64) as usize;
        let src = sources[si];
        let room = rng.below(48);
        let data: Vec<u8> = match rng.below(8) {
            0 => {
                let n = rng.below(1300) as usize;
                rng.bytes(n)
            }
            1 => {
                let mut v = Vec::new();
                Request {
                    cookie: rng.next().to_le_bytes(),
                    body: common::register(room, rng.below(3), 1 + rng.below(8) as u8),
                }
                .encode(&mut v);
                v
            }
            2 | 3 => {
                let mut v = Vec::new();
                Request {
                    cookie: cookies[si],
                    body: common::register(room, rng.below(3), 1 + rng.below(8) as u8),
                }
                .encode(&mut v);
                v
            }
            4 => {
                let mut v = Vec::new();
                Request {
                    cookie: cookies[si],
                    body: common::join(room),
                }
                .encode(&mut v);
                v
            }
            5 => {
                let mut v = Vec::new();
                Request {
                    cookie: cookies[si],
                    body: RequestBody::Leave {
                        room_id: room,
                        link: rng.below(10) as u16,
                        host_token: rng.below(3),
                    },
                }
                .encode(&mut v);
                v
            }
            6 => {
                let mut v = Vec::new();
                let n = 1 + rng.below(1300) as usize;
                let inner = rng.bytes(n);
                let _ = proto::encode_relay(room, rng.below(10) as u16, &inner, &mut v);
                v
            }
            _ => {
                let mut v = Vec::new();
                Request {
                    cookie: [0; 8],
                    body: RequestBody::Hello,
                }
                .encode(&mut v);
                // Cookies rotate, so refresh ours now and then. A source that has used up
                // its own cookie-less budget gets no answer and keeps the old cookie.
                if rng.below(20) == 0 {
                    let out = net.request(src, [0; 8], RequestBody::Hello);
                    if let Some(Response::Cookie { cookie, .. }) =
                        out.first().map(|o| Response::decode(&o.data).unwrap())
                    {
                        cookies[si] = cookie;
                    }
                }
                v
            }
        };

        let out = net.send(src, &data);
        for o in &out {
            assert!(o.data.len() <= proto::MAX_DATAGRAM);
        }
        // A request that does not carry one of our cookies is answered at most with a
        // cookie, which is never larger than the request.
        if data.first() == Some(&proto::KIND_HUB_REQ)
            && !cookies.iter().any(|c| data.get(2..10) == Some(c))
        {
            let total: usize = out.iter().map(|o| o.data.len()).sum();
            assert!(
                total <= data.len(),
                "step {step}: {} in, {total} out",
                data.len()
            );
            assert!(out.iter().all(|o| o.dest == src));
        }
        if step % 1000 == 0 {
            let s = net.hub.stats();
            assert!(s.rooms <= 32 && s.sources <= 64, "{s:?}");
            assert!(s.links <= s.rooms * 8, "{s:?}");
        }
    }
    let s = net.hub.stats();
    assert!(
        s.rooms <= 32 && s.sources <= 64 && s.links <= s.rooms * 8,
        "{s:?}"
    );
}
