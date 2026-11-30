module CyberCross.Remote

import CyberCross.*
import CyberCross.Native.*

// The character records remote players are shown as.
//
// This list is a placeholder for real appearance sync. The scripts cannot yet dress an NPC
// like the remote player, so each body type maps to a short list of ordinary vanilla
// characters instead. Every name below was checked against the installed game's TweakDB by its name hash.
// Earlier entries are preferred; later ones are fallbacks when a spawn keeps failing.
// Records a peer may request (CC_F_RECORD) are accepted only when they appear here.
public class PuppetRoster extends IScriptable {
  public static func Masculine() -> array<TweakDBID> {
    let list: array<TweakDBID>;
    ArrayPush(list, t"Character.CitizenRichMaleCasual");
    ArrayPush(list, t"Character.CitizenBikerMale");
    ArrayPush(list, t"Character.CitizenAldecaldosMale");
    ArrayPush(list, t"Character.Jackie");
    return list;
  }

  public static func Feminine() -> array<TweakDBID> {
    let list: array<TweakDBID>;
    ArrayPush(list, t"Character.CitizenRichFemaleCasual");
    ArrayPush(list, t"Character.CitizenBikerFemale");
    ArrayPush(list, t"Character.CitizenAldecaldosFemale");
    ArrayPush(list, t"Character.Judy");
    ArrayPush(list, t"Character.Panam");
    return list;
  }

  // Chooses the record for a player. `body` is CC_F_BODY (0 unknown, 1 masculine, 2
  // feminine), `requested` the record the player asked for (zero for none), `attempt` how
  // many spawns of this player have already failed. Returns TDBID.None() when the game has
  // none of the candidates.
  public static func Pick(body: Uint32, requested: Uint64, attempt: Int32, remoteId: Uint32) -> TweakDBID {
    let masculine: array<TweakDBID> = PuppetRoster.Masculine();
    let feminine: array<TweakDBID> = PuppetRoster.Feminine();

    if attempt == 0 && Cast<Bool>(requested) {
      let wanted: TweakDBID = CC_ToTDBID(requested);
      if PuppetRoster.Contains(masculine, wanted) || PuppetRoster.Contains(feminine, wanted) {
        if IsDefined(TweakDBInterface.GetCharacterRecord(wanted)) {
          return wanted;
        }
      }
    }

    // Without a stated body the id decides, so two unknowns do not look alike.
    let useMasculine: Bool = body == 1u || (body != 2u && remoteId % 2u == 1u);
    let list: array<TweakDBID> = useMasculine ? masculine : feminine;
    let count: Int32 = ArraySize(list);
    let i: Int32 = 0;
    while i < count {
      let candidate: TweakDBID = list[(attempt + i) % count];
      if IsDefined(TweakDBInterface.GetCharacterRecord(candidate)) {
        return candidate;
      }
      i += 1;
    }
    return TDBID.None();
  }

  private static func Contains(list: array<TweakDBID>, id: TweakDBID) -> Bool {
    let i: Int32 = 0;
    while i < ArraySize(list) {
      if list[i] == id {
        return true;
      }
      i += 1;
    }
    return false;
  }
}
