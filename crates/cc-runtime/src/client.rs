//! The object behind the C interface.

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::sync_channel;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use cc_session::{
    abi, EventSlots, LocalState, Outgoing, RemoteView, Session, SessionConfig, SessionState,
    SharedPlayback,
};
use cc_wire::{
    validate_chat, validate_name, BodyType, Invite, Platform, SettingsFlags, GAME_BUILD_MAX,
    MAX_PLAYERS, MAX_POSITION,
};

use crate::config::{Config, KEY_LOG_LEVEL};
use crate::errors::error_text;
use crate::logger::{self, Level, Logger, DEFAULT_MAX_BYTES};
use crate::mailbox::{Shared, MAX_EVENTS};
use crate::net::driver::{Driver, Plan, Role};
use crate::net::sockets::Sockets;
use crate::net::{spawn_reader, NetOptions, Wires, QUEUE_DEPTH};
use crate::{clipboard, ABI_VERSION};

/// File name of the log inside the data directory.
pub const LOG_FILE: &str = "cybercross.log";

/// How long starting a new session waits for the thread of the previous one to let go of
/// its socket.
const RETIRE_WAIT: Duration = Duration::from_millis(600);

/// What `cc_init` passes in.
#[derive(Clone, Debug)]
pub struct ClientParams {
    /// Directory for `cybercross.cfg` and `cybercross.log`.
    pub data_dir: PathBuf,
    /// `CC_PLATFORM_*`.
    pub platform: u32,
    /// Content patch times 1000, or 0 for a tool without a game.
    pub game_patch: u32,
    /// The platform's own build string.
    pub game_build: String,
}

/// Sizes of everything that could grow, for tests and the status line of tools.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Diagnostics {
    /// Events waiting anywhere between the session and the caller.
    pub queued_events: usize,
    /// Events dropped because the caller did not take them.
    pub events_dropped: u64,
    /// Players the playback tracks.
    pub tracked_players: usize,
    /// Connections held by the transport.
    pub connections: usize,
    /// Guest slots held (host).
    pub guests: usize,
    /// Kicked install ids remembered (host).
    pub kicked: usize,
    /// Outgoing messages waiting for the network thread.
    pub queued_outgoing: usize,
    /// Whether the network thread is still running.
    pub net_thread_alive: bool,
}

struct Active {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    /// Reported as `CONNECTING` until the first `frame`, so a new session is always seen
    /// connecting once.
    fresh: bool,
    is_host: bool,
    invite: String,
}

#[derive(Default)]
struct SendBuilder {
    code: Option<i32>,
    u32s: [u32; abi::SLOTS_U32],
    u64s: [u64; abi::SLOTS_U64],
    f32s: [f32; abi::SLOTS_F32],
    text: String,
}

/// One CyberCross core: configuration, log, at most one session and the state the C
/// interface keeps between calls. All methods are meant for one thread, the game's.
pub struct Client {
    config: Config,
    logger: Arc<Logger>,
    platform: Platform,
    game_patch: u16,
    game_build: String,
    options: NetOptions,
    session: Option<Active>,
    retired: Vec<JoinHandle<()>>,
    call_error: i32,
    local: LocalState,
    events: VecDeque<EventSlots>,
    current: EventSlots,
    views: Vec<RemoteView>,
    selected: Option<u8>,
    playback: Option<SharedPlayback>,
    builder: SendBuilder,
    stopped: bool,
}

/// The core's version, as `cc_version` reports it.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn mod_version() -> [u8; 3] {
    let mut out = [0u8; 3];
    for (slot, part) in out.iter_mut().zip(version().split('.')) {
        *slot = part.parse().unwrap_or(0);
    }
    out
}

fn random_u32() -> u32 {
    let mut b = [0u8; 4];
    if getrandom::getrandom(&mut b).is_err() {
        let t = Instant::now().elapsed().subsec_nanos();
        return t ^ 0x5bd1_e995;
    }
    u32::from_le_bytes(b)
}

