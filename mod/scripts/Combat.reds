module CyberCross

import CyberCross.Remote.*

// The TweakDB id, as the network number, of the weapon the player holds drawn. Zero for empty
// hands, fists and a holstered weapon.
//
// A holstered weapon stays in the right-hand attachment slot, so the slot alone cannot tell;
// the equipment state machine's blackboard value does: 0 equipped, 1 unequipping, 2 unequipped
// (vanilla EquippedEvents, UnequipCycleEvents and UnequippedEvents).
public func CCDrawnWeaponId(player: ref<PlayerPuppet>) -> Uint64 {
  if !IsDefined(player) {
    return 0ul;
  }
  let weapon: ref<WeaponObject> = GameObject.GetActiveWeapon(player);
  if !IsDefined(weapon) || WeaponObject.IsFists(weapon.GetItemID()) {
    return 0ul;
  }
  let blackboard: ref<IBlackboard> = player.GetPlayerStateMachineBlackboard();
  if IsDefined(blackboard) && blackboard.GetInt(GetAllBlackboardDefs().PlayerStateMachine.EquipmentRight) != 0 {
    return 0ul;
  }
  return TDBID.ToNumber(ItemID.GetTDBID(weapon.GetItemID()));
}

public func CCClampPercent(value: Uint32) -> Uint32 {
  return value > 100u ? 100u : value;
}

// Damage this player dealt to another player's character, collected over a frame so a
// shotgun blast is one message.
public class CCOutgoingHit extends IScriptable {
  public let target: Uint32;
  public let damage: Float;
  public let flags: Uint32;
}

// A hit built for the local player from another player's damage, waiting for its turn in the
// game's damage pipeline.
public class CCIncomingHit extends IScriptable {
  public let attack: ref<AttackData>;
  public let damage: Float;
}

// What the module knows about one remote player's weapon and health, and what has been
// applied to their current puppet.
public class CCPeerCombat extends IScriptable {
  public let id: Uint32;
  public let weapon: Uint64;
  public let healthPercent: Uint32;
  public let healthState: Uint32;
  // Whether the player has said these themselves in this session. What they said stands;
  // the core's copy is only for a player who was there before this one joined.
  public let weaponKnown: Bool;
  public let healthKnown: Bool;

  // The puppet the applied values belong to; everything is applied again for a new one.
  public let puppetId: EntityID;
  public let hasPuppet: Bool;
  public let weaponApplied: Bool;
  public let appliedWeapon: Uint64;
  public let healthApplied: Bool;
  public let appliedPercent: Uint32;
  public let deathShown: Bool;
  public let deathTries: Int32;
  // Whether the player's weapon safety is off for this puppet (friendly fire).
  public let exposed: Bool;
  public let attitudeApplied: Bool;
}

// Weapons and combat between players: the weapon in hand, shots, damage and health, in both
// directions. Everything about another player's character is cosmetic or relayed: their
// character cannot be hurt by this game, and what hurts this player arrives as a number.
public class CyberCrossCombat extends IScriptable {
  private let m_settings: CyberCrossSettings;
  private let m_active: Bool;
  private let m_now: Float;

  private let m_weaponSent: Bool;
  private let m_lastWeapon: Uint64;
  private let m_weaponRetryAt: Float;
  private let m_healthSent: Bool;
  private let m_lastPercent: Uint32;
  private let m_lastState: Uint32;
  private let m_lastHealthAt: Float;
  private let m_healthRetryAt: Float;
  private let m_lastFireAt: Float;
  private let m_lastShotLogAt: Float;

  private let m_outHits: array<ref<CCOutgoingHit>>;
  private let m_lastSendFailure: Int32;
  private let m_inHits: array<ref<CCIncomingHit>>;
  private let m_peers: array<ref<CCPeerCombat>>;

  public func Init(settings: CyberCrossSettings) {
    this.m_settings = settings;
  }

  public func OnSessionStart(system: ref<CyberCrossSystem>) {
    this.m_active = true;
    this.m_now = 0.0;
    this.m_weaponSent = false;
    this.m_weaponRetryAt = 0.0;
    this.m_healthSent = false;
    this.m_healthRetryAt = 0.0;
    this.m_lastHealthAt = -1000.0;
    this.m_lastFireAt = -1000.0;
    this.m_lastShotLogAt = -1000.0;
    this.m_lastSendFailure = 0;
    this.ClearQueues();
  }

  public func OnSessionEnd(system: ref<CyberCrossSystem>) {
    this.m_active = false;
    this.ClearQueues();
  }

  public func OnFrame(system: ref<CyberCrossSystem>, player: ref<PlayerPuppet>, dt: Float) {
    this.m_now += dt;
    this.SendWeapon(system);
    this.SendHealth(system);
    this.FlushHits();
    this.ApplyRemote(system);
  }

