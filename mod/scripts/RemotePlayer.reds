module CyberCross.Remote

import CyberCross.*

// Lets the mod recognise its own puppets. Zero on every other character. The field lives
// only in memory and is never saved.
@addField(ScriptedPuppet)
public let cybercrossRemoteId: Uint32;

// Set on a character whose body must not block anybody; see the hook at the end of this file.
@addField(ScriptedPuppet)
public let cybercrossNoCollider: Bool;

// True for characters this mod spawned to stand in for remote players.
public func CCIsRemotePuppet(entity: wref<Entity>) -> Bool {
  let puppet: wref<ScriptedPuppet> = entity as ScriptedPuppet;
  return IsDefined(puppet) && puppet.cybercrossRemoteId != 0u;
}

// The pose of a remote player at this frame, as the core interpolated it.
public struct RemotePose {
  public let hasState: Bool;
  public let ageMs: Uint32;
  public let position: Vector4;
  public let velocity: Vector4;
  public let yaw: Float;
  public let speed: Float;
  public let flags: Uint32;
  public let move: Uint32;
  public let snap: Bool;
}

// One remote player and the puppet that stands in for them. The manager feeds it the
// pose every frame; everything that touches the game world for this player lives here.
public class RemotePlayer extends IScriptable {
  public let id: Uint32;
  public let name: String;
  public let body: Uint32;
  public let requestedRecord: Uint64;
  public let pose: RemotePose;
  // Set by the manager each frame the core still lists this player.
  public let listed: Bool;
  // True while the puppet must stay where it is (a dead body); cleared with the puppet.
  public let holdPosition: Bool;

  private let m_ticket: ref<PuppetTicket>;
  private let m_puppet: wref<ScriptedPuppet>;
  private let m_setupDone: Bool;
  // True until a new puppet has been put on the pose once: it may have been made elsewhere.
  private let m_placePending: Bool;
  private let m_recordAttempt: Int32;
  private let m_nextSpawnAt: Float;

  // Movement bookkeeping.
  private let m_moveCommand: ref<AIMoveToCommand>;
  private let m_moveTarget: Vector4;
  private let m_moveKind: Int32;
  private let m_moveSentAt: Float;
  private let m_moveFailures: Int32;
  private let m_hasTeleport: Bool;
  private let m_teleportPosition: Vector4;
  private let m_teleportYaw: Float;
  private let m_yawSentAt: Float;
  private let m_lagTime: Float;

  public func HasTicket() -> Bool {
    return IsDefined(this.m_ticket);
  }

  public func GetPuppet() -> wref<ScriptedPuppet> {
    return this.m_puppet;
  }

  public func IsPuppetReady() -> Bool {
    return IsDefined(this.m_puppet) && this.m_setupDone;
  }

  // Reads the pose of the player the core has selected.
  public func ReadPose() {
    this.pose.hasState = CC_RemoteU32(CC_F_HAS_STATE()) == 1u;
    if !this.pose.hasState {
      return;
    }
    this.pose.ageMs = CC_RemoteU32(CC_F_AGE_MS());
    this.pose.position = CCVector(CC_RemoteF32(CC_F_POS_X()), CC_RemoteF32(CC_F_POS_Y()), CC_RemoteF32(CC_F_POS_Z()), 1.0);
    this.pose.velocity = CCVector(CC_RemoteF32(CC_F_VEL_X()), CC_RemoteF32(CC_F_VEL_Y()), CC_RemoteF32(CC_F_VEL_Z()), 0.0);
    this.pose.yaw = CC_RemoteF32(CC_F_YAW());
    this.pose.speed = CC_RemoteF32(CC_F_SPEED());
    this.pose.flags = CC_RemoteU32(CC_F_FLAGS());
    this.pose.move = CC_RemoteU32(CC_F_MOVE());
    this.pose.snap = CC_RemoteU32(CC_F_SNAP()) == 1u;
  }

  // Name, body type and requested record change rarely; the manager reads them on a timer.
  public func ReadIdentity() {
    this.name = CC_RemoteStr(CC_F_NAME());
    let body: Uint32 = CC_RemoteU32(CC_F_BODY());
    let record: Uint64 = CC_RemoteU64(CC_F_RECORD());
    this.body = body;
    this.requestedRecord = record;
  }

  // Whether this player should have a puppet right now. `distance` is to the local player.
  public func WantsPuppet(settings: CyberCrossSettings, distance: Float) -> Bool {
    if !this.pose.hasState || this.pose.ageMs > settings.staleMs {
      return false;
    }
    let radius: Float = settings.spawnRadius;
    if this.HasTicket() {
      radius *= settings.despawnHysteresis;
    }
    return distance <= radius;
  }

