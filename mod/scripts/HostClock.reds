module CyberCross

// Keeps every guest's time of day on the host's. The host announces its game time every few
// seconds; a guest sets its own clock when the two drift apart. Nothing happens unless the
// session flags say the host clock is on.
public class HostClock extends CyberCrossModule {
  private let m_settings: CyberCrossSettings;
  private let m_sendTimer: Float;
  private let m_now: Float;
  private let m_lastCorrection: Float;

  public func Init(settings: CyberCrossSettings) {
    this.m_settings = settings;
    this.Reset();
  }

  public func OnSessionStart(system: ref<CyberCrossSystem>) {
    this.Reset();
  }

  public func OnSessionEnd(system: ref<CyberCrossSystem>) {
    this.Reset();
  }

  public func OnFrame(system: ref<CyberCrossSystem>, player: ref<PlayerPuppet>, dt: Float) {
    this.m_now += dt;
    if CC_State() != CC_STATE_HOSTING() || !this.ClockEnabled(system) {
      return;
    }
    this.m_sendTimer += dt;
    if this.m_sendTimer < this.m_settings.worldTimeInterval {
      return;
    }
    this.m_sendTimer = 0.0;
    this.Broadcast(player.GetGame());
  }

  public func OnEvent(system: ref<CyberCrossSystem>, ev: ref<CCEvent>) {
    if ev.type != CC_EV_WORLD_TIME() || CC_State() != CC_STATE_JOINED() || !this.ClockEnabled(system) {
      return;
    }
    this.Apply(system.GetGame(), Cast<Int32>(ev.U32(0)));
  }

  private func Reset() {
    this.m_sendTimer = 0.0;
    this.m_now = 0.0;
    // A guest corrects as soon as the first host time arrives.
    this.m_lastCorrection = -1000.0;
  }

  private func ClockEnabled(system: ref<CyberCrossSystem>) -> Bool {
    return (system.GetSessionFlags() & CC_SET_HOST_CLOCK()) != 0u;
  }

  // Host side: the current game time in seconds. Weather is not synchronised yet (zero).
  private func Broadcast(game: GameInstance) {
    let timeSystem: ref<TimeSystem> = GameInstance.GetTimeSystem(game);
    if !IsDefined(timeSystem) {
      return;
    }
    let seconds: Int32 = GameTime.GetSeconds(timeSystem.GetGameTime());
    if seconds < 0 {
      return;
    }
    CC_SendBegin(CC_OUT_WORLD_TIME());
    CC_SendU32(0u, Cast<Uint32>(seconds));
    CC_SendU64(0u, 0ul);
    CC_SendCommit();
  }

  // True while the local player is in combat or in a scene that takes control from them.
  private func IsBusy(game: GameInstance) -> Bool {
    let system: ref<PlayerSystem> = GameInstance.GetPlayerSystem(game);
    if !IsDefined(system) {
      return false;
    }
    let player: ref<PlayerPuppet> = system.GetLocalPlayerControlledGameObject() as PlayerPuppet;
    if !IsDefined(player) {
      return false;
    }
    let blackboard: ref<IBlackboard> = player.GetPlayerStateMachineBlackboard();
    if !IsDefined(blackboard) {
      return false;
    }
    let defs: ref<AllBlackboardDefinitions> = GetAllBlackboardDefs();
    if blackboard.GetInt(defs.PlayerStateMachine.Combat) == EnumInt(gamePSMCombat.InCombat) {
      return true;
    }
    let tier: Int32 = blackboard.GetInt(defs.PlayerStateMachine.HighLevel);
    return tier >= EnumInt(gamePSMHighLevel.SceneTier3) && tier <= EnumInt(gamePSMHighLevel.SceneTier5);
  }

  // Guest side: moves the clock to the host's time when the difference is worth correcting.
  private func Apply(game: GameInstance, hostSeconds: Int32) {
    let timeSystem: ref<TimeSystem> = GameInstance.GetTimeSystem(game);
    if !IsDefined(timeSystem) || timeSystem.IsPausedState() {
      return;
    }
    // Not while the player is in a scene or in combat; the host repeats its time, so the
    // correction comes at the next announcement after that.
    if this.IsBusy(game) {
      return;
    }
    if this.m_now - this.m_lastCorrection < this.m_settings.clockMinInterval {
      return;
    }
    let difference: Int32 = hostSeconds - GameTime.GetSeconds(timeSystem.GetGameTime());
    if difference < 0 {
      difference = -difference;
    }
    if difference <= this.m_settings.clockThreshold {
      return;
    }
    timeSystem.SetGameTimeBySeconds(hostSeconds);
    this.m_lastCorrection = this.m_now;
  }
}
