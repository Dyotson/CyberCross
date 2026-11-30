module CyberCross.Remote

import CyberCross.*

// Keeps one RemotePlayer per player the core lists, decides who gets a puppet, and drives
// the puppets every frame.
public class RemotePlayerManager extends IScriptable {
  private let m_settings: CyberCrossSettings;
  private let m_spawner: ref<PuppetSpawner>;
  private let m_players: array<ref<RemotePlayer>>;
  private let m_now: Float;
  private let m_identityTimer: Float;
  private let m_fallbackSaid: Bool;

  public func Init(settings: CyberCrossSettings) {
    this.m_settings = settings;
    this.m_spawner = null;
    if !settings.forceVanillaSpawner {
      this.m_spawner = CreateCodewareSpawner();
    }
    if !IsDefined(this.m_spawner) {
      this.m_spawner = new VanillaPuppetSpawner();
    }
    this.m_identityTimer = 1000.0;
  }

  public func BackendName() -> String {
    if IsDefined(this.m_spawner) {
      return this.m_spawner.BackendName();
    }
    return "none";
  }

  public func PlayerCount() -> Int32 {
    return ArraySize(this.m_players);
  }

  // The remote player at an index of the current list, or null.
  public func PlayerAt(index: Int32) -> ref<RemotePlayer> {
    if index < 0 || index >= ArraySize(this.m_players) {
      return null;
    }
    return this.m_players[index];
  }

  public func FindPlayer(id: Uint32) -> ref<RemotePlayer> {
    return this.Find(id);
  }

  // Removes a player's puppet and lets a new one spawn at once.
  public func Respawn(game: GameInstance, id: Uint32) {
    let player: ref<RemotePlayer> = this.Find(id);
    if IsDefined(player) {
      player.Despawn(this.m_spawner, game, this.m_now, 0.0);
    }
  }

  // Finds the puppet of a remote player, for the parts of the mod that act on it.
  public func FindPuppet(id: Uint32) -> wref<ScriptedPuppet> {
    let player: ref<RemotePlayer> = this.Find(id);
    if IsDefined(player) {
      return player.GetPuppet();
    }
    return null;
  }

  // Passes a finished vanilla spawn request on to the vanilla spawner. True when the
  // request was ours.
  public func ClaimSpawnResult(game: GameInstance, result: SpawnRequestResult) -> Bool {
    let vanilla: ref<VanillaPuppetSpawner> = this.m_spawner as VanillaPuppetSpawner;
    if !IsDefined(vanilla) {
      return false;
    }
    return vanilla.OnSpawnFinished(game, result);
  }

  public func OnSessionStart(system: ref<CyberCrossSystem>) {
    this.m_now = 0.0;
    this.m_identityTimer = 1000.0;
    CCLog(CC_LOG_INFO(), s"other players are shown through the \(this.BackendName()) spawner");
    // Said once per game start, not per session.
    if !this.m_fallbackSaid && IsDefined(this.m_spawner as VanillaPuppetSpawner) {
      this.m_fallbackSaid = true;
      system.Notify(CCText.NoCodeware(), false);
    }
  }

  public func OnSessionEnd(system: ref<CyberCrossSystem>) {
    this.DespawnAll(system.GetGame());
  }

  // Housekeeping while no session runs: characters given back when the last one ended are
  // seen out of the world.
  public func OnIdle(game: GameInstance, dt: Float) {
    if IsDefined(this.m_spawner) && GameInstance.IsValid(game) {
      this.m_spawner.Tick(game, dt);
    }
  }

  // Removes every puppet and forgets every player. Safe to call at any time, also twice.
  public func DespawnAll(game: GameInstance) {
    if IsDefined(this.m_spawner) && GameInstance.IsValid(game) {
      this.m_spawner.ReleaseAll(game);
    }
    ArrayClear(this.m_players);
  }

  public func OnEvent(system: ref<CyberCrossSystem>, ev: ref<CCEvent>) {
    if ev.type == CC_EV_PEER_LEFT() {
      this.Forget(system.GetGame(), ev.U32(0));
    }
  }

  public func OnFrame(system: ref<CyberCrossSystem>, player: ref<PlayerPuppet>, dt: Float) {
    let game: GameInstance = system.GetGame();
    this.m_now += dt;
    this.m_identityTimer += dt;
    let identityDue: Bool = this.m_identityTimer >= this.m_settings.identityInterval;
    if identityDue {
      this.m_identityTimer = 0.0;
    }
    this.m_spawner.Tick(game, dt);

    this.ReadCore(identityDue);
    this.RemoveUnlisted(game);

    let playerPosition: Vector4 = player.GetWorldPosition();
    let spawnsLeft: Int32 = this.m_settings.maxSpawnsPerFrame;
    let i: Int32 = 0;
    while i < ArraySize(this.m_players) {
      let remote: ref<RemotePlayer> = this.m_players[i];
      let wanted: Bool = remote.WantsPuppet(this.m_settings, Vector4.Distance(playerPosition, remote.pose.position));
      if wanted {
        if !remote.HasTicket() {
          if spawnsLeft > 0 && remote.Spawn(this.m_spawner, game, this.m_now) {
            spawnsLeft -= 1;
          }
        } else {
          remote.Update(this.m_spawner, game, this.m_settings, dt, this.m_now);
        }
      } else if remote.HasTicket() {
        remote.Despawn(this.m_spawner, game, this.m_now, this.m_settings.respawnDelay);
      }
      i += 1;
    }
  }

  // Reads every listed player's pose from the core. All getters of one player must run
  // between its select and the next, so nothing else happens inside this loop.
  private func ReadCore(identityDue: Bool) {
    let i: Int32 = 0;
    while i < ArraySize(this.m_players) {
      this.m_players[i].listed = false;
      i += 1;
    }
    let count: Uint32 = CC_RemoteCount();
    let index: Uint32 = 0u;
    while index < count {
      let id: Uint32 = CC_RemoteIdAt(index);
      index += 1u;
      if id != 0u && CC_RemoteSelect(id) {
        let remote: ref<RemotePlayer> = this.Find(id);
        let isNew: Bool = !IsDefined(remote);
        if isNew {
          remote = new RemotePlayer();
          remote.id = id;
          ArrayPush(this.m_players, remote);
        }
        remote.listed = true;
        remote.ReadPose();
        if isNew || identityDue {
          remote.ReadIdentity();
        }
      }
    }
  }

  // Players the core no longer lists have left; their puppets go with them.
  private func RemoveUnlisted(game: GameInstance) {
    let i: Int32 = ArraySize(this.m_players) - 1;
    while i >= 0 {
      let remote: ref<RemotePlayer> = this.m_players[i];
      if !remote.listed {
        remote.Despawn(this.m_spawner, game, this.m_now, 0.0);
        ArrayErase(this.m_players, i);
      }
      i -= 1;
    }
  }

  private func Forget(game: GameInstance, id: Uint32) {
    let i: Int32 = 0;
    while i < ArraySize(this.m_players) {
      if this.m_players[i].id == id {
        this.m_players[i].Despawn(this.m_spawner, game, this.m_now, 0.0);
        ArrayErase(this.m_players, i);
        return;
      }
      i += 1;
    }
  }

  private func Find(id: Uint32) -> ref<RemotePlayer> {
    let i: Int32 = 0;
    while i < ArraySize(this.m_players) {
      if this.m_players[i].id == id {
        return this.m_players[i];
      }
      i += 1;
    }
    return null;
  }
}