  // Requests a puppet. Returns true when a request was made.
  public func Spawn(spawner: ref<PuppetSpawner>, game: GameInstance, now: Float) -> Bool {
    if this.HasTicket() || now < this.m_nextSpawnAt {
      return false;
    }
    let record: TweakDBID = PuppetRoster.Pick(this.body, this.requestedRecord, this.m_recordAttempt, this.id);
    this.m_nextSpawnAt = now + 1.0;
    if !TDBID.IsValid(record) {
      CCLog(CC_LOG_WARN(), s"no character record available for player \(this.id)");
      return false;
    }
    this.m_ticket = spawner.Request(game, record, this.pose.position, this.pose.yaw, this.id);
    this.m_setupDone = false;
    this.ResetMovement();
    return this.HasTicket();
  }

  // Removes the puppet and forgets it. The player stays listed.
  public func Despawn(spawner: ref<PuppetSpawner>, game: GameInstance, now: Float, retryDelay: Float) {
    if this.HasTicket() {
      spawner.Release(game, this.m_ticket);
    }
    this.m_ticket = null;
    this.m_puppet = null;
    this.m_setupDone = false;
    this.holdPosition = false;
    this.m_nextSpawnAt = now + retryDelay;
    this.ResetMovement();
  }

  // Follows the spawn through to a ready puppet, notices a lost one, and moves it. The
  // caller guarantees the player is wanted.
  public func Update(spawner: ref<PuppetSpawner>, game: GameInstance, settings: CyberCrossSettings, dt: Float, now: Float) {
    if !this.HasTicket() {
      return;
    }
    this.m_ticket.age += dt;

    if !this.m_setupDone {
      if this.m_ticket.state == PuppetState_Failed() {
        this.m_recordAttempt += 1;
        this.Despawn(spawner, game, now, settings.respawnDelay);
        return;
      }
      let puppet: ref<ScriptedPuppet> = spawner.Resolve(game, this.m_ticket);
      if IsDefined(puppet) {
        this.m_puppet = puppet;
        this.SetupPuppet(game, settings);
        this.m_placePending = true;
      } else if this.m_ticket.age > settings.spawnTimeout {
        // The record may be unusable on this install; try the next one next time.
        this.m_recordAttempt += 1;
        CCLog(CC_LOG_WARN(), s"puppet for player \(this.id) did not appear, retrying");
        this.Despawn(spawner, game, now, settings.respawnDelay);
      }
      return;
    }

    if !IsDefined(this.m_puppet) || !this.m_puppet.IsAttached() {
      // The engine removed it (streaming, a scripted event). Start over after a pause.
      CCLog(CC_LOG_DEBUG(), s"spawn: the character of player \(this.id) is gone, asking for a new one");
      this.Despawn(spawner, game, now, settings.respawnDelay);
      return;
    }
    if !this.holdPosition && !this.IsThrownDown() {
      this.Drive(settings, dt, now);
    }
  }

  // A body that a car or an explosion has thrown down takes no commands until it is up
  // again; the checks in Drive put it back where it belongs after that.
  private func IsThrownDown() -> Bool {
    let character: ref<NPCPuppet> = this.m_puppet as NPCPuppet;
    return IsDefined(character) && character.IsRagdolling();
  }

  // One-time preparation after the entity exists: make it harmless to and ignored by
  // everyone, and tag it as ours.
  private func SetupPuppet(game: GameInstance, settings: CyberCrossSettings) {
    let puppet: ref<ScriptedPuppet> = this.m_puppet;
    puppet.cybercrossRemoteId = this.id;
    CCLog(CC_LOG_DEBUG(), s"spawn: the character of player \(this.id) is in the world");

    // A neutral attitude group is hostile to nobody and nobody is hostile to it, so
    // neither enemies nor the player's weapon safety treat it as a target.
    let attitude: ref<AttitudeAgent> = puppet.GetAttitudeAgent();
    if IsDefined(attitude) {
      attitude.SetAttitudeGroup(n"neutral");
    }

    // Nothing can kill it. The game has two such modes. "Invulnerable" also refuses every
    // write to the health, including the mod's own, which shows the player's health on the
    // character (seen in the game: the value stayed at 100). "Immortal" lets the health be
    // set and only keeps it from running out. Damage never reaches it either way: the
    // damage hook in Combat.reds takes it out of every hit on these characters.
    let godMode: ref<GodModeSystem> = GameInstance.GetGodModeSystem(game);
    if IsDefined(godMode) {
      godMode.AddGodMode(puppet.GetEntityID(), gameGodModeType.Immortal, n"CyberCross");
    }

    // The stand-ins are citizens, and a citizen ducks, cowers or runs when shots fall: one
    // dropped to the ground at the first shot of the player it stood for. Three things keep
    // it calm. Its record is pointed at the preset without reactions; the reaction component
    // is told to take that preset as its own, which it does not read from the record again;
    // and the component is switched off, after which it drops every stimulus it is handed.
    let noReaction: TweakDBID = t"ReactionPresets.NoReaction";
    if IsDefined(TweakDBInterface.GetReactionPresetRecord(noReaction)) {
      puppet.SetReactionPresetID(noReaction);
      puppet.RefreshCachedReactionPresetData();
    }
    let reactions: ref<ReactionManagerComponent> = puppet.GetStimReactionComponent();
    if IsDefined(reactions) {
      let swap: ref<SwapPresetEvent> = new SwapPresetEvent();
      swap.mappingName = "NoReaction";
      puppet.QueueEvent(swap);
      reactions.Toggle(false);
    }

    if settings.disableCollider {
      puppet.cybercrossNoCollider = true;
      let character: ref<NPCPuppet> = puppet as NPCPuppet;
      let controller: ref<AIHumanComponent> = puppet.GetAIControllerComponent();
      if IsDefined(character) {
        // The game's own switch, which its later updates of the collision respect.
        character.DisableCollision();
      } else if IsDefined(controller) {
        controller.DisableCollider();
      }
    }
    this.m_setupDone = true;
  }

