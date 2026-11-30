module CyberCross

import CyberCross.Native.*

// One event taken from the core, with the slots its type defines already read. Slots a
// type does not define read as zero.
public class CCEvent extends IScriptable {
  public let type: Int32;
  public let text: String;
  private let m_u32: array<Uint32>;
  private let m_u64: array<Uint64>;
  private let m_f32: array<Float>;

  public func U32(slot: Int32) -> Uint32 {
    if slot < 0 || slot >= ArraySize(this.m_u32) {
      return 0u;
    }
    return this.m_u32[slot];
  }

  public func U64(slot: Int32) -> Uint64 {
    if slot < 0 || slot >= ArraySize(this.m_u64) {
      return 0ul;
    }
    return this.m_u64[slot];
  }

  public func F32(slot: Int32) -> Float {
    if slot < 0 || slot >= ArraySize(this.m_f32) {
      return 0.0;
    }
    return this.m_f32[slot];
  }

  // Reads the event the core handed out last. Only the slots the protocol defines for the
  // type are fetched, because every read is a native call.
  public static func ReadCurrent(type: Int32) -> ref<CCEvent> {
    let ev: ref<CCEvent> = new CCEvent();
    ev.type = type;
    let u32Count: Int32 = 0;
    let u64Count: Int32 = 0;
    let f32Count: Int32 = 0;
    let hasText: Bool = false;
    switch type {
      case CC_EV_STATE():
        u32Count = 2;
        break;
      case CC_EV_PEER_JOINED():
        u32Count = 4;
        u64Count = 1;
        hasText = true;
        break;
      case CC_EV_PEER_LEFT():
        u32Count = 2;
        hasText = true;
        break;
      case CC_EV_CHAT():
        u32Count = 1;
        hasText = true;
        break;
      case CC_EV_EQUIP():
        u32Count = 2;
        u64Count = 1;
        break;
      case CC_EV_FIRE():
        u32Count = 2;
        u64Count = 1;
        f32Count = 6;
        break;
      case CC_EV_HIT():
        u32Count = 2;
        f32Count = 1;
        break;
      case CC_EV_HEALTH():
        u32Count = 3;
        break;
      case CC_EV_VEHICLE_ENTER():
        u32Count = 2;
        u64Count = 1;
        break;
      case CC_EV_VEHICLE_EXIT():
        u32Count = 1;
        break;
      case CC_EV_WORLD_TIME():
        u32Count = 1;
        u64Count = 1;
        break;
      case CC_EV_SETTINGS():
        u32Count = 1;
        break;
      case CC_EV_MARKER():
        u32Count = 2;
        f32Count = 3;
        break;
      case CC_EV_APPEARANCE():
        u32Count = 2;
        u64Count = 1;
        break;
      case CC_EV_PATH():
        u32Count = 2;
        break;
      default:
        break;
    }
    let i: Int32 = 0;
    while i < u32Count {
      ArrayPush(ev.m_u32, CC_EventU32(Cast<Uint32>(i)));
      i += 1;
    }
    i = 0;
    while i < u64Count {
      ArrayPush(ev.m_u64, CC_EventU64(Cast<Uint32>(i)));
      i += 1;
    }
    i = 0;
    while i < f32Count {
      ArrayPush(ev.m_f32, CC_EventF32(Cast<Uint32>(i)));
      i += 1;
    }
    if hasText {
      ev.text = CC_EventStr();
    }
    return ev;
  }
}

// A part of the mod that wants frames and events. The session system drives every
// registered module, so later features (combat, chat, markers, menus) join the loop
// without touching the system itself.
public abstract class CyberCrossModule extends IScriptable {
  // The session left the offline state.
  public func OnSessionStart(system: ref<CyberCrossSystem>) {}

  // The session ended, or the player detached. Release everything in the game world.
  public func OnSessionEnd(system: ref<CyberCrossSystem>) {}

  // Once per frame while the session is hosting or joined, after events were dispatched.
  public func OnFrame(system: ref<CyberCrossSystem>, player: ref<PlayerPuppet>, dt: Float) {}

  // One event from the core, in arrival order. Called for every type, including those the
  // system itself already acted on.
  public func OnEvent(system: ref<CyberCrossSystem>, ev: ref<CCEvent>) {}
}
