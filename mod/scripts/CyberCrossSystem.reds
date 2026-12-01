module CyberCross

import CyberCross.Remote.*

// Re-arms the system's frame loop. Each callback carries the generation it was armed in,
// so callbacks left over from a stopped or restarted loop do nothing.
public class CyberCrossFrameCallback extends DelayCallback {
  private let m_system: wref<CyberCrossSystem>;
  private let m_generation: Int32;

  public static func Create(system: ref<CyberCrossSystem>, generation: Int32) -> ref<CyberCrossFrameCallback> {
    let callback: ref<CyberCrossFrameCallback> = new CyberCrossFrameCallback();
    callback.m_system = system;
    callback.m_generation = generation;
    return callback;
  }

  public func Call() {
    if IsDefined(this.m_system) {
      this.m_system.OnFrameCallback(this.m_generation);
    }
  }
}

// The session lifecycle and the per-frame loop. It runs while a player is attached to the
// world: every frame during a session, a slow poll otherwise. All gameplay parts hang off it
// as modules. Nothing in this class is saved.
public class CyberCrossSystem extends ScriptableSystem {
  private let m_settings: CyberCrossSettings;
  private let m_sampler: ref<LocalPlayerSampler>;
  private let m_remote: ref<RemotePlayerManager>;
  private let m_clock: ref<HostClock>;
  private let m_combat: ref<CyberCrossCombat>;
  private let m_markers: ref<MapMarkers>;

  private let m_player: wref<PlayerPuppet>;
  private let m_playerId: EntityID;
  private let m_attached: Bool;
  // Bumped whenever the loop stops or restarts; see CyberCrossFrameCallback.
  private let m_generation: Int32;

  private let m_state: Int32;
  // The options in force: the host's own, or what the host announced to this guest.
  private let m_sessionFlags: Uint32;
  private let m_lastEngineTime: Double;
  private let m_hasLastEngineTime: Bool;
  // Engine time at which an intent armed in the main menu may be carried out, once the world
  // has settled after loading.
  private let m_intentAt: Double;

  private let m_peerIds: array<Uint32>;
  private let m_peerNames: array<String>;

  // The system registered under its full script name, or null while the game has not
  // created it (main menu).
  public static func GetInstance(game: GameInstance) -> ref<CyberCrossSystem> {
    if !GameInstance.IsValid(game) {
      return null;
    }
    return GameInstance.GetScriptableSystemsContainer(game).Get(n"CyberCross.CyberCrossSystem") as CyberCrossSystem;
  }

  public func OnAttach() {
    this.m_settings = CyberCrossSettings.Defaults();

    this.m_sampler = new LocalPlayerSampler();
    this.m_sampler.Init(this.m_settings);

    this.m_remote = new RemotePlayerManager();
    this.m_remote.Init(this.m_settings);

    this.m_clock = new HostClock();
    this.m_clock.Init(this.m_settings);

    this.m_combat = new CyberCrossCombat();
    this.m_combat.Init(this.m_settings);

    this.m_markers = new MapMarkers();
    this.m_markers.Init(this.m_settings);
  }

  public func OnDetach() {
    this.Shutdown();
  }

  private final func OnPlayerAttach(request: ref<PlayerAttachRequest>) {
    let puppet: ref<PlayerPuppet> = request.owner as PlayerPuppet;
    // The record is how older game versions told the main menu's player apart; in 2.5 the
    // main menu's player passes this test, which is why an armed intent also waits for the
    // menus to close (CarryOutIntent).
    if !IsDefined(puppet) || puppet.GetRecordID() == t"Character.Player_Puppet_Menu" {
      return;
    }
    this.m_player = puppet;
    this.m_playerId = puppet.GetEntityID();
    this.m_attached = true;
    this.m_hasLastEngineTime = false;
    this.m_intentAt = EngineTime.ToDouble(GameInstance.GetEngineTime(this.GetGameInstance())) + Cast<Double>(this.m_settings.intentDelay);
    this.StartLoop();
  }

