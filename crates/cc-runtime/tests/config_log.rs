//! The settings file and the log file.

mod common;

use std::fs;
use std::time::{Duration, UNIX_EPOCH};

use cc_runtime::config::{Config, FILE_NAME, KEY_INSTALL_ID};
use cc_runtime::logger::{self, Level, Logger};
use cc_runtime::{abi, Client, ClientParams};
use common::{Peer, TempDir, TestHub, World};

const HAND_WRITTEN: &str = "\
# my settings
Name = Jackie
future_option = 7   
hub=hub.example.org:4000

; another comment
some garbage line
port = 31000
color = red
";

#[test]
fn settings_round_trip_and_unknown_keys_survive() {
    let dir = TempDir::new("cfg");
    fs::write(dir.0.join(FILE_NAME), HAND_WRITTEN).unwrap();

    let (mut cfg, warnings) = Config::load(&dir.0);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(cfg.get("name").as_deref(), Some("Jackie"));
    assert_eq!(cfg.get("hub").as_deref(), Some("hub.example.org:4000"));
    assert_eq!(cfg.get("port").as_deref(), Some("31000"));
    assert_eq!(cfg.get("settings").as_deref(), Some("2"));
    assert_eq!(cfg.get("color"), None);

    assert_eq!(cfg.set("name", "  Panam "), Ok(true));
    assert_eq!(cfg.set("body", "2"), Ok(true));
    assert_eq!(cfg.set("record", "1234567890123"), Ok(true));
    assert_eq!(cfg.set("settings", "3"), Ok(true));
    assert_eq!(cfg.set("hub", ""), Ok(true));
    assert_eq!(cfg.set("log_level", "Debug"), Ok(true));

    let text = fs::read_to_string(dir.0.join(FILE_NAME)).unwrap();
    for kept in [
        "# my settings",
        "future_option = 7   ",
        "; another comment",
        "some garbage line",
        "color = red",
        "port = 31000",
    ] {
        assert!(text.lines().any(|l| l == kept), "lost {kept:?} in\n{text}");
    }
    assert!(text.contains("name = Panam"), "{text}");
    assert!(!text.contains("Jackie"), "{text}");
    assert_eq!(text.matches("install_id").count(), 1, "{text}");

    let (again, warnings) = Config::load(&dir.0);
    assert!(warnings.is_empty(), "{warnings:?}");
    let v = again.values();
    assert_eq!(v.name, "Panam");
    assert_eq!(v.hub, "");
    assert_eq!(
        (v.port, v.body, v.record, v.settings),
        (31000, 2, 1_234_567_890_123, 3)
    );
    assert_eq!(v.log_level, Level::Debug);
    assert_eq!(v.install_id, cfg.values().install_id);
    assert_ne!(v.install_id, [0; 16]);
}

#[test]
fn a_new_file_gets_defaults_and_a_stable_install_id() {
    let dir = TempDir::new("cfg-new");
    let (first, warnings) = Config::load(&dir.0.join("not").join("there"));
    // The directory is created on demand.
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(dir.0.join("not").join("there").join(FILE_NAME).exists());
    let (second, _) = Config::load(&dir.0.join("not").join("there"));
    assert_eq!(first.values().install_id, second.values().install_id);
    assert_eq!(second.values().name, "V");
    assert_eq!(second.values().port, 27078);
    assert_eq!(second.values().settings, 2);
    // The install id is not reachable through the interface.
    assert_eq!(second.get(KEY_INSTALL_ID), None);
    let (mut third, _) = Config::load(&dir.0.join("not").join("there"));
    assert_eq!(
        third.set(KEY_INSTALL_ID, "00000000000000000000000000000000"),
        Err(abi::ERR_BAD_ARGUMENT)
    );
}

#[test]
fn values_are_validated() {
    let (mut cfg, _) = Config::parse("");
    assert_eq!(cfg.set("name", ""), Err(abi::ERR_BAD_NAME));
    assert_eq!(cfg.set("name", "   "), Err(abi::ERR_BAD_NAME));
    assert_eq!(cfg.set("name", &"x".repeat(25)), Err(abi::ERR_BAD_NAME));
    assert_eq!(cfg.set("name", "a\nb"), Err(abi::ERR_BAD_NAME));
    assert_eq!(cfg.set("name", "a\u{202E}b"), Err(abi::ERR_BAD_NAME));
    assert_eq!(cfg.set("name", &"x".repeat(24)), Ok(true));
    assert_eq!(cfg.set("hub", "bad host!"), Err(abi::ERR_BAD_ARGUMENT));
    assert_eq!(
        cfg.set("hub", "hub.example.org:0"),
        Err(abi::ERR_BAD_ARGUMENT)
    );
    assert_eq!(cfg.set("hub", "[::1]:27077"), Ok(true));
    assert_eq!(cfg.set("port", "65536"), Err(abi::ERR_BAD_ARGUMENT));
    assert_eq!(cfg.set("port", "-1"), Err(abi::ERR_BAD_ARGUMENT));
    assert_eq!(cfg.set("body", "3"), Err(abi::ERR_BAD_ARGUMENT));
    assert_eq!(cfg.set("record", "abc"), Err(abi::ERR_BAD_ARGUMENT));
    assert_eq!(cfg.set("settings", "4"), Err(abi::ERR_BAD_ARGUMENT));
    assert_eq!(cfg.set("log_level", "loud"), Err(abi::ERR_BAD_ARGUMENT));
    assert_eq!(cfg.set("nonsense", "1"), Err(abi::ERR_BAD_ARGUMENT));
    // Nothing that failed changed anything.
    assert_eq!(cfg.get("port").as_deref(), Some("27078"));
    assert_eq!(cfg.get("hub").as_deref(), Some("[::1]:27077"));
}

