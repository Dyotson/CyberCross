module CyberCross

// Reads the local player and hands the result to the core. Fields the core already holds
// with the same value are not sent again, because each push is a native call.
public class LocalPlayerSampler extends IScriptable {
  // Marks a cache slot as never pushed. No real value of any pushed field equals it.
  private let m_unsetU32: Uint32;
  private let m_unsetF32: Float;

  private let m_settings: CyberCrossSettings;
  private let m_f32: array<Float>;
  private let m_u32: array<Uint32>;

  private let m_hasLast: Bool;
  private let m_lastPos: Vector4;
  private let m_lastSpeed: Float;
  private let m_slowTimer: Float;
  private let m_resyncTimer: Float;

  // Fields refreshed at the slow rate.
  private let m_weaponDrawn: Bool;
  private let m_weaponId: Uint64;
  private let m_inMenu: Bool;
  private let m_healthPercent: Uint32;
  private let m_vehicleHealth: Uint32;

  // The vehicle the player sits in, and what is derived from it once per mounting.
  private let m_vehicle: wref<VehicleObject>;
  private let m_vehicleId: EntityID;
  private let m_seatSlot: CName;
  private let m_seatIndex: Uint32;
  private let m_vehicleRecord: TweakDBID;
  private let m_vehicleRecordPushed: Bool;
  private let m_lastVehicleRotation: Quaternion;
  private let m_hasVehicleRotation: Bool;

  // What the last sample produced, for other modules.
  private let m_position: Vector4;
  private let m_yaw: Float;
  private let m_flags: Uint32;

  public func Init(settings: CyberCrossSettings) {
    this.m_settings = settings;
    this.m_unsetU32 = 4294967295u;
    this.m_unsetF32 = -1000000000.0;
    ArrayResize(this.m_f32, 128);
    ArrayResize(this.m_u32, 128);
    this.Reset();
  }

  // Forgets everything pushed to the core and every per-session measurement. Call when a
  // session starts, so the core receives a full state first.
  public func Reset() {
    this.InvalidateCache();
    this.m_hasLast = false;
    this.m_lastSpeed = 0.0;
    this.m_slowTimer = 1000.0;
    this.m_resyncTimer = 0.0;
    this.m_weaponDrawn = false;
    this.m_weaponId = 0ul;
    this.m_inMenu = false;
    this.m_healthPercent = 100u;
    this.m_vehicleHealth = 100u;
    this.m_vehicle = null;
    this.m_hasVehicleRotation = false;
    this.m_seatSlot = n"None";
    this.m_seatIndex = 0u;
    this.m_flags = 0u;
  }

  public func GetPosition() -> Vector4 {
    return this.m_position;
  }

  public func GetYaw() -> Float {
    return this.m_yaw;
  }

  public func GetFlags() -> Uint32 {
    return this.m_flags;
  }

  // The TweakDB id (as the network number) of the weapon the player holds drawn, 0 when the
  // hands are empty or the weapon is holstered. Refreshed at the slow rate.
  public func GetDrawnWeapon() -> Uint64 {
    return this.m_weaponId;
  }

  // Health of the player in percent, refreshed at the slow rate.
  public func GetHealthPercent() -> Uint32 {
    return this.m_healthPercent;
  }

