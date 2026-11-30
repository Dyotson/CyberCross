module CyberCross

import CyberCross.Native.*

// What the menus keep between screens. The game creates a new menu controller for every
// opening and the session system does not exist in the main menu, so the one thing that must
// outlive both, the intent to host or join once a save has loaded, lives here. The object hangs
// from the game's global blackboard definitions, which survive loading a save.
@addField(DebugDataDef)
public let cybercrossUi: ref<CCUiState>;

public class CCUiState extends IScriptable {
  // What the player armed in the main menu: 0 nothing, 1 host, 2 join.
  public let intentKind: Int32;
  // The invite read from the clipboard when the join was armed.
  public let intentInvite: String;
  // The last problem worth showing in the menu, cleared when a session starts.
  public let note: String;
  // The menu currently open, for redrawing it when the state changes.
  public let menu: wref<gameuiMenuItemListGameController>;

  // The shared instance. A detached one is returned should the blackboard definitions not
  // exist, so callers never see null.
  public static func Get() -> ref<CCUiState> {
    let defs: ref<AllBlackboardDefinitions> = GetAllBlackboardDefs();
    if !IsDefined(defs) || !IsDefined(defs.DebugData) {
      return new CCUiState();
    }
    if !IsDefined(defs.DebugData.cybercrossUi) {
      defs.DebugData.cybercrossUi = new CCUiState();
    }
    return defs.DebugData.cybercrossUi;
  }

  public func ClearIntent() {
    this.intentKind = 0;
    this.intentInvite = "";
  }

  // Asks the open menu, if any, to rebuild its list. Safe to call when no menu is open.
  public func RequestRefresh(game: GameInstance) {
    if !IsDefined(this.menu) {
      return;
    }
    CCMenuRefresh.Schedule(this.menu, game);
  }
}

// Redraws a menu a moment after the entry that was chosen has returned. Rebuilding the list
// from inside the callback of one of its own items would remove the item that is still being
// dispatched.
public class CCMenuRefreshCallback extends DelayCallback {
  private let m_menu: wref<gameuiMenuItemListGameController>;

  public static func Create(menu: wref<gameuiMenuItemListGameController>) -> ref<CCMenuRefreshCallback> {
    let callback: ref<CCMenuRefreshCallback> = new CCMenuRefreshCallback();
    callback.m_menu = menu;
    return callback;
  }

  public func Call() {
    if IsDefined(this.m_menu) && CCUiState.Get().menu == this.m_menu {
      this.m_menu.CCRebuild();
    }
  }
}

public class CCMenuRefresh extends IScriptable {
  public static func Schedule(menu: wref<gameuiMenuItemListGameController>, game: GameInstance) {
    if !IsDefined(menu) {
      return;
    }
    if !GameInstance.IsValid(game) {
      return;
    }
    let delay: ref<DelaySystem> = GameInstance.GetDelaySystem(game);
    if !IsDefined(delay) {
      return;
    }
    // Real time: the pause menu may hold the game's own clock still.
    delay.DelayCallback(CCMenuRefreshCallback.Create(menu), 0.05, false);
  }
}

@addMethod(gameuiMenuItemListGameController)
public func CCRebuild() {
  if !IsDefined(this.m_menuListController) {
    return;
  }
  let selected: Int32 = this.m_menuListController.GetSelectedIndex();
  this.ShowActionsList();
  let count: Int32 = this.m_menuListController.Size();
  if selected >= 0 && count > 0 {
    selected = Min(selected, count - 1);
    this.m_menuListController.SetSelectedIndex(selected);
    let widget: wref<inkWidget> = this.m_menuListController.GetItemAt(selected);
    if IsDefined(widget) {
      this.SetCursorOverWidget(widget, 0.0, true);
    }
  }
}

// What an entry does when it is chosen.
public func CCMenuCmd_Info() -> Int32 { return 0; }
public func CCMenuCmd_Host() -> Int32 { return 1; }
public func CCMenuCmd_CopyInvite() -> Int32 { return 2; }
public func CCMenuCmd_Join() -> Int32 { return 3; }
public func CCMenuCmd_GoToHost() -> Int32 { return 4; }
public func CCMenuCmd_Leave() -> Int32 { return 5; }
public func CCMenuCmd_FriendlyFire() -> Int32 { return 6; }
public func CCMenuCmd_ArmHost() -> Int32 { return 7; }
public func CCMenuCmd_ArmJoin() -> Int32 { return 8; }
public func CCMenuCmd_Disarm() -> Int32 { return 9; }