  private final func OnPlayerDetach(request: ref<PlayerDetachRequest>) {
    if this.m_attached && request.ownerID == this.m_playerId {
      this.Shutdown();
    }
  }

  // ---- Public interface for menus and other modules --------------------------------

  public func GetSettings() -> CyberCrossSettings {
    return this.m_settings;
  }

  // The game instance this system belongs to, for modules.
  public func GetGame() -> GameInstance {
    return this.GetGameInstance();
  }

  public func GetSampler() -> ref<LocalPlayerSampler> {
    return this.m_sampler;
  }

  public func GetRemotePlayers() -> ref<RemotePlayerManager> {
    return this.m_remote;
  }

  public func GetCombat() -> ref<CyberCrossCombat> {
    return this.m_combat;
  }

  // The session settings in force (CC_SET_*): the host's choice, as announced to guests.
  public func GetSessionFlags() -> Uint32 {
    return this.m_sessionFlags;
  }

  // Host only. Changes the flags and announces them to the guests.
  public func SetSessionFlags(flags: Uint32) -> Bool {
    if this.m_state != CC_STATE_HOSTING() {
      return false;
    }
    this.m_sessionFlags = flags;
    this.AnnounceSettings();
    return true;
  }

  public func GetState() -> Int32 {
    return this.m_state;
  }

  // True while hosting or joined.
  public func IsActive() -> Bool {
    return this.m_state == CC_STATE_HOSTING() || this.m_state == CC_STATE_JOINED();
  }

  // The name a player gave, for messages; empty when unknown.
  public func PeerName(id: Uint32) -> String {
    let i: Int32 = 0;
    while i < ArraySize(this.m_peerIds) {
      if this.m_peerIds[i] == id {
        return this.m_peerNames[i];
      }
      i += 1;
    }
    return "";
  }

  // Starts hosting. The invite is copied to the clipboard once the session is up.
  public func Host() -> Bool {
    if !this.CanStart() {
      return false;
    }
    let result: Int32 = CC_Host();
    return this.AfterStart(result);
  }

  // Joins the session whose invite is on the clipboard.
  public func JoinFromClipboard() -> Bool {
    if !CC_IsReady() {
      this.Notify(CCText.NotLoaded(), true);
      return false;
    }
    let invite: String = CC_ClipboardGet();
    if !CCLooksLikeInvite(invite) {
      this.Notify(CCText.ClipboardEmpty(), true);
      return false;
    }
    return this.Join(invite);
  }

  public func Join(invite: String) -> Bool {
    if !this.CanStart() {
      return false;
    }
    let result: Int32 = CC_Join(invite);
    return this.AfterStart(result);
  }

  // Leaves the session and removes every remote player from the world.
  public func Leave() {
    if !CC_IsReady() {
      return;
    }
    let wasActive: Bool = this.m_state != CC_STATE_OFFLINE();
    CCUiState.Get().kept = false;
    CC_Leave();
    if wasActive {
      this.ApplyState(CC_STATE_OFFLINE(), 0);
    }
  }

  // Copies the hosted session's invite to the clipboard.
  public func CopyInvite() -> Bool {
    let invite: String = CC_IsReady() ? CC_Invite() : "";
    if StrLen(invite) == 0 {
      this.Notify(CCText.NotHosting(), true);
      return false;
    }
    this.AnnounceInvite(invite, false);
    return true;
  }