fn clean_build(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_control() || out.len() + c.len_utf8() > GAME_BUILD_MAX {
            continue;
        }
        out.push(c);
    }
    out
}

fn wait_for(handle: JoinHandle<()>, limit: Duration) {
    let start = Instant::now();
    while !handle.is_finished() && start.elapsed() < limit {
        thread::sleep(Duration::from_millis(2));
    }
    if handle.is_finished() {
        let _ = handle.join();
    }
}

/// Whether the message passes the checks the session would also make, so a bad one is
/// refused at the call and not later in a queue.
fn acceptable(msg: &Outgoing) -> bool {
    let inside = |p: &[f32; 3]| p.iter().all(|c| c.is_finite() && c.abs() <= MAX_POSITION);
    match msg {
        Outgoing::Chat { text } => validate_chat(text).is_ok(),
        Outgoing::Fire { origin, target, .. } => inside(origin) && inside(target),
        Outgoing::Hit { target, damage, .. } => {
            (1..=MAX_PLAYERS).contains(target) && damage.is_finite() && *damage >= 0.0
        }
        Outgoing::Health { percent, .. } => *percent <= 100,
        Outgoing::Kick { target } => (1..=MAX_PLAYERS).contains(target),
        Outgoing::Marker { pos, .. } => inside(pos),
        _ => true,
    }
}

impl Client {
    /// Starts a core with the default network options.
    pub fn new(params: ClientParams) -> Result<Client, i32> {
        Client::with_options(params, NetOptions::default())
    }

    /// Starts a core: reads or creates the configuration, opens the log and installs it for
    /// the other CyberCross crates. Fails with `CC_ERR_BAD_ARGUMENT` for an unknown platform
    /// or a patch that does not fit, and does not fail for a data directory that cannot be
    /// written (the settings then live in memory and the log is dropped).
    pub fn with_options(params: ClientParams, options: NetOptions) -> Result<Client, i32> {
        let platform = u8::try_from(params.platform)
            .ok()
            .and_then(Platform::from_wire)
            .ok_or(abi::ERR_BAD_ARGUMENT)?;
        let game_patch = u16::try_from(params.game_patch).map_err(|_| abi::ERR_BAD_ARGUMENT)?;
        let (config, messages) = Config::load(&params.data_dir);
        let logger = Arc::new(Logger::open(
            &params.data_dir.join(LOG_FILE),
            config.values().log_level,
            DEFAULT_MAX_BYTES,
        ));
        logger::install(&logger);
        let game_build = clean_build(&params.game_build);
        logger.log(
            Level::Info,
            "core",
            &format!(
                "CyberCross core {} starting: platform {}, game patch {}, build {}",
                version(),
                params.platform,
                game_patch,
                game_build
            ),
        );
        for m in messages {
            logger.log(Level::Warn, "config", &m);
        }
        Ok(Client {
            config,
            logger,
            platform,
            game_patch,
            game_build,
            options,
            session: None,
            retired: Vec::new(),
            call_error: 0,
            local: LocalState::default(),
            events: VecDeque::new(),
            current: EventSlots::default(),
            views: Vec::new(),
            selected: None,
            playback: None,
            builder: SendBuilder::default(),
            stopped: false,
        })
    }

    fn log(&self, level: Level, msg: &str) {
        self.logger.log(level, "core", msg);
    }

    // ---- configuration ------------------------------------------------------------

    /// The value of a configuration key, empty for unknown keys.
    pub fn config_get(&self, key: &str) -> String {
        self.config.get(key).unwrap_or_default()
    }

    /// Validates, stores and persists a configuration value.
    pub fn config_set(&mut self, key: &str, value: &str) -> i32 {
        match self.config.set(key, value) {
            Ok(saved) => {
                if !saved {
                    self.log(Level::Warn, "the settings file could not be written");
                }
                if key.trim().eq_ignore_ascii_case(KEY_LOG_LEVEL) {
                    self.logger.set_level(self.config.values().log_level);
                    logger::refresh_max_level(&self.logger);
                }
                abi::OK
            }
            Err(code) => code,
        }
    }

