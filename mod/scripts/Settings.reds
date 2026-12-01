module CyberCross

// Every tuning number of the gameplay scripts. Nothing here is saved: the values are the
// ones in `Defaults()`, so a switch is turned off by editing that function. The session
// options the host chooses (friendly fire, host clock) are not here; they come from the core's
// "settings" configuration key.
public struct CyberCrossSettings {
  // Frame loop.
  // Longest frame time handed to the core, so a stall does not look like a huge step.
  public let maxFrameTime: Float;
  // Seconds between checks while offline.
  public let idlePollInterval: Float;
  // Seconds between rounds of the frame loop in a session; shorter than any frame, so the
  // loop runs once per frame.
  public let activePollInterval: Float;

  // Local player sampling.
  // A position change larger than this between two frames counts as a teleport (metres).
  public let teleportJump: Float;
  // Horizontal speed below which the player counts as standing still (m/s).
  public let idleSpeed: Float;
  // Upper bounds of walking and jogging; anything faster is sprinting (m/s).
  public let walkSpeedMax: Float;
  public let jogSpeedMax: Float;
  // Seconds between samples of the slower fields (weapon, menu, health).
  public let slowSampleInterval: Float;
  // Seconds between full re-sends of every cached field to the core.
  public let resyncInterval: Float;

  // Remote player presence.
  // Puppets exist for players closer than this (metres) ...
  public let spawnRadius: Float;
  // ... and are removed beyond this multiple of it.
  public let despawnHysteresis: Float;
  // A player whose last state is older than this has no puppet (milliseconds).
  public let staleMs: Uint32;
  // Use the game's own spawner even when Codeware is installed (for testing that route).
  public let forceVanillaSpawner: Bool;
  // Pause before a lost or failed puppet is requested again (seconds).
  public let respawnDelay: Float;
  // A spawn request that has not produced an entity after this long is abandoned (seconds).
  public let spawnTimeout: Float;
  // At most this many spawn requests start in one frame.
  public let maxSpawnsPerFrame: Int32;
  // Seconds between reads of name, body and requested record.
  public let identityInterval: Float;

  // Puppet movement.
  // Farther than this from the target the puppet is teleported instead of walking (metres).
  public let snapDistance: Float;
  // Height difference that forces a teleport (metres).
  public let verticalSnap: Float;
  // A puppet that stays farther than this for lagSeconds is teleported (metres, seconds).
  public let lagDistance: Float;
  public let lagSeconds: Float;
  // How far ahead of the interpolated pose the walk target is placed (seconds of travel).
  public let leadTime: Float;
  // Inside this radius, and slow, the puppet is left standing (metres).
  public let arriveRadius: Float;
  // Remote speed below which the player counts as standing (m/s).
  public let remoteIdleSpeed: Float;
  // Upper bounds of the walk and run movement commands; faster is sprint (m/s).
  public let remoteWalkMax: Float;
  public let remoteRunMax: Float;
  // A new move command is issued when the target moved this far (metres) ...
  public let retargetDistance: Float;
  // ... but not more often than this (seconds).
  public let retargetInterval: Float;
  // Facing error that makes a standing puppet turn (degrees), and the pause between turns.
  public let yawDeadband: Float;
  public let yawInterval: Float;
  // Smallest position change worth another teleport command (metres).
  public let minTeleportDelta: Float;
  // Move commands that fail this many times in a row fall back to teleporting.
  public let moveFailuresBeforeTeleport: Int32;
  // Turn off the puppet's body collision so it does not block the real player.
  public let disableCollider: Bool;

  // Host clock.
  // Seconds between the host's clock broadcasts.
  public let worldTimeInterval: Float;
  // A guest moves its clock forward when the host's time of day is more than this ahead
  // (game seconds).
  public let clockThreshold: Int32;
  // A guest moves its clock back only when it is more than this ahead of the host (game
  // seconds). Fifteen game minutes are about two real minutes of a host in its pause menu.
  public let clockBackTolerance: Int32;
  // Shortest pause between two corrections (real seconds).
  public let clockMinInterval: Float;

  // Weapons and combat. Each switch only affects this machine: with one off, nothing of that
  // kind is sent and nothing of that kind received is shown or applied.
  // The weapon in hand is sent, and shown on the other players' characters.
  public let syncWeapon: Bool;
  // Shots are sent, and the other players' characters fire for show (never for damage).
  public let syncShots: Bool;
  // Damage dealt to another player is sent, and damage sent to this player is applied. Both
  // also need the host's friendly fire option.
  public let syncDamage: Bool;
  // Health and the dead state are sent, and shown on the other players' characters.
  public let syncHealth: Bool;
  // Other players appear on the minimap.
  public let showMarkers: Bool;
  // Shortest pause between two sent shots (seconds); the host drops more than 30 a second.
  public let fireMinInterval: Float;
  // Shortest pause between two sent health changes that are not a change of state (seconds).
  public let healthMinInterval: Float;
  // Smallest health change worth sending (percentage points).
  public let healthStep: Uint32;
  // The largest damage accepted from another player in one hit.
  public let maxHitDamage: Float;
  // How far a remote shot may be aimed from its origin (metres); farther points are cut short.
  public let maxShotRange: Float;

  // Menus and messages.
  // How long a message stays on screen (seconds).
  public let messageSeconds: Float;
  // Seconds after the world has loaded before an intent armed in the main menu is carried out.
  public let intentDelay: Float;

  public static func Defaults() -> CyberCrossSettings {
    let s: CyberCrossSettings;
    s.maxFrameTime = 0.25;
    s.idlePollInterval = 0.5;
    s.activePollInterval = 0.001;
    s.teleportJump = 4.0;
    s.idleSpeed = 0.3;
    s.walkSpeedMax = 2.3;
    s.jogSpeedMax = 5.0;
    s.slowSampleInterval = 0.1;
    s.resyncInterval = 5.0;
    s.spawnRadius = 250.0;
    s.despawnHysteresis = 1.2;
    s.staleMs = 4000u;
    s.forceVanillaSpawner = false;
    s.respawnDelay = 3.0;
    s.spawnTimeout = 5.0;
    s.maxSpawnsPerFrame = 1;
    s.identityInterval = 1.0;
    s.snapDistance = 6.0;
    s.verticalSnap = 1.6;
    s.lagDistance = 2.5;
    s.lagSeconds = 1.0;
    s.leadTime = 0.35;
    s.arriveRadius = 0.35;
    s.remoteIdleSpeed = 0.25;
    s.remoteWalkMax = 2.3;
    s.remoteRunMax = 5.0;
    s.retargetDistance = 0.8;
    s.retargetInterval = 0.25;
    s.yawDeadband = 12.0;
    s.yawInterval = 0.25;
    s.minTeleportDelta = 0.03;
    s.moveFailuresBeforeTeleport = 2;
    s.disableCollider = true;
    s.worldTimeInterval = 5.0;
    s.clockThreshold = 30;
    s.clockBackTolerance = 900;
    s.clockMinInterval = 3.0;
    s.syncWeapon = true;
    s.syncShots = true;
    s.syncDamage = true;
    s.syncHealth = true;
    s.showMarkers = true;
    s.fireMinInterval = 0.04;
    s.healthMinInterval = 0.25;
    s.healthStep = 1u;
    s.maxHitDamage = 5000.0;
    s.maxShotRange = 200.0;
    s.messageSeconds = 4.0;
    s.intentDelay = 3.0;
    return s;
  }
}
