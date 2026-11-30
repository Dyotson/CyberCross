//! The header and the library must agree: every declared function is exported with the
//! declared signature, and every constant of the header has the value the Rust side uses.

use std::collections::BTreeMap;
use std::ffi::c_char;
use std::fs;

use cc_session::abi;
use cybercross_core as core;

const HEADER: &str = "include/cybercross_core.h";

fn header_text() -> String {
    let path = format!("{}/{HEADER}", env!("CARGO_MANIFEST_DIR"));
    fs::read_to_string(path).expect("the header is readable")
}

/// `name -> normalised signature`, e.g. `uint32_t(char*,uint32_t)`.
fn header_functions(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') || l.starts_with('/') || l.starts_with('*') {
            continue;
        }
        let Some(open) = l.find('(') else { continue };
        let Some(close) = l.rfind(')') else { continue };
        if !l.ends_with(';') || !l[..open].contains("cc_") {
            continue;
        }
        let head = &l[..open];
        let split = head
            .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .map_or(0, |i| i + 1);
        let name = head[split..].to_owned();
        let ret = head[..split].replace(' ', "");
        let params = l[open + 1..close].trim();
        let mut types = Vec::new();
        if params != "void" && !params.is_empty() {
            for p in params.split(',') {
                let p = p.trim();
                let cut = p
                    .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                    .map_or(0, |i| i + 1);
                assert!(cut > 0, "parameter without a type in {l}");
                types.push(p[..cut].replace(' ', ""));
            }
        }
        out.insert(name, format!("{ret}({})", types.join(",")));
    }
    out
}

/// C spelling of a Rust type used in the interface.
trait CType {
    const NAME: &'static str;
}
impl CType for u32 {
    const NAME: &'static str = "uint32_t";
}
impl CType for i32 {
    const NAME: &'static str = "int32_t";
}
impl CType for u64 {
    const NAME: &'static str = "uint64_t";
}
impl CType for f32 {
    const NAME: &'static str = "float";
}
impl CType for () {
    const NAME: &'static str = "void";
}
impl CType for *const c_char {
    const NAME: &'static str = "constchar*";
}
impl CType for *mut c_char {
    const NAME: &'static str = "char*";
}

/// The C signature of an `extern "C"` function pointer type.
trait Signature {
    fn signature() -> String;
}
macro_rules! signature {
    ($($a:ident),*) => {
        impl<R: CType, $($a: CType),*> Signature for unsafe extern "C" fn($($a),*) -> R {
            fn signature() -> String {
                let params: Vec<&str> = vec![$($a::NAME),*];
                format!("{}({})", R::NAME, params.join(","))
            }
        }
    };
}
signature!();
signature!(A);
signature!(A, B);
signature!(A, B, C);
signature!(A, B, C, D);

fn signature_of<F: Signature>(_: F) -> String {
    F::signature()
}

macro_rules! exports {
    ($($name:ident: $ty:ty),* $(,)?) => {{
        let mut m = BTreeMap::new();
        $(
            let f: $ty = core::$name;
            m.insert(stringify!($name).to_owned(), signature_of(f));
        )*
        m
    }};
}