    // ---- session lifecycle --------------------------------------------------------

    fn reap(&mut self, wait: Duration) {
        let start = Instant::now();
        for h in std::mem::take(&mut self.retired) {
            wait_for(h, wait.saturating_sub(start.elapsed()));
        }
    }

    /// Frees the slot of a session that has ended; fails when one is still running.
    fn begin(&mut self) -> Result<(), i32> {
        if let Some(a) = &self.session {
            if a.shared.lock().state != SessionState::Offline {
                return Err(abi::ERR_BUSY);
            }
        }
        if let Some(a) = self.session.take() {
            if let Some(t) = a.thread {
                self.retired.push(t);
            }
        }
        self.reap(RETIRE_WAIT);
        self.events.clear();
        self.views.clear();
        self.selected = None;
        self.playback = None;
        self.current = EventSlots::default();
        Ok(())
    }

    fn spawn_net(&mut self, plan: Plan, sockets: Sockets) -> Result<Arc<Shared>, i32> {
        let (tx, rx) = sync_channel(QUEUE_DEPTH);
        let shared = Arc::new(Shared::new(Instant::now(), tx.clone()));
        let stop = Arc::new(AtomicBool::new(false));
        let mut readers = Vec::new();
        for s in [sockets.v4.as_ref(), sockets.v6.as_ref()]
            .into_iter()
            .flatten()
        {
            match spawn_reader(s.clone(), tx.clone(), stop.clone()) {
                Ok(h) => readers.push(h),
                Err(_) => {
                    stop.store(true, std::sync::atomic::Ordering::Relaxed);
                    return Err(abi::ERR_INTERNAL);
                }
            }
        }
        let wires = Wires {
            rx,
            tx,
            stop: stop.clone(),
            readers,
        };
        let driver = Driver::new(plan, shared.clone(), self.logger.clone(), sockets, wires);
        let for_panic = shared.clone();
        let stop_flag = stop.clone();
        let logger = self.logger.clone();
        let spawned = thread::Builder::new()
            .name("cybercross-net".to_owned())
            .spawn(move || {
                if catch_unwind(AssertUnwindSafe(|| driver.run())).is_err() {
                    logger.log(Level::Error, "net", "the network thread failed");
                    stop.store(true, std::sync::atomic::Ordering::Relaxed);
                    let mut m = for_panic.lock();
                    m.error = abi::ERR_INTERNAL;
                    m.state = SessionState::Offline;
                    m.finished = true;
                    m.push_event(EventSlots {
                        code: abi::EV_STATE,
                        u32s: [abi::STATE_OFFLINE as u32, abi::ERR_INTERNAL as u32, 0, 0],
                        ..EventSlots::default()
                    });
                }
            });
        match spawned {
            Ok(h) => {
                self.session = Some(Active {
                    shared: shared.clone(),
                    thread: Some(h),
                    fresh: true,
                    is_host: false,
                    invite: String::new(),
                });
                Ok(shared)
            }
            Err(_) => {
                stop_flag.store(true, std::sync::atomic::Ordering::Relaxed);
                Err(abi::ERR_INTERNAL)
            }
        }
    }

    fn base_config(&self, invite: &Invite) -> Result<SessionConfig, i32> {
        let v = self.config.values();
        validate_name(&v.name).map_err(|_| abi::ERR_BAD_NAME)?;
        let mut cfg = SessionConfig::new(invite, &v.name, self.platform, self.game_patch);
        cfg.game_build = self.game_build.clone();
        cfg.mod_version = mod_version();
        cfg.install_id = v.install_id;
        cfg.body = BodyType::from_wire(v.body).unwrap_or(BodyType::Unknown);
        cfg.record = v.record;
        cfg.settings = SettingsFlags::from_bits_truncate(v.settings);
        cfg.clock_origin = random_u32();
        Ok(cfg)
    }