#[test]
fn bad_values_in_a_hand_edited_file_fall_back_to_defaults() {
    let (cfg, warnings) = Config::parse("name = \nport = lots\nbody = 2\ninstall_id = xyz\n");
    assert_eq!(warnings.len(), 3, "{warnings:?}");
    assert_eq!(cfg.values().name, "V");
    assert_eq!(cfg.values().port, 27078);
    assert_eq!(cfg.values().body, 2);
    // The lines stay as they were until the key is set.
    assert!(cfg.render().contains("port = lots"));
}

#[test]
fn the_client_exposes_the_settings_through_get_and_set() {
    let dir = TempDir::new("client-cfg");
    let params = ClientParams {
        data_dir: dir.0.clone(),
        platform: abi::PLATFORM_LINUX,
        game_patch: 2500,
        game_build: "b".to_owned(),
    };
    let mut c = Client::new(params.clone()).unwrap();
    assert_eq!(c.config_get("name"), "V");
    assert_eq!(c.config_get("nonsense"), "");
    assert_eq!(c.config_set("name", "Rogue"), abi::OK);
    assert_eq!(c.config_set("name", ""), abi::ERR_BAD_NAME);
    assert_eq!(c.config_set("port", "x"), abi::ERR_BAD_ARGUMENT);
    drop(c);
    let c = Client::new(params).unwrap();
    assert_eq!(c.config_get("name"), "Rogue");
    // Unknown platforms and patches that do not fit are refused.
    let bad = |platform, game_patch| {
        Client::new(ClientParams {
            data_dir: dir.0.clone(),
            platform,
            game_patch,
            game_build: String::new(),
        })
        .err()
    };
    assert_eq!(bad(0, 1), Some(abi::ERR_BAD_ARGUMENT));
    assert_eq!(bad(5, 1), Some(abi::ERR_BAD_ARGUMENT));
    assert_eq!(bad(2, 70_000), Some(abi::ERR_BAD_ARGUMENT));
}

#[test]
fn the_log_has_timestamps_levels_and_one_line_per_call() {
    let dir = TempDir::new("log");
    let path = dir.0.join("cybercross.log");
    let log = Logger::open(&path, Level::Info, logger::DEFAULT_MAX_BYTES);
    log.log(Level::Info, "test", "first\nsecond\u{7}line");
    log.log(Level::Debug, "test", "hidden");
    log.log(Level::Error, "test", "bad");
    let text = fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text}");
    assert!(
        lines[0].ends_with("INFO  [test] first second line"),
        "{}",
        lines[0]
    );
    assert!(lines[1].ends_with("ERROR [test] bad"), "{}", lines[1]);
    let stamp = &lines[0][..23];
    assert_eq!(stamp.as_bytes()[4], b'-');
    assert_eq!(stamp.as_bytes()[10], b' ');
    assert_eq!(stamp.as_bytes()[19], b'.');
    log.set_level(Level::Debug);
    log.log(Level::Debug, "test", "now shown");
    assert!(fs::read_to_string(&path).unwrap().contains("now shown"));

    assert_eq!(logger::timestamp(UNIX_EPOCH), "1970-01-01 00:00:00.000");
    assert_eq!(
        logger::timestamp(UNIX_EPOCH + Duration::from_millis(946_684_800_123)),
        "2000-01-01 00:00:00.123"
    );
    assert_eq!(
        logger::timestamp(UNIX_EPOCH + Duration::from_secs(1_709_164_800 + 3661)),
        "2024-02-29 01:01:01.000"
    );
}