  public func OnEvent(system: ref<CyberCrossSystem>, ev: ref<CCEvent>) {
    switch ev.type {
      case CC_EV_EQUIP():
        if ev.U32(1) == CC_EQUIP_SLOT_WEAPON() {
          let holder: ref<CCPeerCombat> = this.PeerFor(ev.U32(0));
          holder.weapon = ev.U64(0);
          holder.weaponKnown = true;
        }
        break;
      case CC_EV_HEALTH():
        let peer: ref<CCPeerCombat> = this.PeerFor(ev.U32(0));
        peer.healthPercent = CCClampPercent(ev.U32(1));
        peer.healthState = ev.U32(2);
        peer.healthKnown = true;
        break;
      case CC_EV_FIRE():
        this.ShowShot(system, ev);
        break;
      case CC_EV_HIT():
        this.ApplyIncomingHit(system, ev);
        break;
      case CC_EV_PEER_LEFT():
        this.ForgetPeer(ev.U32(0));
        break;
      default:
        break;
    }
  }

  private func SendWeapon(system: ref<CyberCrossSystem>) {
    if !this.m_settings.syncWeapon || this.m_now < this.m_weaponRetryAt {
      return;
    }
    let weapon: Uint64 = system.GetSampler().GetDrawnWeapon();
    if this.m_weaponSent && weapon == this.m_lastWeapon {
      return;
    }
    CC_SendBegin(CC_OUT_EQUIP());
    CC_SendU32(0u, CC_EQUIP_SLOT_WEAPON());
    CC_SendU64(0u, weapon);
    let result: Int32 = CC_SendCommit();
    if result == CC_OK() {
      this.m_weaponSent = true;
      this.m_lastWeapon = weapon;
      CCLog(CC_LOG_INFO(), s"combat: weapon in hand sent: \(weapon)");
    } else {
      this.m_weaponRetryAt = this.m_now + 1.0;
      this.ReportSendFailure("the weapon in hand", result);
    }
  }

  private func SendHealth(system: ref<CyberCrossSystem>) {
    if !this.m_settings.syncHealth || this.m_now < this.m_healthRetryAt {
      return;
    }
    let sampler: ref<LocalPlayerSampler> = system.GetSampler();
    let flags: Uint32 = sampler.GetFlags();
    let state: Uint32 = CC_HEALTH_ALIVE();
    if (flags & CC_PF_DEAD()) != 0u {
      state = CC_HEALTH_DEAD();
    } else if (flags & CC_PF_DOWNED()) != 0u {
      state = CC_HEALTH_DOWNED();
    }
    // The health is read a little less often than the state, so a death could still carry
    // the last value before it.
    let percent: Uint32 = state == CC_HEALTH_DEAD() ? 0u : sampler.GetHealthPercent();
    let changedState: Bool = !this.m_healthSent || state != this.m_lastState;
    if !changedState {
      let difference: Uint32 = percent > this.m_lastPercent ? percent - this.m_lastPercent : this.m_lastPercent - percent;
      if difference < this.m_settings.healthStep || this.m_now - this.m_lastHealthAt < this.m_settings.healthMinInterval {
        return;
      }
    }
    CC_SendBegin(CC_OUT_HEALTH());
    CC_SendU32(0u, percent);
    CC_SendU32(1u, state);
    let result: Int32 = CC_SendCommit();
    if result == CC_OK() {
      this.m_healthSent = true;
      this.m_lastPercent = percent;
      this.m_lastState = state;
      this.m_lastHealthAt = this.m_now;
      if changedState {
        CCLog(CC_LOG_INFO(), s"combat: health state sent: \(state) at \(percent) percent");
      }
    } else {
      this.m_healthRetryAt = this.m_now + 1.0;
      this.ReportSendFailure("the health", result);
    }
  }

  // A message the core did not take is tried again; the log says why, once per reason, so a
  // lasting failure is visible without filling the log.
  private func ReportSendFailure(what: String, result: Int32) {
    if result == this.m_lastSendFailure {
      return;
    }
    this.m_lastSendFailure = result;
    CCLog(CC_LOG_WARN(), s"combat: \(what) was not sent: \(CC_ErrorText(result))");
  }