// One line of the game's menu list that belongs to this mod. It carries a command the
// wrapped activation handler looks for.
public class CCMenuItemData extends PauseMenuListItemData {
  public let command: Int32;
}

// Builds and runs the entries. The menus of the game are wrapped further down; everything
// they have in common is here.
public class CCMenu extends IScriptable {
  // Appends the mod's entries to a list the game has just filled. `mainMenu` selects the
  // entries that exist before a save is loaded.
  public static func Populate(controller: ref<gameuiMenuItemListGameController>, list: ref<ListController>, mainMenu: Bool) {
    if !IsDefined(list) {
      return;
    }
    let ui: ref<CCUiState> = CCUiState.Get();
    ui.menu = controller;
    if !CC_IsReady() {
      CCMenu.Push(list, CCText.MenuNotLoaded(), CCMenuCmd_Info(), mainMenu);
      return;
    }
    if mainMenu {
      CCMenu.PopulateMainMenu(list, ui);
    } else {
      CCMenu.PopulateInGame(list, ui, controller);
    }
  }

  private static func PopulateMainMenu(list: ref<ListController>, ui: ref<CCUiState>) {
    switch ui.intentKind {
      case 1:
        CCMenu.Push(list, CCText.MenuStatus(CCText.MenuArmedHost()), CCMenuCmd_Info(), true);
        CCMenu.Push(list, CCText.MenuCancelHostLater(), CCMenuCmd_Disarm(), true);
        break;
      case 2:
        CCMenu.Push(list, CCText.MenuStatus(CCText.MenuArmedJoin()), CCMenuCmd_Info(), true);
        CCMenu.Push(list, CCText.MenuCancelJoinLater(), CCMenuCmd_Disarm(), true);
        break;
      default:
        CCMenu.Push(list, CCText.MenuStatus(StrLen(ui.note) > 0 ? ui.note : CCText.MenuHintLoadSave()), CCMenuCmd_Info(), true);
        CCMenu.Push(list, CCText.MenuHostLater(), CCMenuCmd_ArmHost(), true);
        CCMenu.Push(list, CCText.MenuJoinLater(), CCMenuCmd_ArmJoin(), true);
        break;
    }
  }

  private static func PopulateInGame(list: ref<ListController>, ui: ref<CCUiState>, controller: ref<gameuiMenuItemListGameController>) {
    let system: ref<CyberCrossSystem> = CyberCrossSystem.GetInstance(CCMenu.GameOf(controller));
    let state: Int32 = CC_State();
    let status: String = IsDefined(system) ? system.GetStatusText() : CCText.Offline();
    if state == CC_STATE_OFFLINE() && StrLen(ui.note) > 0 {
      status = ui.note;
    }
    CCMenu.Push(list, CCText.MenuStatus(status), CCMenuCmd_Info(), false);
    switch state {
      case CC_STATE_HOSTING():
        CCMenu.Push(list, CCText.MenuCopyInvite(), CCMenuCmd_CopyInvite(), false);
        let friendly: Bool = IsDefined(system) && (system.GetSessionFlags() & CC_SET_FRIENDLY_FIRE()) != 0u;
        CCMenu.Push(list, CCText.MenuFriendlyFire(friendly), CCMenuCmd_FriendlyFire(), false);
        CCMenu.Push(list, CCText.MenuLeave(), CCMenuCmd_Leave(), false);
        break;
      case CC_STATE_JOINED():
        CCMenu.Push(list, CCText.MenuGoToHost(), CCMenuCmd_GoToHost(), false);
        CCMenu.Push(list, CCText.MenuLeave(), CCMenuCmd_Leave(), false);
        break;
      case CC_STATE_CONNECTING():
        CCMenu.Push(list, CCText.MenuLeave(), CCMenuCmd_Leave(), false);
        break;
      default:
        CCMenu.Push(list, CCText.MenuHost(), CCMenuCmd_Host(), false);
        CCMenu.Push(list, CCText.MenuJoin(), CCMenuCmd_Join(), false);
        break;
    }
  }