  // Samples the player and commits the state to the core. The caller checks that the
  // session is hosting or joined.
  public func Sample(player: ref<PlayerPuppet>, dt: Float) {
    if !IsDefined(player) || !player.IsAttached() {
      return;
    }
    let game: GameInstance = player.GetGame();
    let blackboard: ref<IBlackboard> = player.GetPlayerStateMachineBlackboard();

    this.m_resyncTimer += dt;
    if this.m_resyncTimer >= this.m_settings.resyncInterval {
      this.m_resyncTimer = 0.0;
      this.InvalidateCache();
    }
    this.m_slowTimer += dt;
    let slowTick: Bool = this.m_slowTimer >= this.m_settings.slowSampleInterval;
    if slowTick {
      this.m_slowTimer = 0.0;
      this.SampleSlow(player, game);
    }

    let position: Vector4 = player.GetWorldPosition();
    let teleported: Bool = false;
    if this.m_hasLast {
      // What the last known speed covers in this frame is travel, not a jump: a fast car in
      // a long frame moves further than `teleportJump`.
      let travel: Float = this.m_lastSpeed * dt * 2.0;
      teleported = Vector4.Distance(position, this.m_lastPos) > this.m_settings.teleportJump + travel;
    }
    if teleported {
      this.m_hasVehicleRotation = false;
    }

    let mounted: Bool = false;
    let driving: Bool = false;
    if IsDefined(blackboard) {
      let defs: ref<AllBlackboardDefinitions> = GetAllBlackboardDefs();
      mounted = blackboard.GetBool(defs.PlayerStateMachine.MountedToVehicle);
      driving = blackboard.GetBool(defs.PlayerStateMachine.MountedToVehicleInDriverSeat);
    }
    this.UpdateVehicle(player, game, mounted);

    let velocity: Vector4 = this.ReadVelocity(player, position, dt, teleported, mounted);
    let horizontalSpeed: Float = Vector4.Length2D(velocity);
    this.m_lastSpeed = Vector4.Length(velocity);

    let flags: Uint32 = 0u;
    let move: Uint32 = CC_MOVE_IDLE();
    if IsDefined(blackboard) {
      flags = this.ReadStateFlags(blackboard, mounted, driving);
      move = this.ReadMove(blackboard, flags, horizontalSpeed);
    }
    if this.m_weaponDrawn {
      flags |= CC_PF_WEAPON_DRAWN();
    }
    if this.m_inMenu {
      flags |= CC_PF_IN_MENU();
    }
    // The core latches this bit until a state carrying it has gone out.
    if teleported {
      flags |= CC_PF_TELEPORTED();
    }

    let orientation: EulerAngles = Quaternion.ToEulerAngles(player.GetWorldOrientation());
    let yaw: Float = orientation.Yaw;
    let pitch: Float = this.ReadPitch(player);

    this.PushF32(CC_F_POS_X(), position.X);
    this.PushF32(CC_F_POS_Y(), position.Y);
    this.PushF32(CC_F_POS_Z(), position.Z);
    this.PushF32(CC_F_VEL_X(), velocity.X);
    this.PushF32(CC_F_VEL_Y(), velocity.Y);
    this.PushF32(CC_F_VEL_Z(), velocity.Z);
    this.PushF32(CC_F_YAW(), CCWrapDegrees(yaw));
    this.PushF32(CC_F_PITCH(), ClampF(pitch, -90.0, 90.0));
    this.PushU32(CC_F_FLAGS(), flags);
    this.PushU32(CC_F_HEALTH(), this.m_healthPercent);
    this.PushU32(CC_F_MOVE(), move);
    if mounted && IsDefined(this.m_vehicle) {
      this.PushU32(CC_F_SEAT(), this.m_seatIndex);
    } else {
      this.PushU32(CC_F_SEAT(), CC_SEAT_NONE());
    }
    if driving && mounted && IsDefined(this.m_vehicle) {
      this.PushVehicle(dt);
    }

    this.m_lastPos = position;
    this.m_hasLast = true;
    this.m_position = position;
    this.m_yaw = yaw;
    this.m_flags = flags;
  }

  // Fields that change slowly or cost several native calls to read.
  private func SampleSlow(player: ref<PlayerPuppet>, game: GameInstance) {
    this.m_weaponId = CCDrawnWeaponId(player);
    this.m_weaponDrawn = this.m_weaponId != 0ul;

    let uiBlackboard: ref<IBlackboard> = GameInstance.GetBlackboardSystem(game).Get(GetAllBlackboardDefs().UI_System);
    this.m_inMenu = IsDefined(uiBlackboard) && uiBlackboard.GetBool(GetAllBlackboardDefs().UI_System.IsInMenu);

    let pools: ref<StatPoolsSystem> = GameInstance.GetStatPoolsSystem(game);
    if IsDefined(pools) {
      this.m_healthPercent = CCPercentToU32(pools.GetStatPoolValue(Cast<StatsObjectID>(player.GetEntityID()), gamedataStatPoolType.Health, true));
      if IsDefined(this.m_vehicle) {
        this.m_vehicleHealth = CCPercentToU32(pools.GetStatPoolValue(Cast<StatsObjectID>(this.m_vehicle.GetEntityID()), gamedataStatPoolType.Health, true));
      }
    }
  }