#[test]
fn the_log_rotates_once_and_stays_capped() {
    let dir = TempDir::new("rotate");
    let path = dir.0.join("cybercross.log");
    let rotated = dir.0.join("cybercross.log.1");
    let cap = 4096u64;
    let log = Logger::open(&path, Level::Info, cap);
    let line = "x".repeat(100);
    let mut seen_rotation = false;
    for i in 0..400 {
        log.log(Level::Info, "test", &format!("{i:04} {line}"));
        let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        assert!(size <= cap, "log grew to {size}");
        seen_rotation |= rotated.exists();
    }
    assert!(seen_rotation);
    let rot = fs::metadata(&rotated).unwrap().len();
    assert!(rot <= cap && rot > 0);
    // Only one rotated file ever exists.
    let files: Vec<_> = fs::read_dir(&dir.0).unwrap().collect();
    assert_eq!(files.len(), 2);
    // The newest line is in the current file and the file starts at a line boundary.
    let current = fs::read_to_string(&path).unwrap();
    assert!(current.contains("0399"));
    assert!(current.lines().all(|l| l.starts_with("20")));
    // A new logger on the same path appends and keeps the cap.
    drop(log);
    let log = Logger::open(&path, Level::Info, cap);
    log.log(Level::Info, "test", "after reopen");
    assert!(fs::read_to_string(&path).unwrap().contains("after reopen"));
}

#[test]
fn the_log_never_holds_the_invite_and_shows_addresses_only_at_debug() {
    let hub = TestHub::start();
    let mut host = Peer::new("Host");
    host.use_hub(&hub);
    let mut guest = Peer::new("Anna");
    // The info level is the default.
    assert_eq!(host.client.host(), abi::OK);
    let invite = host.client.invite();
    let code: String = invite.split('@').next().unwrap().replace('-', "");
    assert_eq!(guest.client.join(&invite), abi::OK);
    let mut w = World::new(vec![host, guest]);
    assert!(w.run_until(Duration::from_secs(12), |w| {
        w.peers[1].client.state() == abi::STATE_JOINED && w.peers[0].client.remote_count() == 1
    }));
    w.run_for(Duration::from_millis(300));
    for p in &w.peers {
        let text = p.log_text();
        assert!(!text.is_empty());
        assert!(
            !text.to_uppercase().contains(&code),
            "invite in the log:\n{text}"
        );
        assert!(
            !text.contains("127.0.0.1"),
            "address at info level:\n{text}"
        );
    }
    assert!(w.peers[1].log_text().contains("joined the session"));
    assert!(w.peers[0].log_text().contains("player 2 joined: Anna"));

    // At debug level addresses appear, still without the secret.
    let mut host2 = Peer::new("Host2");
    host2.use_hub(&hub);
    assert_eq!(host2.client.config_set("log_level", "debug"), abi::OK);
    assert_eq!(host2.client.host(), abi::OK);
    let code2: String = host2
        .client
        .invite()
        .split('@')
        .next()
        .unwrap()
        .replace('-', "");
    let mut w2 = World::new(vec![host2]);
    w2.run_for(Duration::from_millis(600));
    let text = w2.peers[0].log_text();
    assert!(text.contains("127.0.0.1"), "{text}");
    assert!(!text.to_uppercase().contains(&code2), "{text}");
}

#[test]
fn script_log_lines_never_carry_an_invite() {
    let mut host = Peer::new("Host");
    assert_eq!(host.client.host(), abi::OK);
    let invite = host.client.invite();
    let code: String = invite.split('@').next().unwrap().replace('-', "");
    host.client
        .log_line(2, &format!("Hosting. Invite copied: {invite}"));
    host.client
        .log_line(2, &format!("again ({}).", invite.to_lowercase()));
    host.client.log_line(2, "Ordinary message stays intact");
    let text = host.log_text();
    assert!(
        !text.to_uppercase().contains(&code),
        "invite in the log:\n{text}"
    );
    assert!(!text.to_uppercase().replace('-', "").contains(&code));
    assert!(text.contains("Invite copied: <invite>"), "{text}");
    assert!(text.contains("Ordinary message stays intact"));
}

#[test]
fn a_settings_file_that_is_not_utf8_is_read_and_left_alone() {
    let dir = TempDir::new("cfg-latin1");
    let path = dir.0.join(FILE_NAME);
    let mut bytes = b"install_id = 0102030405060708090a0b0c0d0e0f10\nname = Zo".to_vec();
    bytes.push(0xEB); // e with a diaeresis in Latin-1
    bytes.extend_from_slice(b"\nport = 31000\n");
    fs::write(&path, &bytes).unwrap();
    let (cfg, _) = Config::load(&dir.0);
    assert_eq!(cfg.values().port, 31000);
    assert_eq!(cfg.values().install_id[0], 1);
    assert_eq!(cfg.values().install_id[15], 16);
    assert_eq!(fs::read(&path).unwrap(), bytes);
}

#[test]
fn a_settings_path_that_cannot_be_read_is_not_overwritten() {
    let dir = TempDir::new("cfg-unreadable");
    // A directory where the file should be: reading it fails with something other than
    // "not found".
    fs::create_dir(dir.0.join(FILE_NAME)).unwrap();
    let (cfg, messages) = Config::load(&dir.0);
    assert!(
        messages.iter().any(|m| m.contains("cannot read")),
        "{messages:?}"
    );
    assert!(dir.0.join(FILE_NAME).is_dir());
    assert_eq!(cfg.values().port, 27078);
}
