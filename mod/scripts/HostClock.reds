module CyberCross

// Keeps every guest's time of day on the host's. The host announces its game time every few
// seconds; a guest sets its own clock when the two drift apart. Nothing happens unless the
// session flags say the host clock is on.
public class HostClock extends IScriptable {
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

  // True while the clock is better left alone: a menu is open (the game stands still in the
  // pause menu, but what the host says still arrives there), or the local player is in
  // combat or in a scene that takes control from them.
  private func IsBusy(game: GameInstance) -> Bool {
    let ui: ref<IBlackboard> = GameInstance.GetBlackboardSystem(game).Get(GetAllBlackboardDefs().UI_System);
    if IsDefined(ui) && ui.GetBool(GetAllBlackboardDefs().UI_System.IsInMenu) {
      return true;
    }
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

  // Guest side: brings the time of day to the host's. The guest keeps its own date: the
  // game's clock counts seconds since the start of the save, days included, and two saves
  // are days apart, so only the part within the day is compared and moved.
  //
  // Forward is the direction the game itself moves a clock in (its time skip). Backward is
  // avoided where it can be: a guest that is a little ahead stays ahead (the host's clock
  // stops in its pause menu, so every visit there puts the guests ahead by that much), and
  // a move back is never taken across the guest's own midnight, where going on to the same
  // time of day gives the same result without the date going back.
  private func Apply(game: GameInstance, hostSeconds: Int32) {
    let timeSystem: ref<TimeSystem> = GameInstance.GetTimeSystem(game);
    if !IsDefined(timeSystem) || timeSystem.IsPausedState() {
      return;
    }
    // The host repeats its time, so the correction comes at the next announcement.
    if this.IsBusy(game) {
      return;
    }
    if this.m_now - this.m_lastCorrection < this.m_settings.clockMinInterval {
      return;
    }
    let day: Int32 = 86400;
    let local: Int32 = GameTime.GetSeconds(timeSystem.GetGameTime());
    let ahead: Int32 = CCClockDifference(hostSeconds, local);
    if ahead >= 0 {
      if ahead <= this.m_settings.clockThreshold {
        return;
      }
    } else {
      if -ahead <= this.m_settings.clockBackTolerance {
        return;
      }
      if (local % day) + ahead < 0 {
        ahead += day;
      }
    }
    timeSystem.SetGameTimeBySeconds(local + ahead);
    this.m_lastCorrection = this.m_now;
    CCLog(CC_LOG_INFO(), s"clock: moved by \(ahead) game seconds to the host's time of day");
  }
}

// How far the host's time of day is ahead of the local one, in game seconds, the short way
// round the day: between minus and plus twelve hours.
public func CCClockDifference(hostSeconds: Int32, localSeconds: Int32) -> Int32 {
  let day: Int32 = 86400;
  let ahead: Int32 = (hostSeconds % day) - (localSeconds % day);
  if ahead > day / 2 {
    ahead -= day;
  } else if ahead <= -(day / 2) {
    ahead += day;
  }
  return ahead;
}