    fn note(&mut self, result: Result<(), i32>) -> i32 {
        match result {
            Ok(()) => {
                self.call_error = abi::OK;
                abi::OK
            }
            Err(code) => {
                self.call_error = code;
                self.log(
                    Level::Info,
                    &format!("the call failed: {}", error_text(code)),
                );
                code
            }
        }
    }

    /// Starts hosting with the current configuration. The state is `CONNECTING` until the
    /// first `frame`.
    pub fn host(&mut self) -> i32 {
        let r = self.try_host();
        self.note(r)
    }

    fn try_host(&mut self) -> Result<(), i32> {
        self.begin()?;
        let values = self.config.values().clone();
        validate_name(&values.name).map_err(|_| abi::ERR_BAD_NAME)?;
        let (sockets, moved) = Sockets::bind(&self.options, values.port).map_err(|e| {
            self.log(Level::Warn, &format!("cannot open a socket: {e}"));
            abi::ERR_SOCKET
        })?;
        if moved {
            self.log(
                Level::Warn,
                "the configured port is in use; hosting on a free port instead",
            );
        }
        let candidates = sockets.candidates(&self.options);
        let mut random = [0u8; 13];
        getrandom::getrandom(&mut random).map_err(|_| abi::ERR_INTERNAL)?;
        let mut invite = Invite::generate(random);
        let hub = (!values.hub.is_empty()).then(|| values.hub.clone());
        match &hub {
            Some(h) => invite.set_hub(h).map_err(|_| abi::ERR_BAD_ARGUMENT)?,
            None => {
                let direct = candidates
                    .iter()
                    .find(|a| a.is_ipv4())
                    .copied()
                    .unwrap_or_else(|| {
                        SocketAddr::new(
                            std::net::Ipv4Addr::LOCALHOST.into(),
                            sockets.primary_port(),
                        )
                    });
                invite
                    .set_direct(&direct.to_string())
                    .map_err(|_| abi::ERR_INTERNAL)?;
            }
        }
        let cfg = self.base_config(&invite)?;
        let max_players = cfg.max_players;
        let session = Session::host(cfg).map_err(|e| e.code())?;
        let playback = session.playback();
        let plan = Plan {
            role: Role::Host(Box::new(session)),
            room_id: invite.room_id(),
            wire_version: cc_wire::WIRE_VERSION,
            max_players,
            hub,
            direct: None,
            candidates,
            options: self.options.clone(),
        };
        self.spawn_net(plan, sockets)?;
        if let Some(a) = self.session.as_mut() {
            a.is_host = true;
            a.invite = invite.to_string();
        }
        self.playback = Some(playback);
        self.log(Level::Info, "hosting a session");
        Ok(())
    }

    /// Starts joining the session an invite names. The state is `CONNECTING` until the
    /// first `frame`.
    pub fn join(&mut self, invite: &str) -> i32 {
        let r = self.try_join(invite);
        self.note(r)
    }

    fn try_join(&mut self, text: &str) -> Result<(), i32> {
        self.begin()?;
        let invite = Invite::parse(text).map_err(|_| abi::ERR_BAD_INVITE)?;
        let values = self.config.values().clone();
        let hub = match (&invite.hub, &invite.direct) {
            (Some(h), _) => Some(h.clone()),
            (None, Some(_)) => None,
            (None, None) if !values.hub.is_empty() => Some(values.hub.clone()),
            (None, None) => return Err(abi::ERR_NO_HUB),
        };
        let cfg = self.base_config(&invite)?;
        let (sockets, _) = Sockets::bind(&self.options, 0).map_err(|e| {
            self.log(Level::Warn, &format!("cannot open a socket: {e}"));
            abi::ERR_SOCKET
        })?;
        let candidates = sockets.candidates(&self.options);
        let plan = Plan {
            max_players: cfg.max_players,
            role: Role::Guest(Box::new(cfg)),
            room_id: invite.room_id(),
            wire_version: cc_wire::WIRE_VERSION,
            hub,
            direct: invite.direct.clone(),
            candidates,
            options: self.options.clone(),
        };
        self.spawn_net(plan, sockets)?;
        self.log(Level::Info, "joining a session");
        Ok(())
    }