  // Adds one entry. The action is one the game's own handlers ignore, so the wrapped original
  // runs unchanged for these entries: the pause menu has no case for QuickLoad and the main
  // menu none for Save.
  private static func Push(list: ref<ListController>, label: String, command: Int32, mainMenu: Bool) {
    let data: ref<CCMenuItemData> = new CCMenuItemData();
    data.label = label;
    data.command = command;
    data.action = mainMenu ? PauseMenuAction.Save : PauseMenuAction.QuickLoad;
    list.PushData(data);
  }

  private static func GameOf(controller: ref<gameuiMenuItemListGameController>) -> GameInstance {
    let object: ref<GameObject> = controller.GetPlayerControlledObject();
    if IsDefined(object) {
      return object.GetGame();
    }
    let none: GameInstance;
    return none;
  }

  // Carries out the entry the player chose, if it is one of ours.
  public static func Activate(controller: ref<gameuiMenuItemListGameController>, data: ref<CCMenuItemData>) {
    if !IsDefined(data) {
      return;
    }
    let game: GameInstance = CCMenu.GameOf(controller);
    let ui: ref<CCUiState> = CCUiState.Get();
    if !CC_IsReady() {
      CCMenuRefresh.Schedule(controller, game);
      return;
    }
    let system: ref<CyberCrossSystem> = CyberCrossSystem.GetInstance(game);
    switch data.command {
      case CCMenuCmd_ArmHost():
        ui.intentKind = 1;
        ui.intentInvite = "";
        ui.note = "";
        break;
      case CCMenuCmd_ArmJoin():
        let invite: String = CC_ClipboardGet();
        if StrLen(invite) == 0 {
          ui.note = CCText.ClipboardEmpty();
        } else {
          ui.intentKind = 2;
          ui.intentInvite = invite;
          ui.note = "";
        }
        break;
      case CCMenuCmd_Disarm():
        ui.ClearIntent();
        break;
      default:
        if IsDefined(system) {
          CCMenu.RunInGame(system, data.command);
        }
        break;
    }
    CCMenuRefresh.Schedule(controller, game);
  }

  private static func RunInGame(system: ref<CyberCrossSystem>, command: Int32) {
    switch command {
      case CCMenuCmd_Host():
        system.Host();
        break;
      case CCMenuCmd_Join():
        system.JoinFromClipboard();
        break;
      case CCMenuCmd_CopyInvite():
        system.CopyInvite();
        break;
      case CCMenuCmd_GoToHost():
        system.TeleportToHost();
        break;
      case CCMenuCmd_Leave():
        system.Leave();
        break;
      case CCMenuCmd_FriendlyFire():
        system.SetSessionFlags(system.GetSessionFlags() ^ CC_SET_FRIENDLY_FIRE());
        break;
      default:
        break;
    }
  }

  public static func Detach(controller: ref<gameuiMenuItemListGameController>) {
    let ui: ref<CCUiState> = CCUiState.Get();
    if ui.menu == controller {
      ui.menu = null;
    }
  }
}

@wrapMethod(PauseMenuGameController)
private func PopulateMenuItemList() {
  wrappedMethod();
  CCMenu.Populate(this, this.m_menuListController, false);
}

@wrapMethod(PauseMenuGameController)
protected cb func OnMenuItemActivated(index: Int32, target: ref<ListItemController>) -> Bool {
  let result: Bool = wrappedMethod(index, target);
  if IsDefined(target) {
    CCMenu.Activate(this, target.GetData() as CCMenuItemData);
  }
  return result;
}

@wrapMethod(PauseMenuGameController)
protected cb func OnUninitialize() -> Bool {
  CCMenu.Detach(this);
  return wrappedMethod();
}

@wrapMethod(SingleplayerMenuGameController)
private func PopulateMenuItemList() {
  wrappedMethod();
  CCMenu.Populate(this, this.m_menuListController, true);
}

@wrapMethod(SingleplayerMenuGameController)
protected func HandleMenuItemActivate(data: ref<PauseMenuListItemData>) -> Bool {
  let result: Bool = wrappedMethod(data);
  CCMenu.Activate(this, data as CCMenuItemData);
  return result;
}

@wrapMethod(SingleplayerMenuGameController)
protected cb func OnUninitialize() -> Bool {
  CCMenu.Detach(this);
  return wrappedMethod();
}