  // Puts the invite on the clipboard and says so. The invite is a secret: it is shown on
  // screen only when the clipboard cannot be reached, and it never goes to the log.
  private func AnnounceInvite(invite: String, justStarted: Bool) {
    let seconds: Float = this.m_settings.messageSeconds;
    if CC_ClipboardSet(invite) == CC_OK() {
      let copied: String = justStarted ? CCText.HostingInviteCopied() : CCText.InviteCopied();
      CCShowMessage(this.GetGameInstance(), copied, SimpleMessageType.Neutral, seconds);
      CCLog(CC_LOG_INFO(), "the invite was put on the clipboard");
      return;
    }
    let shown: String = justStarted ? CCText.HostingInviteShown(invite) : CCText.InviteShown(invite);
    CCShowMessage(this.GetGameInstance(), shown, SimpleMessageType.Neutral, seconds * 3.0);
    CCLog(CC_LOG_WARN(), "the clipboard is not available; the invite was shown on screen instead");
  }

  // Guest only. Moves the local player next to the host.
  public func TeleportToHost() -> Bool {
    if !CC_IsReady() || CC_State() != CC_STATE_JOINED() {
      this.Notify(CCText.NotGuest(), true);
      return false;
    }
    let player: ref<PlayerPuppet> = this.GetLocalPlayer();
    if !IsDefined(player) || !CC_RemoteSelect(1u) || CC_RemoteU32(CC_F_HAS_STATE()) != 1u {
      this.Notify(CCText.HostPositionUnknown(), true);
      return false;
    }
    let blackboard: ref<IBlackboard> = player.GetPlayerStateMachineBlackboard();
    if IsDefined(blackboard) && blackboard.GetBool(GetAllBlackboardDefs().PlayerStateMachine.MountedToVehicle) {
      this.Notify(CCText.LeaveVehicleFirst(), true);
      return false;
    }
    let target: Vector4 = CCVector(CC_RemoteF32(CC_F_POS_X()), CC_RemoteF32(CC_F_POS_Y()), CC_RemoteF32(CC_F_POS_Z()), 1.0);
    let yaw: Float = CC_RemoteF32(CC_F_YAW());
    // Land a step behind the host rather than inside them.
    let behind: Vector4 = Vector4.FromHeading(yaw) * -1.5;
    target.X += behind.X;
    target.Y += behind.Y;
    let angles: EulerAngles;
    angles.Yaw = yaw;
    GameInstance.GetTeleportationFacility(player.GetGame()).Teleport(player, target, angles);
    return true;
  }

  // Called by the spawn hook for every finished spawn request of the game's spawner.
  public func ClaimSpawnResult(result: SpawnRequestResult) -> Bool {
    if !IsDefined(this.m_remote) {
      return false;
    }
    return this.m_remote.ClaimSpawnResult(this.GetGameInstance(), result);
  }

  // Shows a message to the player. The one place the mod writes to the screen.
  public func Notify(text: String, isProblem: Bool) {
    let kind: SimpleMessageType = isProblem ? SimpleMessageType.Negative : SimpleMessageType.Neutral;
    CCShowMessage(this.GetGameInstance(), text, kind, this.m_settings.messageSeconds);
    CCLog(isProblem ? CC_LOG_WARN() : CC_LOG_INFO(), text);
  }

  // Called by the pause menu while it is open. The game's delay system stands still then,
  // and with it the frame loop below, so the menu keeps the session itself moving: what the
  // core has to report is taken in and acted on. The world is left alone; nothing is
  // sampled and no remote player is moved until the game runs again.
  public func PumpFromMenu() {
    if !this.m_attached || !CC_IsReady() {
      return;
    }
    if this.m_state == CC_STATE_OFFLINE() {
      if CC_State() != CC_STATE_OFFLINE() {
        // A session kept through a load, and the player opened the pause menu before the
        // loop took it up.
        this.Resume();
      }
      return;
    }
    CC_Frame(0.0);
    this.DrainEvents();
    let current: Int32 = CC_State();
    if current != this.m_state {
      this.ApplyState(current, 0);
    }
    // The pause must not count as one long frame afterwards.
    this.m_hasLastEngineTime = false;
  }

  // ---- Frame loop -------------------------------------------------------------------

  public func OnFrameCallback(generation: Int32) {
    if generation != this.m_generation || !this.m_attached {
      return;
    }
    // Re-arm first: a script fault in the tick must not stop the loop.
    this.ArmLoop();
    this.Tick();
  }

