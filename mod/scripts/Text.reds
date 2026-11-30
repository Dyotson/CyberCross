module CyberCross

// Every sentence the mod shows the player, in one place so a later round can look the text up
// in a language table instead. All of it is English for now.
public class CCText extends IScriptable {
  // Session messages (screen notices and the status line).
  public static func NotLoaded() -> String { return "CyberCross is not loaded"; }
  public static func Connecting() -> String { return "Connecting"; }
  public static func Connected() -> String { return "Connected to the session"; }
  public static func LeftSession() -> String { return "Left the session"; }
  public static func Offline() -> String { return "Offline"; }
  public static func Hosting() -> String { return "Hosting"; }
  public static func ClipboardEmpty() -> String { return "The clipboard is empty"; }
  public static func LoadSaveFirst() -> String { return "Load a save first"; }
  public static func NotHosting() -> String { return "There is no invite: you are not hosting"; }
  public static func NotGuest() -> String { return "You are not in a session as a guest"; }
  public static func LeaveVehicleFirst() -> String { return "Leave the vehicle first"; }
  public static func HostPositionUnknown() -> String { return "The host's position is not known yet"; }
  public static func NotInSession() -> String { return "You are not in a session"; }

  public static func HostingCount(players: Uint32) -> String {
    return s"Hosting, \(players) players";
  }

  public static func JoinedCount(players: Uint32, pingMs: Uint32) -> String {
    return s"Joined, \(players) players, \(pingMs) ms";
  }

  public static func HostingInviteCopied() -> String { return "Hosting. The invite is on the clipboard"; }
  public static func InviteCopied() -> String { return "The invite is on the clipboard"; }

  // Shown only when the clipboard cannot be reached, so the invite can be typed off the screen.
  public static func HostingInviteShown(invite: String) -> String {
    return s"Hosting. Invite: \(invite)";
  }

  public static func InviteShown(invite: String) -> String {
    return s"Invite: \(invite)";
  }

  public static func PlayerJoined(name: String) -> String { return s"\(name) joined"; }
  public static func PlayerLeft(name: String) -> String { return s"\(name) left"; }
  public static func FriendlyFireOn() -> String { return "Friendly fire is on"; }
  public static func FriendlyFireOff() -> String { return "Friendly fire is off"; }

  // Menu entries. The prefix keeps the mod's lines together at the end of the game's list.
  public static func MenuHost() -> String { return "Co-op: host a session"; }
  public static func MenuCopyInvite() -> String { return "Co-op: copy invite"; }
  public static func MenuJoin() -> String { return "Co-op: join from clipboard"; }
  public static func MenuGoToHost() -> String { return "Co-op: go to host"; }
  public static func MenuLeave() -> String { return "Co-op: leave session"; }

  public static func MenuFriendlyFire(on: Bool) -> String {
    return on ? "Co-op: friendly fire is on (select to turn off)" : "Co-op: friendly fire is off (select to turn on)";
  }

  public static func MenuStatus(text: String) -> String { return s"Co-op: \(text)"; }
  public static func MenuNotLoaded() -> String { return "Co-op: CyberCross is not loaded"; }

  // Main menu: nothing can start before a save is loaded, so each entry says so.
  public static func MenuHostLater() -> String { return "Co-op: host a session once a save is loaded"; }
  public static func MenuJoinLater() -> String { return "Co-op: join from clipboard once a save is loaded"; }
  public static func MenuCancelHostLater() -> String { return "Co-op: cancel hosting (armed, starts once a save is loaded)"; }
  public static func MenuCancelJoinLater() -> String { return "Co-op: cancel joining (armed, starts once a save is loaded)"; }
  public static func MenuHintLoadSave() -> String { return "Co-op starts once a save is loaded"; }
  public static func MenuArmedHost() -> String { return "Armed: will host once a save is loaded"; }
  public static func MenuArmedJoin() -> String { return "Armed: will join once a save is loaded"; }
}