#[test]
fn every_declared_function_is_exported_with_the_declared_signature() {
    let exported = exports! {
        cc_abi_version: unsafe extern "C" fn() -> u32,
        cc_version: unsafe extern "C" fn(*mut c_char, u32) -> u32,
        cc_init: unsafe extern "C" fn(*const c_char, u32, u32, *const c_char) -> i32,
        cc_shutdown: unsafe extern "C" fn(),
        cc_config_get: unsafe extern "C" fn(*const c_char, *mut c_char, u32) -> u32,
        cc_config_set: unsafe extern "C" fn(*const c_char, *const c_char) -> i32,
        cc_host: unsafe extern "C" fn() -> i32,
        cc_join: unsafe extern "C" fn(*const c_char) -> i32,
        cc_leave: unsafe extern "C" fn(),
        cc_state: unsafe extern "C" fn() -> i32,
        cc_last_error: unsafe extern "C" fn() -> i32,
        cc_invite: unsafe extern "C" fn(*mut c_char, u32) -> u32,
        cc_local_id: unsafe extern "C" fn() -> u32,
        cc_stat_u32: unsafe extern "C" fn(u32) -> u32,
        cc_frame: unsafe extern "C" fn(f32) -> u32,
        cc_local_f32: unsafe extern "C" fn(u32, f32),
        cc_local_u32: unsafe extern "C" fn(u32, u32),
        cc_local_u64: unsafe extern "C" fn(u32, u64),
        cc_local_commit: unsafe extern "C" fn(),
        cc_remote_count: unsafe extern "C" fn() -> u32,
        cc_remote_id_at: unsafe extern "C" fn(u32) -> u32,
        cc_remote_select: unsafe extern "C" fn(u32) -> i32,
        cc_remote_f32: unsafe extern "C" fn(u32) -> f32,
        cc_remote_u32: unsafe extern "C" fn(u32) -> u32,
        cc_remote_u64: unsafe extern "C" fn(u32) -> u64,
        cc_remote_str: unsafe extern "C" fn(u32, *mut c_char, u32) -> u32,
        cc_event_next: unsafe extern "C" fn() -> i32,
        cc_event_u32: unsafe extern "C" fn(u32) -> u32,
        cc_event_u64: unsafe extern "C" fn(u32) -> u64,
        cc_event_f32: unsafe extern "C" fn(u32) -> f32,
        cc_event_str: unsafe extern "C" fn(*mut c_char, u32) -> u32,
        cc_send_begin: unsafe extern "C" fn(i32),
        cc_send_u32: unsafe extern "C" fn(u32, u32),
        cc_send_u64: unsafe extern "C" fn(u32, u64),
        cc_send_f32: unsafe extern "C" fn(u32, f32),
        cc_send_str: unsafe extern "C" fn(*const c_char),
        cc_send_commit: unsafe extern "C" fn() -> i32,
        cc_clipboard_get: unsafe extern "C" fn(*mut c_char, u32) -> u32,
        cc_clipboard_set: unsafe extern "C" fn(*const c_char) -> i32,
        cc_log: unsafe extern "C" fn(u32, *const c_char),
        cc_error_text: unsafe extern "C" fn(i32, *mut c_char, u32) -> u32,
    };
    let declared = header_functions(&header_text());
    assert!(
        declared.len() >= 40,
        "parsed only {} functions",
        declared.len()
    );
    for (name, sig) in &declared {
        match exported.get(name) {
            None => panic!("{name} is declared in the header but not exported"),
            Some(have) => assert_eq!(have, sig, "signature of {name}"),
        }
    }
    for name in exported.keys() {
        assert!(
            declared.contains_key(name),
            "{name} is exported but not declared"
        );
    }
}