  // Velocity from the engine, falling back to the change of position when the engine reports
  // nothing although the player moved (it does so while mounted and in some scripted moves).
  private func ReadVelocity(player: ref<PlayerPuppet>, position: Vector4, dt: Float, teleported: Bool, mounted: Bool) -> Vector4 {
    let zero: Vector4;
    if teleported {
      return zero;
    }
    if mounted && IsDefined(this.m_vehicle) {
      return this.m_vehicle.GetLinearVelocity();
    }
    let velocity: Vector4 = player.GetVelocity();
    if this.m_hasLast && dt > 0.0001 && Vector4.Length(velocity) < 0.01 {
      let delta: Vector4 = (position - this.m_lastPos) / dt;
      if Vector4.Length(delta) > 0.25 {
        return delta;
      }
    }
    return velocity;
  }

  // Aim pitch lives on the first-person camera; the player body itself never pitches.
  private func ReadPitch(player: ref<PlayerPuppet>) -> Float {
    let camera: ref<FPPCameraComponent> = player.GetFPPCameraComponent();
    if !IsDefined(camera) {
      return 0.0;
    }
    let angles: EulerAngles = Quaternion.ToEulerAngles(camera.GetLocalOrientation());
    return angles.Pitch;
  }

  // The CC_PF_* bits that come straight from the state machine blackboard.
  private func ReadStateFlags(blackboard: ref<IBlackboard>, mounted: Bool, driving: Bool) -> Uint32 {
    let defs: ref<AllBlackboardDefinitions> = GetAllBlackboardDefs();
    let locomotion: Int32 = blackboard.GetInt(defs.PlayerStateMachine.Locomotion);
    let detailed: Int32 = blackboard.GetInt(defs.PlayerStateMachine.LocomotionDetailed);
    let flags: Uint32 = 0u;

    if mounted {
      flags |= CC_PF_IN_VEHICLE();
    }
    if driving {
      flags |= CC_PF_DRIVING();
    }
    if locomotion == EnumInt(gamePSMLocomotionStates.Crouch)
        || locomotion == EnumInt(gamePSMLocomotionStates.CrouchSprint)
        || detailed == EnumInt(gamePSMDetailedLocomotionStates.Crouch)
        || detailed == EnumInt(gamePSMDetailedLocomotionStates.CrouchSprint) {
      flags |= CC_PF_CROUCHING();
    }
    if locomotion == EnumInt(gamePSMLocomotionStates.Sprint)
        || locomotion == EnumInt(gamePSMLocomotionStates.CrouchSprint)
        || detailed == EnumInt(gamePSMDetailedLocomotionStates.Sprint) {
      flags |= CC_PF_SPRINTING();
    }
    if blackboard.GetInt(defs.PlayerStateMachine.UpperBody) == EnumInt(gamePSMUpperBodyStates.Aim) {
      flags |= CC_PF_AIMING();
    }
    if this.IsInAir(detailed) {
      flags |= CC_PF_IN_AIR();
    }
    // Any swimming state counts, the same test the game's own PlayerPuppet.IsSwimming uses.
    if blackboard.GetInt(defs.PlayerStateMachine.Swimming) != EnumInt(gamePSMSwimming.Default) {
      flags |= CC_PF_SWIMMING();
    }
    let vitals: Int32 = blackboard.GetInt(defs.PlayerStateMachine.Vitals);
    if vitals == EnumInt(gamePSMVitals.Dead) {
      flags |= CC_PF_DEAD();
    }
    // The game has no downed state; the short wait for the Second Heart revive is the
    // nearest thing to one.
    if vitals == EnumInt(gamePSMVitals.Resurrecting) {
      flags |= CC_PF_DOWNED();
    }
    if blackboard.GetInt(defs.PlayerStateMachine.Combat) == EnumInt(gamePSMCombat.InCombat) {
      flags |= CC_PF_IN_COMBAT();
    }
    // Scene tiers 3 to 5 take control from the player (dialogue, cutscenes).
    let tier: Int32 = blackboard.GetInt(defs.PlayerStateMachine.HighLevel);
    if tier >= EnumInt(gamePSMHighLevel.SceneTier3) && tier <= EnumInt(gamePSMHighLevel.SceneTier5) {
      flags |= CC_PF_IN_SCENE();
    }
    return flags;
  }

