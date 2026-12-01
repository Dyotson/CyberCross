module CyberCross.Remote

import CyberCross.*

// Where a spawn request stands.
public func PuppetState_Pending() -> Int32 { return 0; }
public func PuppetState_Spawned() -> Int32 { return 1; }
public func PuppetState_Failed() -> Int32 { return 2; }
public func PuppetState_Released() -> Int32 { return 3; }

// Handle for one requested puppet. The spawner fills it in; the owner polls Resolve.
public class PuppetTicket extends IScriptable {
  public let state: Int32;
  public let entityId: EntityID;
  // Vanilla backend: the id of the spawn request while the entity does not exist yet.
  public let requestId: Uint32;
  public let remoteId: Uint32;
  // Seconds since the request, for time-outs and for forgetting stale tickets.
  public let age: Float;
  // Whether the log already says this character was given back.
  public let dismissLogged: Bool;

  public func IsPending() -> Bool {
    return this.state == PuppetState_Pending();
  }
}

// Brings a character into the world on request and takes it out again. Two back ends
// exist: Codeware's DynamicEntitySystem when that mod is installed, and the game's own
// prevention spawner otherwise. Callers only see tickets.
//
// Not declared abstract, and kept in one file with its two subclasses below it: redscript
// 1.0.2 writes a subclass that it compiles before its base into the compiled scripts twice,
// once without any method bodies, and the game then runs the empty copy. Which class is hit
// changes from one compilation to the next. For the same reason the parts of the mod that
// the session system drives share no base class. tools/check-scripts.sh looks for doubles.
public class PuppetSpawner extends IScriptable {
  public func BackendName() -> String {
    return "none";
  }

  // Asks for a character at a place. Returns null when the request could not be made.
  public func Request(game: GameInstance, record: TweakDBID, position: Vector4, yaw: Float, remoteId: Uint32) -> ref<PuppetTicket> {
    return null;
  }

  // Gives the entity back, or withdraws a request that has not been answered yet.
  public func Release(game: GameInstance, ticket: ref<PuppetTicket>) {}

  // Removes every puppet this spawner knows of, including ones whose tickets were lost.
  public func ReleaseAll(game: GameInstance) {}

  // Housekeeping once per frame.
  public func Tick(game: GameInstance, dt: Float) {}

  // The puppet behind a ticket once the entity exists and is attached to the world.
  public func Resolve(game: GameInstance, ticket: ref<PuppetTicket>) -> ref<ScriptedPuppet> {
    if !IsDefined(ticket) || ticket.state == PuppetState_Released() || ticket.state == PuppetState_Failed() {
      return null;
    }
    if !EntityID.IsDefined(ticket.entityId) {
      return null;
    }
    let puppet: ref<ScriptedPuppet> = GameInstance.FindEntityByID(game, ticket.entityId) as ScriptedPuppet;
    if IsDefined(puppet) && puppet.IsAttached() {
      ticket.state = PuppetState_Spawned();
      return puppet;
    }
    return null;
  }

  protected func NewTicket(remoteId: Uint32) -> ref<PuppetTicket> {
    let ticket: ref<PuppetTicket> = new PuppetTicket();
    ticket.state = PuppetState_Pending();
    ticket.remoteId = remoteId;
    return ticket;
  }
}

// The vanilla route. The game's prevention spawner can create any character record at a
// transform and reports the entity back through PreventionSpawnSystem.SpawnRequestFinished,
// which the hook at the end of this file intercepts for requests made here. Nothing is
// written to the save: prevention units are transient.
//
// The system is made for the police, and two of its habits had to be worked around, both
// seen in the game: it does not put a character where the player is looking (see
// HiddenPlace), and it does not take back a character that stands near the player (see
// Dismiss). It is what runs without Codeware.
public class VanillaPuppetSpawner extends PuppetSpawner {
  private let m_tickets: array<ref<PuppetTicket>>;
  // Seconds since released characters were last looked for.
  private let m_recheck: Float;

  public func BackendName() -> String {
    return "vanilla";
  }