  private func StartLoop() {
    this.m_generation += 1;
    this.ArmLoop();
  }

  // Makes sure a callback is pending, replacing the idle poll with a per-frame callback.
  private func EnsureLoop() {
    if this.m_attached {
      this.StartLoop();
    }
  }

  private func ArmLoop() {
    if !this.m_attached {
      return;
    }
    let delay: ref<DelaySystem> = GameInstance.GetDelaySystem(this.GetGameInstance());
    if !IsDefined(delay) {
      return;
    }
    let callback: ref<CyberCrossFrameCallback> = CyberCrossFrameCallback.Create(this, this.m_generation);
    // A timed delay in real time, shorter than any frame, fires on the next frame whatever
    // the game's speed. DelayCallbackNextFrame is not used: one requested from inside
    // another next-frame callback never fires, which stopped this loop after its first
    // round (seen in game 2.5).
    let interval: Float = this.m_state != CC_STATE_OFFLINE() ? this.m_settings.activePollInterval : this.m_settings.idlePollInterval;
    delay.DelayCallback(callback, interval, false);
  }

  private func Tick() {
    if !CC_IsReady() {
      return;
    }
    let polled: Int32 = CC_State();
    if this.m_state == CC_STATE_OFFLINE() {
      // Idle: the next active frame starts its frame time from zero.
      this.m_hasLastEngineTime = false;
      this.m_remote.OnIdle(this.GetGameInstance(), this.m_settings.idlePollInterval);
      if polled == CC_STATE_OFFLINE() {
        this.ForgetKeptSession();
        this.CarryOutIntent();
      } else if this.WorldIsReady() {
        // The core is in a session this system has not begun: one kept through a load.
        this.Resume();
      }
      return;
    }
    let dt: Float = this.MeasureFrameTime();

    let player: ref<PlayerPuppet> = this.GetLocalPlayer();
    let active: Bool = polled == CC_STATE_HOSTING() || polled == CC_STATE_JOINED();
    if active && IsDefined(player) {
      this.m_sampler.Sample(player, dt);
      CC_LocalCommit();
    }
    CC_Frame(dt);
    this.DrainEvents();

    // An event can arrive late; the polled state keeps the lifecycle right.
    let current: Int32 = CC_State();
    if current != this.m_state {
      this.ApplyState(current, 0);
    }
    if this.IsActive() && IsDefined(player) {
      this.m_remote.OnFrame(this, player, dt);
      this.m_clock.OnFrame(this, player, dt);
      this.m_combat.OnFrame(this, player, dt);
      this.m_markers.OnFrame(this, player, dt);
    }
  }

  // Hosts or joins as the player chose in the main menu, once the world has settled.
  private func CarryOutIntent() {
    let ui: ref<CCUiState> = CCUiState.Get();
    if ui.intentKind == 0 || !this.WorldIsReady() {
      return;
    }
    let kind: Int32 = ui.intentKind;
    let invite: String = ui.intentInvite;
    ui.ClearIntent();
    if kind == 1 {
      this.Host();
    } else {
      this.Join(invite);
    }
  }

  // Whether the game is in a world the player plays in, and has been for a moment. The main
  // menu has a world and a player of its own, which is not the game to play in; it counts as
  // "in a menu" for as long as it lasts, and so does a loading screen. Nothing of a session
  // may start before this says yes.
  private func WorldIsReady() -> Bool {
    if !this.m_attached || !IsDefined(this.GetLocalPlayer()) {
      return false;
    }
    let now: Double = EngineTime.ToDouble(GameInstance.GetEngineTime(this.GetGameInstance()));
    if CCUiState.Get().mainMenuOpen || this.IsInMenu() {
      this.m_intentAt = now + Cast<Double>(this.m_settings.intentDelay);
      return false;
    }
    return now >= this.m_intentAt;
  }

