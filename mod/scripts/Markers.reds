module CyberCross

import CyberCross.Native.*
import CyberCross.Remote.*

// Shows the other players on the minimap, and on the world map where the game lists the
// mappin group, as plain position pins that follow the position the core reports. The pins
// belong to the player, not to the puppet, so a player too far away to have a puppet is still
// marked. They use the game's own mappin system and an existing pin look: the game's
// leftover remote-player variant has no minimap widget in the installed archives.
public class MapMarkers extends CyberCrossModule {
  private let m_settings: CyberCrossSettings;
  private let m_ids: array<Uint32>;
  private let m_marks: array<Uint64>;
  private let m_positions: array<Vector4>;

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
        if other.pose.hasState && other.pose.ageMs <= this.m_settings.staleMs {
          this.Show(game, other.id, other.pose.position);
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

  private func Show(game: GameInstance, id: Uint32, position: Vector4) {
    let mappins: ref<MappinSystem> = GameInstance.GetMappinSystem(game);
    if !IsDefined(mappins) {
      return;
    }
    let index: Int32 = this.IndexOf(id);
    if index < 0 {
      let data: MappinData;
      data.mappinType = t"Mappins.DefaultStaticMappin";
      data.variant = gamedataMappinVariant.CustomPositionVariant;
      data.active = true;
      let mark: NewMappinID = mappins.RegisterMappin(data, position);
      if mark.value == 0ul {
        return;
      }
      ArrayPush(this.m_ids, id);
      ArrayPush(this.m_marks, mark.value);
      ArrayPush(this.m_positions, position);
      CCLog(CC_LOG_INFO(), s"markers: pin placed for player \(id)");
      return;
    }
    // A pin that moved less than this is left alone; moving one is a native call.
    if Vector4.DistanceSquared(this.m_positions[index], position) < 0.25 {
      return;
    }
    let mark: NewMappinID;
    mark.value = this.m_marks[index];
    mappins.SetMappinPosition(mark, position);
    this.m_positions[index] = position;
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
    ArrayErase(this.m_positions, index);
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