  public func Request(game: GameInstance, record: TweakDBID, position: Vector4, yaw: Float, remoteId: Uint32) -> ref<PuppetTicket> {
    let spawner: ref<PreventionSpawnSystem> = GameInstance.GetPreventionSpawnSystem(game);
    if !IsDefined(spawner) || !TDBID.IsValid(record) {
      return null;
    }
    let place: Vector4 = this.HiddenPlace(game, position);
    let transform: WorldTransform;
    let angles: EulerAngles;
    angles.Yaw = yaw;
    WorldTransform.SetPosition(transform, place);
    WorldTransform.SetOrientationEuler(transform, angles);
    let ticket: ref<PuppetTicket> = this.NewTicket(remoteId);
    ticket.requestId = spawner.RequestUnitSpawn(record, transform);
    CCLog(CC_LOG_DEBUG(), s"spawn: asked the game for a character for player \(remoteId) at \(place.X) \(place.Y) \(place.Z), request \(ticket.requestId)");
    ArrayPush(this.m_tickets, ticket);
    return ticket;
  }

  // Where to ask for a character meant for `wanted`. The game's spawner serves the police,
  // who must not appear in front of the player: a request for a place the player can see
  // stays unanswered for as long as the player looks there (seen in the game: six requests
  // in a row, then an answer within a second of the camera turning away). So a place in
  // front of the camera is swapped for one just behind it, and the owner moves the new
  // character to where it belongs (RemotePlayer puts every new character on its pose).
  private func HiddenPlace(game: GameInstance, wanted: Vector4) -> Vector4 {
    let player: ref<GameObject> = GameInstance.GetPlayerSystem(game).GetLocalPlayerControlledGameObject();
    let camera: ref<CameraSystem> = GameInstance.GetCameraSystem(game);
    if !IsDefined(player) || !IsDefined(camera) {
      return wanted;
    }
    let eye: Vector4 = player.GetWorldPosition();
    let forward: Vector4 = camera.GetActiveCameraForward();
    forward.Z = 0.0;
    let length: Float = Vector4.Length2D(forward);
    if length < 0.01 {
      return wanted;
    }
    forward = forward / length;
    let toWanted: Vector4 = wanted - eye;
    if toWanted.X * forward.X + toWanted.Y * forward.Y < -1.0 {
      // Already behind the camera.
      return wanted;
    }
    let hidden: Vector4 = eye - forward * 2.5;
    hidden.Z = eye.Z;
    hidden.W = 1.0;
    return hidden;
  }

  public func Release(game: GameInstance, ticket: ref<PuppetTicket>) {
    if !IsDefined(ticket) || ticket.state == PuppetState_Released() {
      return;
    }
    let spawner: ref<PreventionSpawnSystem> = GameInstance.GetPreventionSpawnSystem(game);
    if ticket.state == PuppetState_Pending() {
      if IsDefined(spawner) {
        spawner.CancelSpawnRequest(ticket.requestId);
      }
    } else {
      this.Dismiss(game, spawner, ticket);
    }
    // The ticket stays in every case. A pending request may still be answered, and the
    // entity must then be removed instead of being left standing in the world; a dismissed
    // character is looked for again until it is gone.
    ticket.state = PuppetState_Released();
    ticket.age = 0.0;
  }

  public func ReleaseAll(game: GameInstance) {
    let i: Int32 = 0;
    while i < ArraySize(this.m_tickets) {
      this.Release(game, this.m_tickets[i]);
      i += 1;
    }
  }