  // Called by the hook on the player's shoot state, once per shot.
  public func OnLocalShot(player: ref<PlayerPuppet>, weapon: ref<WeaponObject>) {
    if !this.m_active || !this.m_settings.syncShots || !IsDefined(player) || !IsDefined(weapon) {
      return;
    }
    if this.m_now - this.m_lastFireAt < this.m_settings.fireMinInterval {
      return;
    }
    let game: GameInstance = player.GetGame();
    let origin: Vector4 = weapon.GetWorldPosition();
    let target: Vector4 = GameInstance.GetTargetingSystem(game).GetLookAtPosition(player, true, true);
    if Vector4.IsZero(target) {
      // Nothing in sight: aim along the crosshair, far enough to look like a miss into the distance.
      let position: Vector4;
      let forward: Vector4;
      GameInstance.GetTargetingSystem(game).GetDefaultCrosshairData(player, position, forward);
      target = position + forward * this.m_settings.maxShotRange;
    }
    this.m_lastFireAt = this.m_now;
    CC_SendBegin(CC_OUT_FIRE());
    CC_SendU32(0u, 0u);
    CC_SendU64(0u, TDBID.ToNumber(ItemID.GetTDBID(weapon.GetItemID())));
    CC_SendF32(0u, origin.X);
    CC_SendF32(1u, origin.Y);
    CC_SendF32(2u, origin.Z);
    CC_SendF32(3u, target.X);
    CC_SendF32(4u, target.Y);
    CC_SendF32(5u, target.Z);
    CC_SendCommit();
    if this.m_now - this.m_lastShotLogAt >= 1.0 {
      this.m_lastShotLogAt = this.m_now;
      CCLog(CC_LOG_DEBUG(), "combat: shot sent");
    }
  }

  // Called by the damage hook when the player's attack landed on another player's character.
  public func QueueOutgoingHit(targetId: Uint32, damage: Float, flags: Uint32) {
    if !this.m_active || targetId == 0u || !(damage > 0.0) {
      return;
    }
    let i: Int32 = 0;
    while i < ArraySize(this.m_outHits) {
      let hit: ref<CCOutgoingHit> = this.m_outHits[i];
      if hit.target == targetId {
        hit.damage += damage;
        hit.flags |= flags;
        return;
      }
      i += 1;
    }
    let fresh: ref<CCOutgoingHit> = new CCOutgoingHit();
    fresh.target = targetId;
    fresh.damage = damage;
    fresh.flags = flags;
    ArrayPush(this.m_outHits, fresh);
  }

  private func FlushHits() {
    let i: Int32 = 0;
    while i < ArraySize(this.m_outHits) {
      let hit: ref<CCOutgoingHit> = this.m_outHits[i];
      CC_SendBegin(CC_OUT_HIT());
      CC_SendU32(0u, hit.target);
      CC_SendU32(1u, hit.flags);
      CC_SendF32(0u, MinF(hit.damage, this.m_settings.maxHitDamage));
      CC_SendCommit();
      CCLog(CC_LOG_INFO(), s"combat: hit on player \(hit.target) sent, damage \(hit.damage)");
      i += 1;
    }
    ArrayClear(this.m_outHits);
  }

  // Brings every ready puppet in line with what the core knows about its player. The values
  // are read from the core once for each new puppet; the events keep them current after that.
  private func ApplyRemote(system: ref<CyberCrossSystem>) {
    let remote: ref<RemotePlayerManager> = system.GetRemotePlayers();
    let i: Int32 = 0;
    while i < remote.PlayerCount() {
      let other: ref<RemotePlayer> = remote.PlayerAt(i);
      i += 1;
      if IsDefined(other) && other.IsPuppetReady() {
        this.ApplyToPuppet(system, other);
      }
    }
  }

  private func ApplyToPuppet(system: ref<CyberCrossSystem>, other: ref<RemotePlayer>) {
    let puppet: ref<ScriptedPuppet> = other.GetPuppet();
    if !IsDefined(puppet) {
      return;
    }
    let peer: ref<CCPeerCombat> = this.PeerFor(other.id);
    if !peer.hasPuppet || peer.puppetId != puppet.GetEntityID() {
      this.AdoptPuppet(peer, puppet);
    }
    if this.m_settings.syncWeapon && (!peer.weaponApplied || peer.weapon != peer.appliedWeapon) {
      this.ApplyWeapon(puppet, peer);
    }
    // The player will not point a weapon at a friend: the gun is raised and its shots go
    // nowhere. That suits a session without friendly fire, so the stand-in is made a friend
    // of the player then. With friendly fire it is made neutral, and it also gets the
    // game's own status effect for targets exempt from that rule.
    let exposed: Bool = this.m_settings.syncDamage && (system.GetSessionFlags() & CC_SET_FRIENDLY_FIRE()) != 0u;
    if !peer.attitudeApplied || !Equals(exposed, peer.exposed) {
      this.ApplyExposure(system, puppet, exposed);
      peer.attitudeApplied = true;
      peer.exposed = exposed;
      CCLog(CC_LOG_DEBUG(), s"combat: the player's weapon safety toward player \(peer.id) is \(exposed ? "off" : "on")");
    }
    if this.m_settings.syncHealth {
      this.ApplyHealth(system, other, puppet, peer);
    }
  }