  // Takes up a session the core stayed in while the game loaded a save (see Shutdown). The
  // modules start as for a new session, so every other player gets a fresh character and
  // the others get this player's full state again.
  private func Resume() {
    let ui: ref<CCUiState> = CCUiState.Get();
    let state: Int32 = CC_State();
    let options: Uint32 = 0u;
    if ui.kept {
      options = ui.keptFlags;
    } else if state == CC_STATE_HOSTING() {
      options = this.ConfiguredFlags();
    }
    ui.kept = false;
    // What the core collected in the meantime is of the life before the load: shots and
    // hits must not be played or taken now. Only the host's options are still news.
    CC_Frame(0.0);
    options = this.DropQueuedEvents(options);
    state = CC_State();
    if state != CC_STATE_HOSTING() && state != CC_STATE_JOINED() {
      if state == CC_STATE_OFFLINE() {
        this.Notify(CCText.SessionEndedMeanwhile(), true);
      }
      return;
    }
    this.m_state = state;
    this.BeginSession();
    this.m_sessionFlags = options;
    this.m_hasLastEngineTime = false;
    this.Notify(CCText.BackInSession(), false);
    this.EnsureLoop();
  }

  // A session that was kept through a load but ended before the game was back (the host
  // left, the connection was lost): say so once, and throw away what is left of it.
  private func ForgetKeptSession() {
    let ui: ref<CCUiState> = CCUiState.Get();
    if !ui.kept || !this.WorldIsReady() {
      return;
    }
    ui.kept = false;
    CC_Frame(0.0);
    this.DropQueuedEvents(0u);
    this.Notify(CCText.SessionEndedMeanwhile(), true);
  }

  // Empties the core's queue without acting on it. Returns the host's options: the newest
  // announcement in the queue, or `known` when there was none.
  private func DropQueuedEvents(known: Uint32) -> Uint32 {
    let options: Uint32 = known;
    let budget: Int32 = 8192;
    while budget > 0 {
      let type: Int32 = CC_EventNext();
      if type == CC_EV_NONE() {
        return options;
      }
      if type == CC_EV_SETTINGS() {
        options = CC_EventU32(0u);
      }
      budget -= 1;
    }
    return options;
  }

  // Real seconds since the previous tick, independent of time dilation.
  private func MeasureFrameTime() -> Float {
    let now: Double = EngineTime.ToDouble(GameInstance.GetEngineTime(this.GetGameInstance()));
    let dt: Float = 0.0;
    if this.m_hasLastEngineTime {
      dt = Cast<Float>(now - this.m_lastEngineTime);
    }
    this.m_lastEngineTime = now;
    this.m_hasLastEngineTime = true;
    return ClampF(dt, 0.0, this.m_settings.maxFrameTime);
  }

  // Whether the game shows a full-screen menu: the main menu, the pause menu, the map.
  private func IsInMenu() -> Bool {
    let blackboard: ref<IBlackboard> = GameInstance.GetBlackboardSystem(this.GetGameInstance()).Get(GetAllBlackboardDefs().UI_System);
    return IsDefined(blackboard) && blackboard.GetBool(GetAllBlackboardDefs().UI_System.IsInMenu);
  }

  private func GetLocalPlayer() -> ref<PlayerPuppet> {
    let system: ref<PlayerSystem> = GameInstance.GetPlayerSystem(this.GetGameInstance());
    if !IsDefined(system) {
      return null;
    }
    let player: ref<PlayerPuppet> = system.GetLocalPlayerControlledGameObject() as PlayerPuppet;
    if IsDefined(player) && player.IsAttached() {
      return player;
    }
    return null;
  }

  // ---- Events -----------------------------------------------------------------------

  private func DrainEvents() {
    // A frame handles a bounded number of events so a flood cannot stall rendering.
    let budget: Int32 = 256;
    while budget > 0 {
      let type: Int32 = CC_EventNext();
      if type == CC_EV_NONE() {
        return;
      }
      this.Dispatch(CCEvent.ReadCurrent(type));
      budget -= 1;
    }
  }