  // Takes a character out of the world. Asking the spawner to despawn it is not enough: it
  // removes a unit when it sees fit, and for one that stands near the player that was never
  // (one was still there minutes after its session had ended; out of the player's sight and
  // with the spawner switched on it stayed as well). Destroying the entity removes it at
  // once, and the spawner's own count of units was right again afterwards (seen in the
  // game). The request to the spawner still goes out first, so its books are told.
  private func Dismiss(game: GameInstance, spawner: ref<PreventionSpawnSystem>, ticket: ref<PuppetTicket>) {
    if !EntityID.IsDefined(ticket.entityId) {
      return;
    }
    if IsDefined(spawner) {
      spawner.RequestDespawn(ticket.entityId);
    }
    let entity: ref<Entity> = GameInstance.FindEntityByID(game, ticket.entityId);
    if IsDefined(entity) {
      EntityGameInterface.Destroy(entity.GetEntity());
    }
    if !ticket.dismissLogged {
      ticket.dismissLogged = true;
      CCLog(CC_LOG_DEBUG(), s"spawn: took the character of player \(ticket.remoteId) out of the world");
    }
  }

  public func Tick(game: GameInstance, dt: Float) {
    // Tickets still owned by a player are aged by that player; only released ones age here.
    this.m_recheck += dt;
    let recheck: Bool = this.m_recheck >= 2.0;
    if recheck {
      this.m_recheck = 0.0;
    }
    let spawner: ref<PreventionSpawnSystem> = GameInstance.GetPreventionSpawnSystem(game);
    let i: Int32 = ArraySize(this.m_tickets) - 1;
    while i >= 0 {
      let ticket: ref<PuppetTicket> = this.m_tickets[i];
      if ticket.state == PuppetState_Released() {
        ticket.age += dt;
        if recheck && EntityID.IsDefined(ticket.entityId) {
          let object: ref<GameObject> = GameInstance.FindEntityByID(game, ticket.entityId) as GameObject;
          if !IsDefined(object) {
            CCLog(CC_LOG_DEBUG(), s"spawn: the character of player \(ticket.remoteId) has left the world");
            ArrayErase(this.m_tickets, i);
          } else if ticket.age < 60.0 {
            this.Dismiss(game, spawner, ticket);
          }
        }
      }
      i -= 1;
    }
    this.Prune(60.0);
  }

  // Called from the hook when a spawn request finishes. Returns true when the result was
  // one of ours, in which case the vanilla prevention logic must not see it.
  public func OnSpawnFinished(game: GameInstance, result: SpawnRequestResult) -> Bool {
    let ticket: ref<PuppetTicket> = this.FindByRequest(result.requestID);
    if !IsDefined(ticket) {
      return false;
    }
    let spawner: ref<PreventionSpawnSystem> = GameInstance.GetPreventionSpawnSystem(game);
    let released: Bool = ticket.state == PuppetState_Released();
    CCLog(CC_LOG_DEBUG(), s"spawn: request \(result.requestID) for player \(ticket.remoteId) finished, success \(result.success), withdrawn \(released)");
    if result.success && ArraySize(result.spawnedObjects) > 0 && IsDefined(result.spawnedObjects[0]) {
      ticket.entityId = result.spawnedObjects[0].GetEntityID();
      if released {
        // Withdrawn while the game was still making it: it goes straight back, and the
        // ticket stays released so Tick sees it out.
        this.Dismiss(game, spawner, ticket);
        ticket.age = 0.0;
      } else {
        ticket.state = PuppetState_Spawned();
      }
    } else {
      if released {
        ArrayRemove(this.m_tickets, ticket);
      } else {
        ticket.state = PuppetState_Failed();
      }
    }
    return true;
  }

  private func FindByRequest(requestId: Uint32) -> ref<PuppetTicket> {
    let i: Int32 = 0;
    while i < ArraySize(this.m_tickets) {
      let ticket: ref<PuppetTicket> = this.m_tickets[i];
      if ticket.requestId == requestId && (ticket.state == PuppetState_Pending() || ticket.state == PuppetState_Released()) {
        return ticket;
      }
      i += 1;
    }
    return null;
  }

  // Drops tickets that are finished with: released or failed ones older than `maxAge`.
  private func Prune(maxAge: Float) {
    let i: Int32 = ArraySize(this.m_tickets) - 1;
    while i >= 0 {
      let ticket: ref<PuppetTicket> = this.m_tickets[i];
      if ticket.state == PuppetState_Failed() || (ticket.state == PuppetState_Released() && ticket.age >= maxAge) {
        ArrayErase(this.m_tickets, i);
      }
      i -= 1;
    }
  }
}