#[test]
fn every_export_has_an_unmangled_name() {
    let src = fs::read_to_string(format!("{}/src/exports.rs", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let lines: Vec<&str> = src.lines().collect();
    let mut count = 0;
    for (i, l) in lines.iter().enumerate() {
        if let Some(rest) = l.strip_prefix("pub unsafe extern \"C\" fn ") {
            let name = rest.split('(').next().unwrap();
            assert!(name.starts_with("cc_"), "{name}");
            assert_eq!(lines[i - 1], "#[no_mangle]", "{name} lacks #[no_mangle]");
            count += 1;
        }
    }
    assert_eq!(count, header_functions(&header_text()).len());
}

macro_rules! constants {
    ($($n:ident),* $(,)?) => {
        vec![$((concat!("CC_", stringify!($n)), i64::try_from(abi::$n).unwrap())),*]
    };
}

fn rust_constants() -> BTreeMap<&'static str, i64> {
    let mut m: BTreeMap<&'static str, i64> = constants![
        PLATFORM_WINDOWS,
        PLATFORM_LINUX,
        PLATFORM_MACOS,
        PLATFORM_HEADLESS,
        STATE_OFFLINE,
        STATE_CONNECTING,
        STATE_HOSTING,
        STATE_JOINED,
        OK,
        ERR_NOT_INIT,
        ERR_BAD_INVITE,
        ERR_BAD_NAME,
        ERR_BUSY,
        ERR_SOCKET,
        ERR_NO_HUB,
        ERR_HUB_UNREACHABLE,
        ERR_ROOM_NOT_FOUND,
        ERR_TIMEOUT,
        ERR_WIRE_VERSION,
        ERR_GAME_PATCH,
        ERR_FULL,
        ERR_KICKED,
        ERR_NAME_REJECTED,
        ERR_HOST_LEFT,
        ERR_CONNECTION_LOST,
        ERR_PROTOCOL,
        ERR_BAD_ARGUMENT,
        ERR_NOT_HOST,
        ERR_INTERNAL,
        F_POS_X,
        F_POS_Y,
        F_POS_Z,
        F_VEL_X,
        F_VEL_Y,
        F_VEL_Z,
        F_YAW,
        F_PITCH,
        F_SPEED,
        F_FLAGS,
        F_HEALTH,
        F_MOVE,
        F_SEAT,
        F_WEAPON,
        F_PLATFORM,
        F_PING_MS,
        F_BODY,
        F_AGE_MS,
        F_HAS_STATE,
        F_SNAP,
        F_HEALTH_STATE,
        F_RECORD,
        F_NAME,
        F_VEH_VALID,
        F_VEH_RECORD,
        F_VEH_POS_X,
        F_VEH_POS_Y,
        F_VEH_POS_Z,
        F_VEH_ROT_I,
        F_VEH_ROT_J,
        F_VEH_ROT_K,
        F_VEH_ROT_R,
        F_VEH_VEL_X,
        F_VEH_VEL_Y,
        F_VEH_VEL_Z,
        F_VEH_ANG_X,
        F_VEH_ANG_Y,
        F_VEH_ANG_Z,
        F_VEH_FLAGS,
        F_VEH_HEALTH,
        PF_IN_VEHICLE,
        PF_CROUCHING,
        PF_SPRINTING,
        PF_AIMING,
        PF_WEAPON_DRAWN,
        PF_IN_AIR,
        PF_SWIMMING,
        PF_DOWNED,
        PF_DEAD,
        PF_DRIVING,
        PF_IN_COMBAT,
        PF_IN_MENU,
        PF_IN_SCENE,
        PF_TELEPORTED,
        SLOT_WEAPON,
        MOVE_IDLE,
        MOVE_WALK,
        MOVE_JOG,
        MOVE_SPRINT,
        MOVE_CROUCH_WALK,
        MOVE_SLIDE,
        MOVE_CLIMB,
        MOVE_FALL,
        EV_NONE,
        EV_STATE,
        EV_PEER_JOINED,
        EV_PEER_LEFT,
        EV_CHAT,
        EV_EQUIP,
        EV_FIRE,
        EV_HIT,
        EV_HEALTH,
        EV_VEHICLE_ENTER,
        EV_VEHICLE_EXIT,
        EV_WORLD_TIME,
        EV_SETTINGS,
        EV_MARKER,
        EV_APPEARANCE,
        EV_PATH,
        OUT_CHAT,
        OUT_EQUIP,
        OUT_FIRE,
        OUT_HIT,
        OUT_HEALTH,
        OUT_VEHICLE_ENTER,
        OUT_VEHICLE_EXIT,
        OUT_WORLD_TIME,
        OUT_KICK,
        OUT_SETTINGS,
        OUT_MARKER,
        OUT_APPEARANCE,
        SET_FRIENDLY_FIRE,
        SET_HOST_CLOCK,
        STAT_PING_MS,
        STAT_PATH,
        STAT_PLAYERS,
        STAT_BYTES_IN,
        STAT_BYTES_OUT,
        STAT_HUB_OK,
        SLOTS_U32,
        SLOTS_U64,
        SLOTS_F32,
    ]
    .into_iter()
    .collect();
    m.insert("CC_ABI_VERSION", i64::from(cc_runtime::ABI_VERSION));
    m
}