  private func Dispatch(ev: ref<CCEvent>) {
    switch ev.type {
      case CC_EV_STATE():
        this.ApplyState(Cast<Int32>(ev.U32(0)), Cast<Int32>(ev.U32(1)));
        break;
      case CC_EV_PEER_JOINED():
        this.OnPeerJoined(ev);
        break;
      case CC_EV_PEER_LEFT():
        this.OnPeerLeft(ev);
        break;
      case CC_EV_SETTINGS():
        this.m_sessionFlags = ev.U32(0);
        break;
      default:
        break;
    }
    // Every part sees every event, including those acted on above.
    this.m_remote.OnEvent(this, ev);
    this.m_clock.OnEvent(this, ev);
    this.m_combat.OnEvent(this, ev);
  }

  private func OnPeerJoined(ev: ref<CCEvent>) {
    this.RememberPeer(ev.U32(0), ev.text);
    // Players who were there before this one joined are not news.
    if ev.U32(3) == 0u {
      this.Notify(CCText.PlayerJoined(ev.text), false);
    }
  }

  private func OnPeerLeft(ev: ref<CCEvent>) {
    let id: Uint32 = ev.U32(0);
    let name: String = StrLen(ev.text) > 0 ? ev.text : this.PeerName(id);
    this.ForgetPeer(id);
    if StrLen(name) > 0 {
      this.Notify(CCText.PlayerLeft(name), false);
    }
  }

  private func RememberPeer(id: Uint32, name: String) {
    let i: Int32 = 0;
    while i < ArraySize(this.m_peerIds) {
      if this.m_peerIds[i] == id {
        this.m_peerNames[i] = name;
        return;
      }
      i += 1;
    }
    ArrayPush(this.m_peerIds, id);
    ArrayPush(this.m_peerNames, name);
  }

  private func ForgetPeer(id: Uint32) {
    let i: Int32 = 0;
    while i < ArraySize(this.m_peerIds) {
      if this.m_peerIds[i] == id {
        ArrayErase(this.m_peerIds, i);
        ArrayErase(this.m_peerNames, i);
        return;
      }
      i += 1;
    }
  }

  // ---- Session state ----------------------------------------------------------------

  // Moves the mirrored state to `newState`, runs the module lifecycle and tells the player.
  // `error` is the core's error code when the change came with one.
  private func ApplyState(newState: Int32, error: Int32) {
    let previous: Int32 = this.m_state;
    if newState == previous && error == 0 {
      return;
    }
    this.m_state = newState;
    if newState != CC_STATE_OFFLINE() {
      CCUiState.Get().note = "";
    }
    if previous == CC_STATE_OFFLINE() && newState != CC_STATE_OFFLINE() {
      this.BeginSession();
    }

    switch newState {
      case CC_STATE_CONNECTING():
        if previous == CC_STATE_OFFLINE() {
          this.Notify(CCText.Connecting(), false);
        }
        break;
      case CC_STATE_HOSTING():
        this.OnHosting();
        break;
      case CC_STATE_JOINED():
        this.Notify(CCText.Connected(), false);
        break;
      default:
        if previous != CC_STATE_OFFLINE() {
          this.EndSession();
          if error != 0 {
            this.Notify(CC_ErrorText(error), true);
          } else {
            this.Notify(CCText.LeftSession(), false);
          }
        }
        break;
    }
  }

  private func OnHosting() {
    // The core starts the session with the flags of its "settings" key and tells guests
    // itself; the host only has to know them.
    this.m_sessionFlags = this.ConfiguredFlags();
    let invite: String = CC_Invite();
    if StrLen(invite) > 0 {
      this.AnnounceInvite(invite, true);
    } else {
      this.Notify(CCText.Hosting(), false);
    }
  }