  private func IsInAir(detailed: Int32) -> Bool {
    return detailed == EnumInt(gamePSMDetailedLocomotionStates.Fall)
      || detailed == EnumInt(gamePSMDetailedLocomotionStates.AirThrusters)
      || detailed == EnumInt(gamePSMDetailedLocomotionStates.AirHover)
      || detailed == EnumInt(gamePSMDetailedLocomotionStates.SuperheroFall)
      || detailed == EnumInt(gamePSMDetailedLocomotionStates.Jump)
      || detailed == EnumInt(gamePSMDetailedLocomotionStates.DoubleJump)
      || detailed == EnumInt(gamePSMDetailedLocomotionStates.ChargeJump)
      || detailed == EnumInt(gamePSMDetailedLocomotionStates.HoverJump)
      || detailed == EnumInt(gamePSMDetailedLocomotionStates.DodgeAir);
  }

  // The CC_MOVE_* value. Posture states win over speed; speed decides between walking,
  // jogging and sprinting on foot.
  private func ReadMove(blackboard: ref<IBlackboard>, flags: Uint32, horizontalSpeed: Float) -> Uint32 {
    let detailed: Int32 = blackboard.GetInt(GetAllBlackboardDefs().PlayerStateMachine.LocomotionDetailed);
    if (flags & CC_PF_IN_VEHICLE()) != 0u || (flags & CC_PF_DEAD()) != 0u {
      return CC_MOVE_IDLE();
    }
    if detailed == EnumInt(gamePSMDetailedLocomotionStates.Fall)
        || detailed == EnumInt(gamePSMDetailedLocomotionStates.SuperheroFall) {
      return CC_MOVE_FALL();
    }
    if detailed == EnumInt(gamePSMDetailedLocomotionStates.Slide)
        || detailed == EnumInt(gamePSMDetailedLocomotionStates.SlideFall) {
      return CC_MOVE_SLIDE();
    }
    if detailed == EnumInt(gamePSMDetailedLocomotionStates.Climb)
        || detailed == EnumInt(gamePSMDetailedLocomotionStates.Vault)
        || detailed == EnumInt(gamePSMDetailedLocomotionStates.Ladder)
        || detailed == EnumInt(gamePSMDetailedLocomotionStates.LadderSprint)
        || detailed == EnumInt(gamePSMDetailedLocomotionStates.LadderSlide)
        || detailed == EnumInt(gamePSMDetailedLocomotionStates.LadderJump) {
      return CC_MOVE_CLIMB();
    }
    if horizontalSpeed < this.m_settings.idleSpeed {
      return CC_MOVE_IDLE();
    }
    if (flags & CC_PF_CROUCHING()) != 0u {
      return CC_MOVE_CROUCH_WALK();
    }
    if (flags & CC_PF_SPRINTING()) != 0u || horizontalSpeed > this.m_settings.jogSpeedMax {
      return CC_MOVE_SPRINT();
    }
    if horizontalSpeed > this.m_settings.walkSpeedMax {
      return CC_MOVE_JOG();
    }
    return CC_MOVE_WALK();
  }