  private func ResetMovement() {
    this.m_moveCommand = null;
    this.m_moveKind = -1;
    this.m_moveFailures = 0;
    this.m_hasTeleport = false;
    this.m_lagTime = 0.0;
    this.m_moveSentAt = -1000.0;
    this.m_yawSentAt = -1000.0;
  }

  // Moves the puppet toward the pose. Close by, the AI walks it there so the stock
  // locomotion animations play. Teleporting is for when walking cannot work: far away,
  // a reported jump, vertical error, states the AI cannot walk (air, water, climbing,
  // vehicles), or a walk that keeps failing.
  private func Drive(settings: CyberCrossSettings, dt: Float, now: Float) {
    let controller: ref<AIHumanComponent> = this.m_puppet.GetAIControllerComponent();
    if !IsDefined(controller) {
      return;
    }
    let current: Vector4 = this.m_puppet.GetWorldPosition();
    let target: Vector4 = this.pose.position;
    let flatError: Float = Vector4.Distance2D(current, target);
    let heightError: Float = AbsF(target.Z - current.Z);
    let flags: Uint32 = this.pose.flags;

    let followExactly: Bool = this.pose.snap
      || this.m_placePending
      || (flags & CC_PF_TELEPORTED()) != 0u
      || (flags & CC_PF_IN_VEHICLE()) != 0u
      || (flags & CC_PF_IN_AIR()) != 0u
      || (flags & CC_PF_SWIMMING()) != 0u
      || this.pose.move == CC_MOVE_CLIMB()
      || this.pose.move == CC_MOVE_FALL()
      || flatError > settings.snapDistance
      || heightError > settings.verticalSnap;

    if flatError > settings.lagDistance {
      this.m_lagTime += dt;
    } else {
      this.m_lagTime = 0.0;
    }
    if this.m_lagTime > settings.lagSeconds {
      followExactly = true;
    }

    if followExactly {
      this.m_lagTime = 0.0;
      this.m_placePending = false;
      this.TeleportTo(controller, target, this.pose.yaw, settings);
      return;
    }

    let moving: Bool = this.pose.speed > settings.remoteIdleSpeed;
    if !moving && flatError <= settings.arriveRadius {
      this.StopWalking(controller);
      this.TurnInPlace(controller, current, settings, now);
      return;
    }
    this.WalkTo(controller, current, target, settings, now);
  }

  // Puts the puppet on the pose at once. Skipped when it is already there.
  private func TeleportTo(controller: ref<AIHumanComponent>, position: Vector4, yaw: Float, settings: CyberCrossSettings) {
    if this.m_hasTeleport
        && Vector4.Distance(this.m_teleportPosition, position) < settings.minTeleportDelta
        && AbsF(CCAngleDelta(this.m_teleportYaw, yaw)) < 1.0 {
      return;
    }
    this.StopWalking(controller);
    let command: ref<AITeleportCommand> = new AITeleportCommand();
    command.position = position;
    command.rotation = yaw;
    command.doNavTest = false;
    controller.SendCommand(command);
    // Teleport commands wait for the puppet's next AI tick, which for distant or
    // low-priority characters is far too slow. Forcing the tick makes them land this frame.
    controller.ForceTickNextFrame();
    this.m_hasTeleport = true;
    this.m_teleportPosition = position;
    this.m_teleportYaw = yaw;
  }