  // Makes a stand-in a friend of the local player, or a target the player may aim at.
  private func ApplyExposure(system: ref<CyberCrossSystem>, puppet: ref<ScriptedPuppet>, exposed: Bool) {
    let game: GameInstance = system.GetGame();
    let player: ref<GameObject> = GameInstance.GetPlayerSystem(game).GetLocalPlayerControlledGameObject();
    let own: ref<AttitudeAgent> = puppet.GetAttitudeAgent();
    if IsDefined(player) && IsDefined(own) && IsDefined(player.GetAttitudeAgent()) {
      let attitude: EAIAttitude = exposed ? EAIAttitude.AIA_Neutral : EAIAttitude.AIA_Friendly;
      own.SetAttitudeTowards(player.GetAttitudeAgent(), attitude);
      player.GetAttitudeAgent().SetAttitudeTowards(own, attitude);
    }
    let effect: TweakDBID = t"BaseStatusEffect.IgnoreWeaponSafe";
    let effects: ref<StatusEffectSystem> = GameInstance.GetStatusEffectSystem(game);
    if IsDefined(effects) {
      if exposed {
        effects.ApplyStatusEffect(puppet.GetEntityID(), effect);
      } else {
        effects.RemoveStatusEffect(puppet.GetEntityID(), effect);
      }
    }
  }

  // A new puppet starts from the core's latest values for its player.
  private func AdoptPuppet(peer: ref<CCPeerCombat>, puppet: ref<ScriptedPuppet>) {
    peer.puppetId = puppet.GetEntityID();
    peer.hasPuppet = true;
    peer.weaponApplied = false;
    peer.healthApplied = false;
    peer.deathShown = false;
    peer.deathTries = 0;
    peer.exposed = false;
    peer.attitudeApplied = false;
    // The core's copy can be a moment behind what the player just said: a character made
    // right after its player came back to life took the health of the death from it and
    // showed it until the next change (seen between a Mac and a Linux game).
    if CC_RemoteSelect(peer.id) {
      if !peer.weaponKnown {
        peer.weapon = CC_RemoteU64(CC_F_WEAPON());
      }
      if !peer.healthKnown {
        peer.healthPercent = CCClampPercent(CC_RemoteU32(CC_F_HEALTH()));
        peer.healthState = CC_RemoteU32(CC_F_HEALTH_STATE());
      }
    }
  }

  // Puts the player's weapon into the puppet's right hand, or empties the hand. Only weapon
  // records are accepted, so a peer cannot dress a character in anything else.
  private func ApplyWeapon(puppet: ref<ScriptedPuppet>, peer: ref<CCPeerCombat>) {
    peer.weaponApplied = true;
    peer.appliedWeapon = peer.weapon;
    let transactions: ref<TransactionSystem> = GameInstance.GetTransactionSystem(puppet.GetGame());
    if !IsDefined(transactions) {
      return;
    }
    let slot: TweakDBID = t"AttachmentSlots.WeaponRight";
    if peer.weapon == 0ul {
      if !transactions.IsSlotEmpty(puppet, slot) {
        transactions.RemoveItemFromSlot(puppet, slot, true);
      }
      return;
    }
    let record: TweakDBID = CC_ToTDBID(peer.weapon);
    if !IsDefined(TweakDBInterface.GetWeaponItemRecord(record)) {
      CCLog(CC_LOG_WARN(), s"player \(peer.id) holds a weapon this game does not have");
      if !transactions.IsSlotEmpty(puppet, slot) {
        transactions.RemoveItemFromSlot(puppet, slot, true);
      }
      return;
    }
    let item: ItemID = ItemID.FromTDBID(record);
    if !transactions.HasItem(puppet, item) {
      transactions.GiveItem(puppet, item, 1);
    }
    transactions.AddItemToSlot(puppet, slot, item);
    CCLog(CC_LOG_INFO(), s"combat: gave player \(peer.id) the weapon \(peer.weapon)");
  }

  // Mirrors the player's health on the puppet's health pool, never to zero, and shows a dead
  // player as a dead body. The puppet is replaced when the player comes back to life, so the
  // next spawn starts from a clean character.
  private func ApplyHealth(system: ref<CyberCrossSystem>, other: ref<RemotePlayer>, puppet: ref<ScriptedPuppet>, peer: ref<CCPeerCombat>) {
    let dead: Bool = peer.healthState == CC_HEALTH_DEAD();
    if peer.deathShown {
      if !dead {
        peer.deathShown = false;
        system.GetRemotePlayers().Respawn(system.GetGame(), other.id);
      }
      return;
    }
    if dead {
      // Removing the god mode takes effect a little later, so killing is retried until the
      // body is dead; the limit keeps a refusal from being retried for ever.
      if puppet.IsDead() || peer.deathTries >= 120 {
        peer.deathShown = true;
        other.holdPosition = true;
      } else {
        peer.deathTries += 1;
        this.ShowDeath(system.GetGame(), puppet, peer);
      }
      return;
    }
    peer.deathTries = 0;
    if puppet.IsDead() {
      // Killed by something other than this module (a hit that ignores the god mode, a
      // script): replace the body, the player is alive.
      CCLog(CC_LOG_INFO(), s"combat: the character of player \(other.id) died on its own, replacing it");
      system.GetRemotePlayers().Respawn(system.GetGame(), other.id);
      return;
    }
    if peer.healthApplied && peer.healthPercent == peer.appliedPercent {
      return;
    }
    peer.healthApplied = true;
    peer.appliedPercent = peer.healthPercent;
    CCLog(CC_LOG_DEBUG(), s"combat: health of player \(other.id) shown as \(peer.healthPercent) percent");
    let pools: ref<StatPoolsSystem> = GameInstance.GetStatPoolsSystem(puppet.GetGame());
    if IsDefined(pools) {
      let percent: Float = MaxF(Cast<Float>(peer.healthPercent), 1.0);
      pools.RequestSettingStatPoolValue(Cast<StatsObjectID>(puppet.GetEntityID()), gamedataStatPoolType.Health, percent, null, true);
    }
  }