  private func ConfiguredFlags() -> Uint32 {
    let value: Int32 = StringToInt(CC_ConfigGet("settings"), 0);
    if value < 0 {
      return 0u;
    }
    return Cast<Uint32>(value) & (CC_SET_FRIENDLY_FIRE() | CC_SET_HOST_CLOCK());
  }

  // Host only: tells the guests which options are on after a change. A guest learns them
  // from the core's settings event.
  private func AnnounceSettings() {
    this.m_sessionFlags = this.m_sessionFlags & (CC_SET_FRIENDLY_FIRE() | CC_SET_HOST_CLOCK());
    CC_SendBegin(CC_OUT_SETTINGS());
    CC_SendU32(0u, this.m_sessionFlags);
    CC_SendCommit();
  }

  private func BeginSession() {
    // A guest has no options until the host announces them.
    this.m_sessionFlags = 0u;
    ArrayClear(this.m_peerIds);
    ArrayClear(this.m_peerNames);
    this.m_sampler.Reset();
    this.m_remote.OnSessionStart(this);
    this.m_clock.OnSessionStart(this);
    this.m_combat.OnSessionStart(this);
  }

  private func EndSession() {
    this.m_remote.OnSessionEnd(this);
    this.m_clock.OnSessionEnd(this);
    this.m_combat.OnSessionEnd(this);
    this.m_markers.OnSessionEnd(this);
    ArrayClear(this.m_peerIds);
    ArrayClear(this.m_peerNames);
  }

  // The player left the world: a save is being loaded (from the menu, or after a death), or
  // the game goes back to the main menu or ends. Nothing in the world may outlive that, so
  // every character and marker goes. The session itself is another matter: the core runs
  // it on a thread of its own and does not need the game for that, so a session that is up
  // is kept, and the session system that begins after the load takes it up again (Resume).
  // The other players see this one stand still, then go, then come back. The main menu ends
  // a kept session (Menu.reds), and so does the end of the game.
  private func Shutdown() {
    this.m_attached = false;
    this.m_generation += 1;
    let ui: ref<CCUiState> = CCUiState.Get();
    let live: Int32 = CC_IsReady() ? CC_State() : CC_STATE_OFFLINE();
    if this.m_state != CC_STATE_OFFLINE() {
      if live == CC_STATE_HOSTING() || live == CC_STATE_JOINED() {
        ui.kept = true;
        ui.keptFlags = this.m_sessionFlags;
        CCLog(CC_LOG_INFO(), "the player left the world; the session is kept until the game is back");
      }
      this.m_state = CC_STATE_OFFLINE();
      this.EndSession();
    } else if IsDefined(this.m_remote) {
      this.m_remote.DespawnAll(this.GetGameInstance());
    }
    if live != CC_STATE_OFFLINE() && !ui.kept {
      CC_Leave();
    }
    this.m_player = null;
  }

  private func CanStart() -> Bool {
    if !CC_IsReady() {
      this.Notify(CCText.NotLoaded(), true);
      return false;
    }
    if !this.m_attached {
      this.Notify(CCText.LoadSaveFirst(), true);
      return false;
    }
    if CC_State() != CC_STATE_OFFLINE() {
      this.Notify(CC_ErrorText(CC_ERR_BUSY()), true);
      return false;
    }
    return true;
  }

  private func AfterStart(result: Int32) -> Bool {
    if result != CC_OK() {
      this.Notify(CC_ErrorText(result), true);
      return false;
    }
    // The core is connecting from the moment a start succeeds. When the network thread has
    // already ended, only the error code is left: events are visible through CC_Frame only.
    let state: Int32 = CC_State();
    if state == CC_STATE_OFFLINE() {
      let code: Int32 = CC_LastError();
      if code != CC_OK() {
        this.Notify(CC_ErrorText(code), true);
      }
      return false;
    }
    this.ApplyState(state, 0);
    this.EnsureLoop();
    return true;
  }
}
