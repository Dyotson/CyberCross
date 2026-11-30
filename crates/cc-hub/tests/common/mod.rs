//! Helpers shared by the integration tests.
#![allow(dead_code, missing_docs)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use cc_hub::proto::{Cookie, Request, RequestBody, Response};
use cc_hub::server::{Hub, HubConfig, Outgoing};

pub fn addr(host: u8, port: u16) -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::new(198, 51, 100, host)), port)
}

pub struct Net {
    pub hub: Hub,
    pub now: Duration,
}

impl Net {
    pub fn new() -> Net {
        Net::with(HubConfig::default())
    }

    pub fn with(cfg: HubConfig) -> Net {
        Net {
            hub: Hub::with_seed(cfg, Duration::ZERO, [7; 32]),
            now: Duration::ZERO,
        }
    }

    pub fn advance(&mut self, d: Duration) {
        self.now += d;
        self.hub.tick(self.now);
    }

    pub fn send(&mut self, src: SocketAddr, data: &[u8]) -> Vec<Outgoing> {
        let mut out = Vec::new();
        self.hub.handle(self.now, src, data, &mut out);
        out
    }

    pub fn request(&mut self, src: SocketAddr, cookie: Cookie, body: RequestBody) -> Vec<Outgoing> {
        let mut data = Vec::new();
        Request { cookie, body }.encode(&mut data);
        self.send(src, &data)
    }

    pub fn cookie(&mut self, src: SocketAddr) -> Cookie {
        let out = self.request(src, [0; 8], RequestBody::Hello);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].dest, src);
        match Response::decode(&out[0].data).unwrap() {
            Response::Cookie { cookie, observed } => {
                assert_eq!(observed, src);
                cookie
            }
            other => panic!("expected cookie, got {other:?}"),
        }
    }

    /// Sends one request with a fresh cookie and returns the decoded replies by destination.
    pub fn call(&mut self, src: SocketAddr, body: RequestBody) -> Vec<(SocketAddr, Response)> {
        let cookie = self.cookie(src);
        self.call_with(src, cookie, body)
    }

    pub fn call_with(
        &mut self,
        src: SocketAddr,
        cookie: Cookie,
        body: RequestBody,
    ) -> Vec<(SocketAddr, Response)> {
        self.request(src, cookie, body)
            .into_iter()
            .map(|o| (o.dest, Response::decode(&o.data).unwrap()))
            .collect()
    }
}

pub fn register(room_id: u64, token: u64, max_players: u8) -> RequestBody {
    RequestBody::Register {
        room_id,
        host_token: token,
        wire_version: 1,
        max_players,
        candidates: vec![SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 5)),
            27078,
        )],
    }
}

pub fn join(room_id: u64) -> RequestBody {
    RequestBody::Join {
        room_id,
        wire_version: 1,
        candidates: vec![SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 9)),
            27078,
        )],
    }
}

/// A small deterministic generator for the randomized tests.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    pub fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
}
