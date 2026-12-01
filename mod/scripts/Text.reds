module CyberCross

// Every sentence the mod shows the player, in one place so a later round can look the text up
// in a language table instead. All of it is English for now.
public class CCText extends IScriptable {
  // Session messages (screen notices and the status line).
  public static func NotLoaded() -> String { return "CyberCross is not loaded"; }
  public static func Connecting() -> String { return "Connecting"; }
  public static func Connected() -> String { return "Connected to the session"; }
  public static func LeftSession() -> String { return "Left the session"; }
  public static func BackInSession() -> String { return "Back in the session"; }
  public static func SessionEndedMeanwhile() -> String { return "The session ended while the game was loading"; }
  public static func Hosting() -> String { return "Hosting"; }
  public static func ClipboardEmpty() -> String { return "The clipboard holds no invite"; }
  public static func LoadSaveFirst() -> String { return "Load a save first"; }
  public static func NotHosting() -> String { return "There is no invite: you are not hosting"; }
  public static func NotGuest() -> String { return "You are not in a session as a guest"; }
  public static func LeaveVehicleFirst() -> String { return "Leave the vehicle first"; }
  public static func HostPositionUnknown() -> String { return "The host's position is not known yet"; }
  public static func NotInSession() -> String { return "You are not in a session"; }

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
  // None may be longer than 26 characters: the game breaks a longer line in two, and the
  // lists have no room for that.
  public static func MenuHost() -> String { return "Co-op: host a session"; }
  public static func MenuJoin() -> String { return "Co-op: join from clipboard"; }
  public static func MenuNoInvite() -> String { return "Co-op: no invite copied"; }
  public static func MenuCancel() -> String { return "Co-op: cancel connecting"; }
  public static func MenuGoToHost() -> String { return "Co-op: go to host"; }
  public static func MenuLeave() -> String { return "Co-op: leave session"; }
  public static func MenuNotLoaded() -> String { return "Co-op: not loaded"; }

  // The host's first line is the invite and the number of players at once.
  public static func MenuCopyInvite(players: Uint32) -> String {
    return s"Co-op: copy invite (\(players)/8)";
  }

  public static func MenuFriendlyFire(on: Bool) -> String {
    return on ? "Co-op: friendly fire on" : "Co-op: friendly fire off";
  }

  public static func MenuLeaveJoined(players: Uint32, pingMs: Uint32) -> String {
    if pingMs > 999u {
      return s"Co-op: leave (\(players)/8)";
    }
    return s"Co-op: leave (\(players)/8, \(pingMs) ms)";
  }

  // Main menu: one line that steps through its three states when chosen. Nothing can start
  // before a save is loaded, so the armed states say when they will.
  public static func MenuArmOff() -> String { return "Co-op: off"; }
  public static func MenuArmHost() -> String { return "Co-op: host on load"; }
  public static func MenuArmJoin() -> String { return "Co-op: join on load"; }
}