fn header_constants(text: &str) -> BTreeMap<String, i64> {
    let mut out = BTreeMap::new();
    for line in text.lines() {
        let Some(rest) = line.trim().strip_prefix("#define CC_") else {
            continue;
        };
        let mut it = rest.split_whitespace();
        let name = format!("CC_{}", it.next().unwrap());
        let Some(value) = it.next() else { continue };
        let digits = value.trim_end_matches(['u', 'U']);
        let n = match digits.strip_prefix("0x") {
            Some(h) => i64::from_str_radix(h, 16),
            None => digits.parse(),
        };
        out.insert(
            name.clone(),
            n.unwrap_or_else(|_| panic!("{name} = {value}")),
        );
    }
    out
}

#[test]
fn every_constant_of_the_header_matches_the_rust_side() {
    let header = header_constants(&header_text());
    let rust = rust_constants();
    assert!(header.len() > 130, "parsed only {} constants", header.len());
    for (name, value) in &header {
        match rust.get(name.as_str()) {
            None => panic!("{name} is in the header but has no Rust constant"),
            Some(r) => assert_eq!(r, value, "{name}"),
        }
    }
    for name in rust.keys() {
        assert!(
            header.contains_key(*name),
            "{name} has no definition in the header"
        );
    }
}

/// The values of `cc_session::abi` are also checked against the definitions in `cc-wire` and
/// `cc-session` that carry the meaning, not the numbers' names.
#[test]
fn the_constants_agree_with_the_types_that_carry_their_meaning() {
    use cc_wire::{MoveState, Platform, PlayerFlags, SettingsFlags};
    assert_eq!(
        abi::PLATFORM_WINDOWS,
        u32::from(Platform::Windows.to_wire())
    );
    assert_eq!(abi::PLATFORM_LINUX, u32::from(Platform::Linux.to_wire()));
    assert_eq!(abi::PLATFORM_MACOS, u32::from(Platform::MacOs.to_wire()));
    assert_eq!(
        abi::PLATFORM_HEADLESS,
        u32::from(Platform::Headless.to_wire())
    );
    assert_eq!(abi::MOVE_IDLE, u32::from(MoveState::Idle.to_wire()));
    assert_eq!(abi::MOVE_JOG, u32::from(MoveState::Jog.to_wire()));
    assert_eq!(abi::MOVE_FALL, u32::from(MoveState::Fall.to_wire()));
    assert_eq!(
        abi::MOVE_CROUCH_WALK,
        u32::from(MoveState::CrouchWalk.to_wire())
    );
    assert_eq!(
        abi::PF_IN_VEHICLE,
        u32::from(PlayerFlags::IN_VEHICLE.bits())
    );
    assert_eq!(abi::PF_AIMING, u32::from(PlayerFlags::AIMING.bits()));
    assert_eq!(abi::PF_DRIVING, u32::from(PlayerFlags::DRIVING.bits()));
    assert_eq!(abi::PF_IN_SCENE, u32::from(PlayerFlags::IN_SCENE.bits()));
    assert_eq!(
        abi::PF_TELEPORTED,
        u32::from(PlayerFlags::TELEPORTED.bits())
    );
    assert_eq!(abi::SET_FRIENDLY_FIRE, SettingsFlags::FRIENDLY_FIRE.bits());
    assert_eq!(abi::SET_HOST_CLOCK, SettingsFlags::HOST_CLOCK.bits());
    assert_eq!(abi::SLOTS_U32, 4);
    assert_eq!(abi::SLOTS_U64, 2);
    assert_eq!(abi::SLOTS_F32, 8);
    // Every error of the session maps to the number of the same name in the header.
    for e in [
        cc_session::Error::NotConnected,
        cc_session::Error::BadName,
        cc_session::Error::NoPaths,
        cc_session::Error::Timeout,
        cc_session::Error::WireVersion,
        cc_session::Error::GamePatch,
        cc_session::Error::Full,
        cc_session::Error::Kicked,
        cc_session::Error::NameRejected,
        cc_session::Error::HostLeft,
        cc_session::Error::ConnectionLost,
        cc_session::Error::Protocol,
        cc_session::Error::BadArgument,
        cc_session::Error::NotHost,
        cc_session::Error::Internal,
    ] {
        assert_eq!(cc_session::Error::from_code(e.code()), Some(e));
    }
}