  // The one place the mod lets one of its characters die. The god mode comes off first; the
  // body is removed when the player is alive again, and nothing can hurt it in between.
  private func ShowDeath(game: GameInstance, puppet: ref<ScriptedPuppet>, peer: ref<CCPeerCombat>) {
    // The weapon was chosen by the other player; the body must not carry it as loot.
    let transactions: ref<TransactionSystem> = GameInstance.GetTransactionSystem(game);
    if IsDefined(transactions) && peer.appliedWeapon != 0ul {
      let item: ItemID = ItemID.FromTDBID(CC_ToTDBID(peer.appliedWeapon));
      if transactions.HasItem(puppet, item) {
        transactions.RemoveItemFromSlot(puppet, t"AttachmentSlots.WeaponRight", true);
        transactions.RemoveItem(puppet, item, 1);
      }
    }
    let godMode: ref<GodModeSystem> = GameInstance.GetGodModeSystem(game);
    if IsDefined(godMode) {
      godMode.RemoveGodMode(puppet.GetEntityID(), gameGodModeType.Immortal, n"CyberCross");
    }
    puppet.Kill(null, false, false);
    CCLog(CC_LOG_INFO(), "combat: showing a dead player");
  }

  // Makes the puppet of a remote player fire at the point the player aimed at. The shot is
  // for show: the damage hook below discards every hit that comes from one of these
  // characters.
  private func ShowShot(system: ref<CyberCrossSystem>, ev: ref<CCEvent>) {
    if !this.m_settings.syncShots {
      return;
    }
    let other: ref<RemotePlayer> = system.GetRemotePlayers().FindPlayer(ev.U32(0));
    if !IsDefined(other) || !other.IsPuppetReady() {
      return;
    }
    let puppet: ref<ScriptedPuppet> = other.GetPuppet();
    let peer: ref<CCPeerCombat> = this.PeerFor(other.id);
    if !IsDefined(puppet) || peer.deathShown {
      return;
    }
    // A shot proves the weapon is in the shooter's hands even if the equip message is late.
    let weaponId: Uint64 = ev.U64(0);
    if weaponId != 0ul && (!peer.weaponApplied || peer.appliedWeapon != weaponId) && this.m_settings.syncWeapon {
      peer.weapon = weaponId;
      peer.weaponKnown = true;
      this.ApplyWeapon(puppet, peer);
    }
    let weapon: ref<WeaponObject> = GameInstance.GetTransactionSystem(puppet.GetGame()).GetItemInSlot(puppet, t"AttachmentSlots.WeaponRight") as WeaponObject;
    if !IsDefined(weapon) || !weapon.IsAttached() {
      return;
    }
    let origin: Vector4 = CCVector(ev.F32(0), ev.F32(1), ev.F32(2), 1.0);
    let target: Vector4 = CCVector(ev.F32(3), ev.F32(4), ev.F32(5), 1.0);
    let reach: Vector4 = target - origin;
    let length: Float = Vector4.Length(reach);
    if !(length > 0.5) {
      return;
    }
    if length > this.m_settings.maxShotRange {
      target = origin + reach * (this.m_settings.maxShotRange / length);
    }
    CCFireForShow(puppet, weapon, target);
    if this.m_now - this.m_lastShotLogAt >= 1.0 {
      this.m_lastShotLogAt = this.m_now;
      CCLog(CC_LOG_DEBUG(), s"combat: showed a shot of player \(other.id)");
    }
  }

