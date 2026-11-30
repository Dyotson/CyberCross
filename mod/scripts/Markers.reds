module CyberCross

import CyberCross.Remote.*

// Shows the other players on the minimap and in the world, as pins that ride on their
// stand-in characters. A pin exists while its character does, so a player too far away to
// have a character is not marked.
//
// The pins are bound to the character and not placed at a position, although a position
// pin could also mark a far player: the game writes position pins into its saves. One made
// during a session came back from an autosave as a pin nobody owns, with or without the
// mod. The stand-in characters are never saved.
public class MapMarkers extends IScriptable {
  private let m_settings: CyberCrossSettings;
  private let m_ids: array<Uint32>;
  private let m_marks: array<Uint64>;
  private let m_owners: array<EntityID>;

  public func Init(settings: CyberCrossSettings) {
    this.m_settings = settings;
  }

  public func OnSessionEnd(system: ref<CyberCrossSystem>) {
    this.ReleaseAll(system.GetGame());
  }

  public func OnFrame(system: ref<CyberCrossSystem>, player: ref<PlayerPuppet>, dt: Float) {
    let game: GameInstance = system.GetGame();
    if !this.m_settings.showMarkers {
      this.ReleaseAll(game);
      return;
    }
    let remote: ref<RemotePlayerManager> = system.GetRemotePlayers();
    let i: Int32 = 0;
    while i < remote.PlayerCount() {
      let other: ref<RemotePlayer> = remote.PlayerAt(i);
      if IsDefined(other) {
        let puppet: ref<ScriptedPuppet> = other.GetPuppet();
        if other.IsPuppetReady() && IsDefined(puppet) && puppet.IsAttached() {
          this.Show(game, other.id, puppet);
        } else {
          this.Release(game, other.id);
        }
      }
      i += 1;
    }
    // Pins of players the manager no longer lists leave with them.
    let j: Int32 = ArraySize(this.m_ids) - 1;
    while j >= 0 {
      if !IsDefined(remote.FindPlayer(this.m_ids[j])) {
        this.Unregister(game, j);
      }
      j -= 1;
    }
  }

  private func Show(game: GameInstance, id: Uint32, puppet: ref<ScriptedPuppet>) {
    let mappins: ref<MappinSystem> = GameInstance.GetMappinSystem(game);
    if !IsDefined(mappins) {
      return;
    }
    let owner: EntityID = puppet.GetEntityID();
    let index: Int32 = this.IndexOf(id);
    if index >= 0 {
      if this.m_owners[index] == owner {
        return;
      }
      // The player has a new character; the old pin went with the old one.
      this.Unregister(game, index);
    }
    let data: MappinData;
    data.mappinType = t"Mappins.DefaultStaticMappin";
    data.variant = gamedataMappinVariant.CustomPositionVariant;
    data.active = true;
    let mark: NewMappinID = mappins.RegisterMappinWithObject(data, puppet);
    if mark.value == 0ul {
      return;
    }
    ArrayPush(this.m_ids, id);
    ArrayPush(this.m_marks, mark.value);
    ArrayPush(this.m_owners, owner);
    CCLog(CC_LOG_INFO(), s"markers: pin placed for player \(id)");
  }

  private func Release(game: GameInstance, id: Uint32) {
    let index: Int32 = this.IndexOf(id);
    if index >= 0 {
      this.Unregister(game, index);
    }
  }

  private func ReleaseAll(game: GameInstance) {
    let i: Int32 = ArraySize(this.m_ids) - 1;
    while i >= 0 {
      this.Unregister(game, i);
      i -= 1;
    }
  }

  private func Unregister(game: GameInstance, index: Int32) {
    let mappins: ref<MappinSystem> = GameInstance.IsValid(game) ? GameInstance.GetMappinSystem(game) : null;
    if IsDefined(mappins) {
      let mark: NewMappinID;
      mark.value = this.m_marks[index];
      mappins.UnregisterMappin(mark);
    }
    ArrayErase(this.m_ids, index);
    ArrayErase(this.m_marks, index);
    ArrayErase(this.m_owners, index);
  }

  private func IndexOf(id: Uint32) -> Int32 {
    let i: Int32 = 0;
    while i < ArraySize(this.m_ids) {
      if this.m_ids[i] == id {
        return i;
      }
      i += 1;
    }
    return -1;
  }
}