  // Keeps the mounted vehicle and the values derived from it current.
  private func UpdateVehicle(player: ref<PlayerPuppet>, game: GameInstance, mounted: Bool) {
    if !mounted {
      this.m_vehicle = null;
      this.m_hasVehicleRotation = false;
      return;
    }
    if !IsDefined(this.m_vehicle) {
      let found: wref<VehicleObject>;
      if !VehicleComponent.GetVehicle(game, player, found) || !IsDefined(found) {
        return;
      }
      this.m_vehicle = found;
    }
    let vehicleId: EntityID = this.m_vehicle.GetEntityID();
    let slot: CName = n"None";
    VehicleComponent.GetMountedSlotName(game, player, slot);
    if this.m_vehicleId != vehicleId || NotEquals(slot, this.m_seatSlot) {
      this.m_vehicleId = vehicleId;
      this.m_seatSlot = slot;
      this.m_seatIndex = this.FindSeatIndex(game, slot);
      this.m_vehicleRecord = this.m_vehicle.GetRecordID();
      this.m_vehicleRecordPushed = false;
      this.m_hasVehicleRotation = false;
    }
  }

  // Position of the seat in the vehicle record's seat list, which is the same on every
  // machine that has the vehicle.
  private func FindSeatIndex(game: GameInstance, slot: CName) -> Uint32 {
    let seats: array<wref<VehicleSeat_Record>>;
    if !VehicleComponent.GetSeats(game, this.m_vehicle, seats) {
      return 0u;
    }
    let i: Int32 = 0;
    while i < ArraySize(seats) {
      if Equals(seats[i].SeatName(), slot) {
        return Cast<Uint32>(i);
      }
      i += 1;
    }
    return 0u;
  }

  // The driven vehicle's transform and motion.
  private func PushVehicle(dt: Float) {
    let position: Vector4 = this.m_vehicle.GetWorldPosition();
    let rotation: Quaternion = this.m_vehicle.GetWorldOrientation();
    let velocity: Vector4 = this.m_vehicle.GetLinearVelocity();
    let angular: Vector4;
    if this.m_hasVehicleRotation {
      angular = CCAngularVelocity(rotation, this.m_lastVehicleRotation, dt);
    }
    this.m_lastVehicleRotation = rotation;
    this.m_hasVehicleRotation = true;

    if !this.m_vehicleRecordPushed {
      CC_LocalU64(CC_F_VEH_RECORD(), TDBID.ToNumber(this.m_vehicleRecord));
      this.m_vehicleRecordPushed = true;
    }
    this.PushF32(CC_F_VEH_POS_X(), position.X);
    this.PushF32(CC_F_VEH_POS_Y(), position.Y);
    this.PushF32(CC_F_VEH_POS_Z(), position.Z);
    this.PushF32(CC_F_VEH_ROT_I(), rotation.i);
    this.PushF32(CC_F_VEH_ROT_J(), rotation.j);
    this.PushF32(CC_F_VEH_ROT_K(), rotation.k);
    this.PushF32(CC_F_VEH_ROT_R(), rotation.r);
    this.PushF32(CC_F_VEH_VEL_X(), velocity.X);
    this.PushF32(CC_F_VEH_VEL_Y(), velocity.Y);
    this.PushF32(CC_F_VEH_VEL_Z(), velocity.Z);
    this.PushF32(CC_F_VEH_ANG_X(), angular.X);
    this.PushF32(CC_F_VEH_ANG_Y(), angular.Y);
    this.PushF32(CC_F_VEH_ANG_Z(), angular.Z);
    this.PushU32(CC_F_VEH_FLAGS(), 0u);
    this.PushU32(CC_F_VEH_HEALTH(), this.m_vehicleHealth);
  }

  private func InvalidateCache() {
    this.m_vehicleRecordPushed = false;
    let i: Int32 = 0;
    while i < ArraySize(this.m_f32) {
      this.m_f32[i] = this.m_unsetF32;
      this.m_u32[i] = this.m_unsetU32;
      i += 1;
    }
  }

  private func PushF32(field: Uint32, value: Float) {
    let index: Int32 = Cast<Int32>(field);
    if index < 0 || index >= ArraySize(this.m_f32) || this.m_f32[index] == value {
      return;
    }
    this.m_f32[index] = value;
    CC_LocalF32(field, value);
  }

  private func PushU32(field: Uint32, value: Uint32) {
    let index: Int32 = Cast<Int32>(field);
    if index < 0 || index >= ArraySize(this.m_u32) || this.m_u32[index] == value {
      return;
    }
    this.m_u32[index] = value;
    CC_LocalU32(field, value);
  }
}