  // Another player's damage arrives as a number. It goes through the game's own damage
  // pipeline as a hit on the local player, so armour, resistances, invulnerability and death
  // all work as they do for any other damage.
  private func ApplyIncomingHit(system: ref<CyberCrossSystem>, ev: ref<CCEvent>) {
    if !this.m_settings.syncDamage || (system.GetSessionFlags() & CC_SET_FRIENDLY_FIRE()) == 0u {
      return;
    }
    let damage: Float = ev.F32(0);
    if !(damage > 0.0) {
      return;
    }
    damage = MinF(damage, this.m_settings.maxHitDamage);
    let player: ref<PlayerPuppet> = GameInstance.GetPlayerSystem(system.GetGame()).GetLocalPlayerControlledGameObject() as PlayerPuppet;
    if !IsDefined(player) || !player.IsAttached() {
      return;
    }
    // Hits that were on their way when the player died are not kept for the next life.
    if (system.GetSampler().GetFlags() & (CC_PF_DEAD() | CC_PF_DOWNED())) != 0u {
      return;
    }
    // A plain bullet. The record decides how the player reacts to the hit: the one for
    // being run over by a car, tried first, threw the player to the ground on every hit.
    let attackContext: AttackInitContext;
    attackContext.record = TweakDBInterface.GetAttackRecord(t"Attacks.Bullet_GameEffect");
    if !IsDefined(attackContext.record) {
      return;
    }
    attackContext.instigator = player;
    attackContext.source = player;
    let hit: ref<gameHitEvent> = new gameHitEvent();
    hit.attackData = new AttackData();
    hit.target = player;
    hit.hitPosition = player.GetWorldPosition();
    hit.attackData.SetAttackDefinition(IAttack.Create(attackContext));
    hit.attackData.SetSource(player);
    hit.attackData.SetInstigator(player);
    // The vanilla hits that damage the player through his own instigator carry these two flags.
    hit.attackData.AddFlag(hitFlag.FriendlyFire, n"CyberCross");
    hit.attackData.AddFlag(hitFlag.CanDamageSelf, n"CyberCross");
    if (ev.U32(1) & CC_HIT_HEADSHOT()) != 0u {
      hit.attackData.AddFlag(hitFlag.Headshot, n"CyberCross");
    }
    // The pipeline has not caught up: drop this hit. Forgetting an older one would let its
    // queued event run with the attack record's own damage instead of the relayed number.
    if ArraySize(this.m_inHits) >= 32 {
      CCLog(CC_LOG_WARN(), "combat: too many hits waiting, one dropped");
      return;
    }
    let pending: ref<CCIncomingHit> = new CCIncomingHit();
    pending.attack = hit.attackData;
    pending.damage = damage;
    ArrayPush(this.m_inHits, pending);
    GameInstance.GetDamageSystem(system.GetGame()).QueueHitEvent(hit, player);
    CCLog(CC_LOG_INFO(), s"combat: hit from player \(ev.U32(0)) queued, damage \(damage)");
  }

  // Returns the damage promised to this attack and forgets it, or a negative number when the
  // attack is not one of the relayed hits.
  public func TakeIncomingDamage(attack: ref<AttackData>) -> Float {
    let i: Int32 = 0;
    while i < ArraySize(this.m_inHits) {
      if this.m_inHits[i].attack == attack {
        let damage: Float = this.m_inHits[i].damage;
        ArrayErase(this.m_inHits, i);
        return damage;
      }
      i += 1;
    }
    return -1.0;
  }

  public func SendsDamage() -> Bool {
    return this.m_active && this.m_settings.syncDamage;
  }

  // Whether a hit on this character is a hit on its player: it must be the character that
  // stands for the player right now, and alive. A body left behind after a death, or one
  // the game has not taken away yet, carries the player's number too.
  public func StandsForLivingPlayer(system: ref<CyberCrossSystem>, victim: ref<ScriptedPuppet>) -> Bool {
    if !IsDefined(system) || !IsDefined(victim) || victim.IsDead() {
      return false;
    }
    let current: ref<ScriptedPuppet> = system.GetRemotePlayers().FindPuppet(victim.cybercrossRemoteId);
    if !IsDefined(current) || current.GetEntityID() != victim.GetEntityID() {
      return false;
    }
    let peer: ref<CCPeerCombat> = this.PeerFor(victim.cybercrossRemoteId);
    return peer.healthState == CC_HEALTH_ALIVE();
  }

  private func PeerFor(id: Uint32) -> ref<CCPeerCombat> {
    let i: Int32 = 0;
    while i < ArraySize(this.m_peers) {
      if this.m_peers[i].id == id {
        return this.m_peers[i];
      }
      i += 1;
    }
    let peer: ref<CCPeerCombat> = new CCPeerCombat();
    peer.id = id;
    ArrayPush(this.m_peers, peer);
    return peer;
  }

  private func ForgetPeer(id: Uint32) {
    let i: Int32 = 0;
    while i < ArraySize(this.m_peers) {
      if this.m_peers[i].id == id {
        ArrayErase(this.m_peers, i);
        return;
      }
      i += 1;
    }
  }

  private func ClearQueues() {
    ArrayClear(this.m_outHits);
    ArrayClear(this.m_inHits);
    ArrayClear(this.m_peers);
  }
}