    /// Leaves or closes the current session. Returns at once; the network thread says
    /// goodbye to the peers and the hub in the background.
    pub fn leave(&mut self) {
        if let Some(a) = self.session.take() {
            a.shared.request_leave();
            if let Some(t) = a.thread {
                self.retired.push(t);
            }
        }
        self.events.clear();
        self.views.clear();
        self.selected = None;
        self.playback = None;
        self.local = LocalState {
            flags: 0,
            ..LocalState::default()
        };
    }

    /// Leaves the session and waits briefly for the network thread to release its
    /// sockets.
    pub fn shutdown(&mut self) {
        self.leave();
        self.reap(Duration::from_secs(2));
        if !self.stopped {
            self.stopped = true;
            logger::uninstall(&self.logger);
            self.log(Level::Info, "core stopped");
        }
    }

    /// `CC_STATE_*`.
    pub fn state(&self) -> i32 {
        match &self.session {
            None => abi::STATE_OFFLINE,
            Some(a) => {
                let s = a.shared.lock().state;
                if a.fresh && s != SessionState::Offline {
                    abi::STATE_CONNECTING
                } else {
                    s.code()
                }
            }
        }
    }

    /// The last `CC_ERR_*` from a failed call or from the end of a session.
    pub fn last_error(&self) -> i32 {
        let ended = self.session.as_ref().map_or(0, |a| a.shared.lock().error);
        if ended != 0 {
            ended
        } else {
            self.call_error
        }
    }

    /// Records an error that happened outside the client, such as a panic at the C
    /// boundary.
    pub fn set_error(&mut self, code: i32) {
        self.call_error = code;
    }

    /// The invite of the hosted session, empty otherwise.
    pub fn invite(&self) -> String {
        match &self.session {
            Some(a) if a.is_host && a.shared.lock().state != SessionState::Offline => {
                a.invite.clone()
            }
            _ => String::new(),
        }
    }

    /// The local player's id, 0 offline.
    pub fn local_id(&self) -> u32 {
        self.session
            .as_ref()
            .map_or(0, |a| u32::from(a.shared.lock().local_id))
    }

    /// A `CC_STAT_*` value.
    pub fn stat_u32(&self, which: u32) -> u32 {
        let Some(a) = &self.session else {
            return 0;
        };
        let m = a.shared.lock();
        if which == abi::STAT_HUB_OK {
            u32::from(m.hub_ok)
        } else {
            m.stats.get(which)
        }
    }

    /// Sizes of the tables and queues that could grow.
    pub fn diagnostics(&self) -> Diagnostics {
        let Some(a) = &self.session else {
            return Diagnostics::default();
        };
        let m = a.shared.lock();
        Diagnostics {
            queued_events: m.queued_events() + self.events.len() + m.footprint.queued_events,
            events_dropped: m.events_dropped + m.stats.events_dropped,
            tracked_players: m.footprint.tracked_players,
            connections: m.footprint.connections,
            guests: m.footprint.guests,
            kicked: m.footprint.kicked,
            queued_outgoing: m.queued_outgoing(),
            net_thread_alive: !m.finished,
        }
    }

    // ---- per frame ----------------------------------------------------------------

    /// Takes the newest results of the network thread and computes every remote player's
    /// state for this instant. Returns the number of events waiting.
    pub fn frame(&mut self, _dt: f32) -> u32 {
        let Some(a) = self.session.as_mut() else {
            return 0;
        };
        a.fresh = false;
        a.shared.take_events(&mut self.events);
        if self.playback.is_none() {
            self.playback = a.shared.lock().playback.clone();
        }
        self.views.clear();
        if let Some(pb) = &self.playback {
            let now = a.shared.now();
            let mut p = pb.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            for id in p.ids() {
                if let Some(v) = p.view(id, now) {
                    self.views.push(v);
                }
            }
        }
        while self.events.len() > MAX_EVENTS {
            self.events.pop_front();
        }
        u32::try_from(self.events.len()).unwrap_or(u32::MAX)
    }