// Codeware's DynamicEntitySystem as a back end. It is the cleaner route: the entity can be
// tagged, is never saved (persistState and persistSpawn are off), and stays spawned however
// far the player is, so distance is decided here and not by the streaming system.
@if(ModuleExists("Codeware"))
public class DynamicEntityPuppetSpawner extends PuppetSpawner {
  private let m_tickets: array<ref<PuppetTicket>>;

  public func BackendName() -> String {
    return "codeware";
  }

  public func Request(game: GameInstance, record: TweakDBID, position: Vector4, yaw: Float, remoteId: Uint32) -> ref<PuppetTicket> {
    let system: ref<DynamicEntitySystem> = GameInstance.GetDynamicEntitySystem();
    if !IsDefined(system) || !TDBID.IsValid(record) {
      return null;
    }
    let angles: EulerAngles;
    angles.Yaw = yaw;
    let spec: ref<DynamicEntitySpec> = new DynamicEntitySpec();
    spec.recordID = record;
    spec.position = position;
    spec.orientation = EulerAngles.ToQuat(angles);
    spec.persistState = false;
    spec.persistSpawn = false;
    spec.alwaysSpawned = true;
    spec.spawnInView = true;
    spec.active = true;
    ArrayPush(spec.tags, PuppetTag());

    let ticket: ref<PuppetTicket> = this.NewTicket(remoteId);
    ticket.entityId = system.CreateEntity(spec);
    if !EntityID.IsDefined(ticket.entityId) {
      CCLog(CC_LOG_DEBUG(), s"spawn: Codeware made no character for player \(remoteId)");
      return null;
    }
    CCLog(CC_LOG_DEBUG(), s"spawn: asked Codeware for a character for player \(remoteId)");
    ArrayPush(this.m_tickets, ticket);
    return ticket;
  }

  public func Release(game: GameInstance, ticket: ref<PuppetTicket>) {
    if !IsDefined(ticket) {
      return;
    }
    let system: ref<DynamicEntitySystem> = GameInstance.GetDynamicEntitySystem();
    if IsDefined(system) && EntityID.IsDefined(ticket.entityId) {
      system.DeleteEntity(ticket.entityId);
    }
    ticket.state = PuppetState_Released();
    ArrayRemove(this.m_tickets, ticket);
  }

  public func ReleaseAll(game: GameInstance) {
    let system: ref<DynamicEntitySystem> = GameInstance.GetDynamicEntitySystem();
    if IsDefined(system) {
      // The tag covers puppets whose tickets were dropped by an earlier fault.
      system.DeleteTagged(PuppetTag());
    }
    let i: Int32 = 0;
    while i < ArraySize(this.m_tickets) {
      this.m_tickets[i].state = PuppetState_Released();
      i += 1;
    }
    ArrayClear(this.m_tickets);
  }
}

// Tag that marks every entity created through the Codeware back end.
public func PuppetTag() -> CName {
  return n"CyberCross.Puppet";
}

// The Codeware back end, or null when Codeware is not part of the compiled scripts.
@if(ModuleExists("Codeware"))
public func CreateCodewareSpawner() -> ref<PuppetSpawner> {
  return new DynamicEntityPuppetSpawner();
}

@if(!ModuleExists("Codeware"))
public func CreateCodewareSpawner() -> ref<PuppetSpawner> {
  return null;
}

// Hands finished spawn requests of the vanilla back end to it. The vanilla handler would
// otherwise register the new character with the prevention system as a police unit.
@wrapMethod(PreventionSpawnSystem)
protected final func SpawnRequestFinished(requestResult: SpawnRequestResult) {
  let system: ref<CyberCrossSystem> = CyberCrossSystem.GetInstance(GetGameInstance());
  if IsDefined(system) && system.ClaimSpawnResult(requestResult) {
    return;
  }
  wrappedMethod(requestResult);
}