// Fires the character's weapon at a point, with the weapon's own effects and a real
// projectile, from the muzzle to the point. This is the tail of the game's own AIWeapon.Fire
// without its target logic: that function falls back to firing along the weapon's forward
// axis unless the character's target tracker holds a threat, and these characters must not
// have one.
public func CCFireForShow(puppet: ref<ScriptedPuppet>, weapon: ref<WeaponObject>, target: Vector4) {
  let stats: ref<StatsSystem> = GameInstance.GetStatsSystem(puppet.GetGame());
  if !IsDefined(stats) {
    return;
  }
  // Without an explicit ranged attack the game dereferences a null attack package on a
  // weapon that no behaviour has used yet.
  let record: ref<WeaponItem_Record> = TweakDBInterface.GetWeaponItemRecord(ItemID.GetTDBID(weapon.GetItemID()));
  if !IsDefined(record) || !IsDefined(record.RangedAttacks()) || !IsDefined(record.RangedAttacks().DefaultFire()) {
    return;
  }
  AIWeapon.SetAttackBasedOnTimeDilation(puppet, weapon, record.RangedAttacks().DefaultFire().GetID());

  let weaponStats: StatsObjectID = Cast<StatsObjectID>(weapon.GetEntityID());
  let ammoPerShot: Int32 = Max(Cast<Int32>(stats.GetStatValue(weaponStats, gamedataStatType.NumShotsToFire)), 1);
  let projectiles: Int32 = Max(Cast<Int32>(stats.GetStatValue(weaponStats, gamedataStatType.ProjectilesPerShot)), 1);
  let params: gameprojectileWeaponParams;
  params.shootingOffset = stats.GetStatValue(weaponStats, gamedataStatType.ShootingOffsetAI);

  let worldTarget: WorldPosition;
  WorldPosition.SetVector4(worldTarget, target);
  let provider: ref<IPositionProvider> = IPositionProvider.CreateStaticPositionProvider(worldTarget);
  provider.SetWorldOffset(CCVector(0.0, 0.0, 0.0, 0.0));
  weapon.AI_ShootAt(provider, null, puppet, Cast<Uint16>(ammoPerShot), params, Cast<Uint8>(projectiles), 0.0, 0.0, CCVector(0.0, 0.0, 0.0, 0.0));

  AnimationControllerComponent.PushEventToReplicate(puppet, n"Shoot");
  AnimationControllerComponent.PushEventToReplicate(weapon, n"Shoot");
  WeaponObject.TriggerWeaponEffects(weapon, gamedataFxAction.Shoot);
}

// The player's own state machine runs the shoot state for every shot of the local player and
// for nobody else (characters shoot through their behaviour trees), so a remote character's
// shots cannot echo back through here.
@wrapMethod(ShootEvents)
protected final func OnEnter(stateContext: ref<StateContext>, scriptInterface: ref<StateGameScriptInterface>) {
  wrappedMethod(stateContext, scriptInterface);
  let player: ref<PlayerPuppet> = scriptInterface.executionOwner as PlayerPuppet;
  if !IsDefined(player) {
    return;
  }
  let system: ref<CyberCrossSystem> = CyberCrossSystem.GetInstance(player.GetGame());
  if IsDefined(system) && IsDefined(system.GetCombat()) {
    system.GetCombat().OnLocalShot(player, scriptInterface.owner as WeaponObject);
  }
}

// The one gate every hit passes. Hits that come from one of our characters are dropped
// before the game prepares them, so they deal no damage and cause no reaction, whoever they
// land on. Hits on one of our characters deal no damage and move it in no way; with friendly
// fire on, the damage the local player's attack would have done is sent to that character's
// player. Hits that the combat module made from another player's damage get that damage put
// into them before the pipeline runs.
@wrapMethod(DamageSystem)
private final func PreProcess(hitEvent: ref<gameHitEvent>, cache: ref<CacheData>) -> Bool {
  let relayed: Float = -1.0;
  let system: ref<CyberCrossSystem>;
  let combat: ref<CyberCrossCombat>;
  if IsDefined(hitEvent) && IsDefined(hitEvent.attackData) {
    system = CyberCrossSystem.GetInstance(GetGameInstance());
    if IsDefined(system) {
      combat = system.GetCombat();
    }
    if IsDefined(combat) {
      relayed = combat.TakeIncomingDamage(hitEvent.attackData);
    }
  }
  if relayed > 0.0 && IsDefined(hitEvent.attackComputed) {
    // Replace whatever the attack record computed with the number the other player sent.
    let values: array<Float> = hitEvent.attackComputed.GetAttackValues();
    let i: Int32 = 0;
    while i < ArraySize(values) {
      values[i] = 0.0;
      i += 1;
    }
    hitEvent.attackComputed.SetAttackValues(values);
    hitEvent.attackComputed.SetAttackValue(relayed, gamedataDamageType.Physical);
  }
  // A hit from one of our characters is dropped before the game prepares it, so none of the
  // preparation (dodge, evasion, mitigation) touches the player for a hit that does nothing.
  if relayed < 0.0 && IsDefined(hitEvent) && IsDefined(hitEvent.attackData) && !hitEvent.projectionPipeline && CCIsRemotePuppet(hitEvent.attackData.GetInstigator()) {
    return false;
  }
  let result: Bool = wrappedMethod(hitEvent, cache);
  if !result || relayed >= 0.0 || !IsDefined(hitEvent) || !IsDefined(hitEvent.attackData) || hitEvent.projectionPipeline {
    return result;
  }
  let victim: ref<ScriptedPuppet> = hitEvent.target as ScriptedPuppet;
  if IsDefined(victim) && victim.cybercrossRemoteId != 0u {
    hitEvent.attackData.AddFlag(hitFlag.DealNoDamage, n"CyberCross");
    // No flinch, stagger or knockdown either: the game plays those for a character whatever
    // the damage, and a character that is thrown down gets its collision back.
    hitEvent.attackData.AddFlag(hitFlag.DisableNPCHitReaction, n"CyberCross");
    let instigator: wref<GameObject> = hitEvent.attackData.GetInstigator();
    if IsDefined(combat) && combat.SendsDamage() && IsDefined(instigator) && instigator.IsPlayer() && CCIsWeaponHit(hitEvent) && combat.StandsForLivingPlayer(system, victim) {
      CCRelayDamage(combat, hitEvent, victim.cybercrossRemoteId);
    }
  }
  return result;
}