    // ---- local player -------------------------------------------------------------

    /// Sets a float field of the local player.
    pub fn local_f32(&mut self, field: u32, value: f32) {
        self.local.set_f32(field, value);
    }

    /// Sets an integer field of the local player.
    pub fn local_u32(&mut self, field: u32, value: u32) {
        self.local.set_u32(field, value);
    }

    /// Sets a 64-bit field of the local player.
    pub fn local_u64(&mut self, field: u32, value: u64) {
        self.local.set_u64(field, value);
    }

    /// Hands the staged local state to the network thread.
    pub fn local_commit(&mut self) {
        if let Some(a) = &self.session {
            a.shared.put_local(self.local);
            self.local.clear_one_shot();
        }
    }

    // ---- remote players -----------------------------------------------------------

    /// Number of other players, as of the last `frame`.
    pub fn remote_count(&self) -> u32 {
        u32::try_from(self.views.len()).unwrap_or(u32::MAX)
    }

    /// The id of the remote player at `index`, 0 when there is none.
    pub fn remote_id_at(&self, index: u32) -> u32 {
        usize::try_from(index)
            .ok()
            .and_then(|i| self.views.get(i))
            .map_or(0, |v| u32::from(v.id))
    }

    /// Selects the player the `remote_*` getters read. Returns 1 if the id exists.
    pub fn remote_select(&mut self, id: u32) -> i32 {
        self.selected = u8::try_from(id)
            .ok()
            .filter(|i| self.views.iter().any(|v| v.id == *i));
        i32::from(self.selected.is_some())
    }

    fn view(&self) -> Option<&RemoteView> {
        let id = self.selected?;
        self.views.iter().find(|v| v.id == id)
    }

    /// A float field of the selected player.
    pub fn remote_f32(&self, field: u32) -> f32 {
        self.view().map_or(0.0, |v| v.f32_field(field))
    }

    /// An integer field of the selected player.
    pub fn remote_u32(&self, field: u32) -> u32 {
        self.view().map_or(0, |v| v.u32_field(field))
    }

    /// A 64-bit field of the selected player.
    pub fn remote_u64(&self, field: u32) -> u64 {
        self.view().map_or(0, |v| v.u64_field(field))
    }

    /// A string field of the selected player.
    pub fn remote_str(&self, field: u32) -> String {
        self.view()
            .map_or_else(String::new, |v| v.str_field(field).to_owned())
    }

    /// The views computed by the last `frame`, for tools written in Rust.
    pub fn remote_views(&self) -> &[RemoteView] {
        &self.views
    }

    // ---- events -------------------------------------------------------------------

    /// Takes the next event and returns its `CC_EV_*` type, 0 when there is none.
    pub fn event_next(&mut self) -> i32 {
        self.current = self.events.pop_front().unwrap_or_default();
        self.current.code
    }

    /// An integer slot of the event taken last.
    pub fn event_u32(&self, slot: u32) -> u32 {
        usize::try_from(slot)
            .ok()
            .and_then(|i| self.current.u32s.get(i))
            .copied()
            .unwrap_or(0)
    }

    /// A 64-bit slot of the event taken last.
    pub fn event_u64(&self, slot: u32) -> u64 {
        usize::try_from(slot)
            .ok()
            .and_then(|i| self.current.u64s.get(i))
            .copied()
            .unwrap_or(0)
    }

    /// A float slot of the event taken last.
    pub fn event_f32(&self, slot: u32) -> f32 {
        usize::try_from(slot)
            .ok()
            .and_then(|i| self.current.f32s.get(i))
            .copied()
            .unwrap_or(0.0)
    }

    /// The text of the event taken last.
    pub fn event_str(&self) -> &str {
        &self.current.text
    }