  // A puppet standing still keeps the remote player's facing, turned in steps because each
  // turn is a command.
  private func TurnInPlace(controller: ref<AIHumanComponent>, current: Vector4, settings: CyberCrossSettings, now: Float) {
    if now - this.m_yawSentAt < settings.yawInterval {
      return;
    }
    let delta: Float = CCAngleDelta(this.m_puppet.GetWorldYaw(), this.pose.yaw);
    if AbsF(delta) < settings.yawDeadband {
      return;
    }
    this.m_yawSentAt = now;
    this.TeleportTo(controller, current, this.pose.yaw, settings);
  }

  // Sends a move command toward the pose, ahead of it by the player's speed so the puppet
  // does not trail behind. A command is replaced only when the target moved enough, the
  // gait changed, or the old one ended.
  private func WalkTo(controller: ref<AIHumanComponent>, current: Vector4, target: Vector4, settings: CyberCrossSettings, now: Float) {
    let aim: Vector4 = target;
    if this.pose.speed > settings.remoteIdleSpeed {
      aim.X += this.pose.velocity.X * settings.leadTime;
      aim.Y += this.pose.velocity.Y * settings.leadTime;
    }
    let kind: Int32 = this.PickGait(settings);

    let endedState: Bool = false;
    if IsDefined(this.m_moveCommand) {
      let state: AICommandState = controller.GetCommandState(this.m_moveCommand);
      if Equals(state, AICommandState.Failure) || Equals(state, AICommandState.Interrupted) || Equals(state, AICommandState.Cancelled) {
        this.m_moveFailures += 1;
        endedState = true;
        this.m_moveCommand = null;
      } else if Equals(state, AICommandState.Success) {
        this.m_moveFailures = 0;
        endedState = true;
        this.m_moveCommand = null;
      }
    }
    if this.m_moveFailures >= settings.moveFailuresBeforeTeleport {
      this.m_moveFailures = 0;
      this.TeleportTo(controller, target, this.pose.yaw, settings);
      return;
    }

    let needNew: Bool = !IsDefined(this.m_moveCommand)
      || kind != this.m_moveKind
      || Vector4.Distance2D(aim, this.m_moveTarget) > settings.retargetDistance
      || endedState;
    if !needNew || now - this.m_moveSentAt < settings.retargetInterval {
      return;
    }
    this.StopWalking(controller);

    let position: WorldPosition;
    WorldPosition.SetVector4(position, aim);
    let spec: AIPositionSpec;
    AIPositionSpec.SetWorldPosition(spec, position);

    let command: ref<AIMoveToCommand> = new AIMoveToCommand();
    command.movementTarget = spec;
    command.movementType = IntEnum<moveMovementType>(kind);
    command.rotateEntityTowardsFacingTarget = false;
    command.ignoreNavigation = false;
    command.useStart = false;
    command.useStop = false;
    command.desiredDistanceFromTarget = settings.arriveRadius;
    command.finishWhenDestinationReached = true;
    if controller.SendCommand(command) {
      this.m_moveCommand = command;
      this.m_moveTarget = aim;
      this.m_moveKind = kind;
      this.m_moveSentAt = now;
      this.m_hasTeleport = false;
    } else {
      this.m_moveFailures += 1;
    }
  }

  // The movement command type that matches how fast the player is going.
  private func PickGait(settings: CyberCrossSettings) -> Int32 {
    if (this.pose.flags & CC_PF_SPRINTING()) != 0u || this.pose.speed > settings.remoteRunMax {
      return EnumInt(moveMovementType.Sprint);
    }
    if this.pose.speed > settings.remoteWalkMax {
      return EnumInt(moveMovementType.Run);
    }
    return EnumInt(moveMovementType.Walk);
  }

  private func StopWalking(controller: ref<AIHumanComponent>) {
    if !IsDefined(this.m_moveCommand) {
      return;
    }
    let state: AICommandState = controller.GetCommandState(this.m_moveCommand);
    if Equals(state, AICommandState.Enqueued) || Equals(state, AICommandState.Executing) {
      controller.CancelCommand(this.m_moveCommand);
    }
    this.m_moveCommand = null;
    this.m_moveKind = -1;
  }
}

// The game works out a character's collision again whenever its posture changes, and after
// a fall it switches the collision on whatever was asked before. A character that stands in
// for a player stays without it.
@wrapMethod(NPCPuppet)
public final func UpdateCollisionState(opt onRagdollDisabled: Bool) {
  wrappedMethod(onRagdollDisabled);
  if this.cybercrossRemoteId != 0u && this.cybercrossNoCollider && !this.IsDead() {
    let controller: ref<AIHumanComponent> = this.GetAIControllerComponent();
    if IsDefined(controller) {
      controller.DisableCollider();
    }
  }
}