// True for an attack with a weapon, a fist or an explosive. A car that bumps a character and
// the fall of a body that was knocked over are hits too, with numbers the game only works
// out later in its pipeline; those are not one player attacking another.
public func CCIsWeaponHit(hitEvent: ref<gameHitEvent>) -> Bool {
  if IsDefined(hitEvent as gameVehicleHitEvent) || IsDefined(hitEvent as gameRagdollHitEvent) {
    return false;
  }
  if hitEvent.attackData.HasFlag(hitFlag.VehicleImpact) || hitEvent.attackData.HasFlag(hitFlag.RagdollImpact) {
    return false;
  }
  return !IsDefined(hitEvent.attackData.GetSource() as VehicleObject);
}

// Some attacks kill outright (a finisher, a perk that executes a weakened enemy): the game
// then empties the target's health itself, past the flag that keeps a hit from doing damage.
// Not on one of our characters.
@wrapMethod(DamageSystem)
private final func ProcessInstantKill(hitEvent: ref<gameHitEvent>) {
  if IsDefined(hitEvent) && CCIsRemotePuppet(hitEvent.target) {
    return;
  }
  wrappedMethod(hitEvent);
}

// The game counts hurting or killing a citizen as a crime, and the characters that stand in
// for the other players are citizens' records: a few hits on one brought the police, who
// then killed the player (seen in the game). What a player does to another player's
// character is between the players, so the police are not told.
@wrapMethod(PreventionSystem)
public final static func ShouldPreventionSystemReactToAttack(target: wref<GameObject>, attackTime: Float, istargetDefeated: Bool) -> Bool {
  if CCIsRemotePuppet(target) {
    return false;
  }
  return wrappedMethod(target, attackTime, istargetDefeated);
}

// A blow with a fist or a blade on a citizen also makes everybody near a witness of a crime.
@wrapMethod(ScriptedPuppet)
protected func HandleStimsOnHit(evt: ref<gameHitEvent>) {
  if this.cybercrossRemoteId != 0u {
    return;
  }
  wrappedMethod(evt);
}

// So does running one over. This handler of the character's reactions does not ask whether
// the reactions are switched off.
@wrapMethod(ReactionManagerComponent)
protected cb func OnVehicleHit(evt: ref<gameVehicleHitEvent>) -> Bool {
  if CCIsRemotePuppet(this.GetOwner()) {
    return false;
  }
  return wrappedMethod(evt);
}

// Hands the damage of a hit on another player's character to the combat module, when the
// host allows friendly fire.
public func CCRelayDamage(combat: ref<CyberCrossCombat>, hitEvent: ref<gameHitEvent>, targetId: Uint32) {
  let system: ref<CyberCrossSystem> = CyberCrossSystem.GetInstance(hitEvent.target.GetGame());
  if !IsDefined(system) || (system.GetSessionFlags() & CC_SET_FRIENDLY_FIRE()) == 0u {
    return;
  }
  if !IsDefined(hitEvent.attackComputed) {
    return;
  }
  let damage: Float = hitEvent.attackComputed.GetTotalAttackValue(gamedataStatPoolType.Health);
  let flags: Uint32 = 0u;
  if hitEvent.attackData.HasFlag(hitFlag.Headshot) {
    flags |= CC_HIT_HEADSHOT();
  }
  let attackType: gamedataAttackType = hitEvent.attackData.GetAttackType();
  if AttackData.IsMelee(attackType) {
    flags |= CC_HIT_MELEE();
  }
  if AttackData.IsExplosion(attackType) {
    flags |= CC_HIT_EXPLOSIVE();
  }
  combat.QueueOutgoingHit(targetId, damage, flags);
}