    // ---- sending ------------------------------------------------------------------

    /// Starts building a message of `CC_OUT_*` type `code`.
    pub fn send_begin(&mut self, code: i32) {
        self.builder = SendBuilder {
            code: Some(code),
            ..SendBuilder::default()
        };
    }

    /// Sets an integer slot of the message being built; slots out of range are ignored.
    pub fn send_u32(&mut self, slot: u32, value: u32) {
        if let Some(s) = usize::try_from(slot)
            .ok()
            .and_then(|i| self.builder.u32s.get_mut(i))
        {
            *s = value;
        }
    }

    /// Sets a 64-bit slot of the message being built.
    pub fn send_u64(&mut self, slot: u32, value: u64) {
        if let Some(s) = usize::try_from(slot)
            .ok()
            .and_then(|i| self.builder.u64s.get_mut(i))
        {
            *s = value;
        }
    }

    /// Sets a float slot of the message being built.
    pub fn send_f32(&mut self, slot: u32, value: f32) {
        if let Some(s) = usize::try_from(slot)
            .ok()
            .and_then(|i| self.builder.f32s.get_mut(i))
        {
            *s = value;
        }
    }

    /// Sets the text of the message being built.
    pub fn send_str(&mut self, text: &str) {
        self.builder.text = text.to_owned();
    }

    /// Queues the message built so far. Returns `CC_OK` or the reason it was refused.
    pub fn send_commit(&mut self) -> i32 {
        let b = std::mem::take(&mut self.builder);
        let Some(code) = b.code else {
            return abi::ERR_BAD_ARGUMENT;
        };
        let msg = match Outgoing::from_slots(code, &b.u32s, &b.u64s, &b.f32s, &b.text) {
            Ok(m) => m,
            Err(e) => return e.code(),
        };
        let Some(a) = &self.session else {
            return abi::ERR_NOT_INIT;
        };
        let state = a.shared.lock().state;
        if !matches!(state, SessionState::Hosting | SessionState::Joined) {
            return abi::ERR_NOT_INIT;
        }
        if msg.is_host_only() && !a.is_host {
            return abi::ERR_NOT_HOST;
        }
        if !acceptable(&msg) {
            return abi::ERR_BAD_ARGUMENT;
        }
        if a.shared.put_outgoing(msg) {
            abi::OK
        } else {
            abi::ERR_INTERNAL
        }
    }

    // ---- utilities ----------------------------------------------------------------

    /// The clipboard text, empty when unavailable.
    pub fn clipboard_get(&self) -> String {
        clipboard::get()
    }

    /// Replaces the clipboard text.
    pub fn clipboard_set(&self, text: &str) -> i32 {
        if clipboard::set(text) {
            abi::OK
        } else {
            abi::ERR_INTERNAL
        }
    }

    /// Appends a line to the log on behalf of the scripts.
    pub fn log_line(&self, level: u32, text: &str) {
        let text = redact_invites(text);
        self.logger.log(Level::from_number(level), "script", &text);
    }

    /// The `CC_ABI_VERSION` this core implements.
    pub fn abi_version() -> u32 {
        ABI_VERSION
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Replaces every word of `text` that is an invite (the code, with or without a hub or host
/// address) with `<invite>`, so a message shown to the player never puts the secret in the log.
fn redact_invites(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let start = rest
            .find(|c: char| !c.is_whitespace())
            .unwrap_or(rest.len());
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let word = &rest[..end];
        let core = word
            .trim_start_matches(['(', '"', '\'', '<'])
            .trim_end_matches(['.', ',', ';', ':', '!', ')', '"', '\'', '>']);
        let lead = word.len() - word.trim_start_matches(['(', '"', '\'', '<']).len();
        if !core.is_empty() && Invite::parse(core).is_ok() {
            out.push_str(&word[..lead]);
            out.push_str("<invite>");
            out.push_str(&word[lead + core.len()..]);
        } else {
            out.push_str(word);
        }
        rest = &rest[end..];
    }
    out
}
