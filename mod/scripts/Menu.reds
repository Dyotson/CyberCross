module CyberCross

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
  // A short answer to the last choice that could not be carried out. It takes the place of
  // the entry that was chosen until the next choice.
  public let note: String;
  // True while the main menu is on screen. Its world has a player too, and nothing may
  // start there.
  public let mainMenuOpen: Bool;
  // True while the core is in a session that no session system is running: the game is
  // loading a save, and the system of the loaded game takes the session up again.
  public let kept: Bool;
  // The host's options of that session, which the new system cannot ask the core for.
  public let keptFlags: Uint32;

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
}

// What an entry does when it is chosen.
public func CCMenuCmd_Info() -> Int32 { return 0; }
public func CCMenuCmd_Host() -> Int32 { return 1; }
public func CCMenuCmd_CopyInvite() -> Int32 { return 2; }
public func CCMenuCmd_Join() -> Int32 { return 3; }
public func CCMenuCmd_GoToHost() -> Int32 { return 4; }
public func CCMenuCmd_Leave() -> Int32 { return 5; }
public func CCMenuCmd_FriendlyFire() -> Int32 { return 6; }
public func CCMenuCmd_Cycle() -> Int32 { return 7; }

// One line of the game's menu list that belongs to this mod. It carries a command the
// wrapped activation handler looks for.
public class CCMenuItemData extends PauseMenuListItemData {
  public let command: Int32;
}

// A line the mod wants in a menu: what it says and what choosing it does.
public class CCMenuLine extends IScriptable {
  public let label: String;
  public let command: Int32;

  public static func Make(label: String, command: Int32) -> ref<CCMenuLine> {
    let line: ref<CCMenuLine> = new CCMenuLine();
    line.label = label;
    line.command = command;
    return line;
  }
}

// What the mod keeps on a menu while it is open: the timer that keeps its lines current,
// the widget that timer runs on, and which of the two menus it is.
@addField(gameuiMenuItemListGameController)
public let ccPulse: ref<inkAnimProxy>;

@addField(gameuiMenuItemListGameController)
public let ccPulseCarrier: ref<inkWidget>;

@addField(gameuiMenuItemListGameController)
public let ccMainMenu: Bool;

@addField(gameuiMenuItemListGameController)
public let ccClosed: Bool;

// Starts the timer, or its next round. The game's delay system stands still while the pause
// menu is open, so the menu keeps time with an animation of its own: it plays for a moment
// on a widget nobody sees, and its end is the tick.
@addMethod(gameuiMenuItemListGameController)
public func CCArmPulse() {
  if this.ccClosed || IsDefined(this.ccPulse) {
    return;
  }
  if !IsDefined(this.ccPulseCarrier) {
    let root: wref<inkCompoundWidget> = this.GetRootCompoundWidget();
    if !IsDefined(root) {
      return;
    }
    // A widget of its own, so nothing the game animates on the menu is touched.
    let carrier: ref<inkCanvas> = new inkCanvas();
    carrier.SetName(n"cybercrossPulse");
    carrier.SetOpacity(0.0);
    carrier.SetInteractive(false);
    carrier.Reparent(root);
    this.ccPulseCarrier = carrier;
  }
  let step: ref<inkAnimTransparency> = new inkAnimTransparency();
  step.SetStartTransparency(0.0);
  step.SetEndTransparency(0.0);
  step.SetDuration(0.2);
  let definition: ref<inkAnimDef> = new inkAnimDef();
  definition.AddInterpolator(step);
  this.ccPulse = this.ccPulseCarrier.PlayAnimation(definition);
  if IsDefined(this.ccPulse) {
    this.ccPulse.RegisterToCallback(inkanimEventType.OnFinish, this, n"OnCCMenuPulse");
  }
}

@addMethod(gameuiMenuItemListGameController)
protected cb func OnCCMenuPulse(proxy: ref<inkAnimProxy>) -> Bool {
  this.ccPulse = null;
  if this.ccClosed {
    return true;
  }
  CCMenu.Pulse(this);
  this.CCArmPulse();
  return true;
}

@addMethod(gameuiMenuItemListGameController)
public func CCStopPulse() {
  this.ccClosed = true;
  if IsDefined(this.ccPulse) {
    this.ccPulse.Stop(true);
    this.ccPulse = null;
  }
}

// Builds the list again, keeping the selection where it was.
@addMethod(gameuiMenuItemListGameController)
public func CCRebuild() {
  if !IsDefined(this.m_menuListController) {
    return;
  }
  let selected: Int32 = this.m_menuListController.GetSelectedIndex();
  this.ShowActionsList();
  let count: Int32 = this.m_menuListController.Size();
  if selected >= 0 && count > 0 {
    this.m_menuListController.SetSelectedIndex(Min(selected, count - 1));
  }
}

// Brings the mod's lines up to date. Lines that only changed what they say are rewritten
// where they stand; when their number changed the list is built again, which `allowRebuild`
// forbids while one of the list's own entries is still being carried out.
@addMethod(gameuiMenuItemListGameController)
public func CCRefresh(allowRebuild: Bool) {
  let list: wref<ListController> = this.m_menuListController;
  if !IsDefined(list) {
    return;
  }
  let lines: array<ref<CCMenuLine>> = CCMenu.Lines(this, this.ccMainMenu);
  let items: array<wref<ListItemController>>;
  let count: Int32 = list.Size();
  let i: Int32 = 0;
  while i < count {
    let widget: wref<inkWidget> = list.GetItemAt(i);
    if IsDefined(widget) {
      let item: wref<ListItemController> = widget.GetController() as ListItemController;
      if IsDefined(item) && IsDefined(item.GetData() as CCMenuItemData) {
        ArrayPush(items, item);
      }
    }
    i += 1;
  }
  if ArraySize(items) != ArraySize(lines) {
    if allowRebuild {
      this.CCRebuild();
    }
    return;
  }
  i = 0;
  while i < ArraySize(lines) {
    let data: ref<CCMenuItemData> = items[i].GetData() as CCMenuItemData;
    if !Equals(data.label, lines[i].label) || data.command != lines[i].command {
      data.label = lines[i].label;
      data.command = lines[i].command;
      if inkWidgetRef.IsValid(items[i].m_labelPathRef) {
        inkTextRef.SetText(items[i].m_labelPathRef, lines[i].label);
      }
    }
    i += 1;
  }
}

// Builds and runs the entries. The menus of the game are wrapped further down; everything
// they have in common is here.
//
// The game's lists have little room left: the main menu takes one more line before it runs
// under the expansion banner, the pause menu three before it leaves the screen. So a line
// says the state and is the action at once, and no line is long enough to wrap.
public class CCMenu extends IScriptable {
  // The lines the mod wants in a menu right now. `mainMenu` selects the one line that
  // exists before a save is loaded.
  public static func Lines(controller: ref<gameuiMenuItemListGameController>, mainMenu: Bool) -> array<ref<CCMenuLine>> {
    let lines: array<ref<CCMenuLine>>;
    let ui: ref<CCUiState> = CCUiState.Get();
    if !CC_IsReady() {
      ArrayPush(lines, CCMenuLine.Make(CCText.MenuNotLoaded(), CCMenuCmd_Info()));
      return lines;
    }
    if mainMenu {
      let label: String = CCText.MenuArmOff();
      if ui.intentKind == 1 {
        label = CCText.MenuArmHost();
      } else if ui.intentKind == 2 {
        label = CCText.MenuArmJoin();
      } else if StrLen(ui.note) > 0 {
        label = ui.note;
      }
      ArrayPush(lines, CCMenuLine.Make(label, CCMenuCmd_Cycle()));
      return lines;
    }

    let system: ref<CyberCrossSystem> = CyberCrossSystem.GetInstance(CCMenu.GameOf(controller));
    let state: Int32 = CC_State();
    let players: Uint32 = CC_Stat(CC_STAT_PLAYERS());
    if state == CC_STATE_HOSTING() {
      let friendly: Bool = IsDefined(system) && (system.GetSessionFlags() & CC_SET_FRIENDLY_FIRE()) != 0u;
      // Leaving is the second line in every state that has it: once chosen the list is one
      // line shorter, and what then lies under the pointer must not be the game's own
      // "quit" entry below the mod's lines.
      ArrayPush(lines, CCMenuLine.Make(CCText.MenuCopyInvite(players), CCMenuCmd_CopyInvite()));
      ArrayPush(lines, CCMenuLine.Make(CCText.MenuLeave(), CCMenuCmd_Leave()));
      ArrayPush(lines, CCMenuLine.Make(CCText.MenuFriendlyFire(friendly), CCMenuCmd_FriendlyFire()));
    } else if state == CC_STATE_JOINED() {
      ArrayPush(lines, CCMenuLine.Make(CCText.MenuGoToHost(), CCMenuCmd_GoToHost()));
      ArrayPush(lines, CCMenuLine.Make(CCText.MenuLeaveJoined(players, CC_Stat(CC_STAT_PING_MS())), CCMenuCmd_Leave()));
    } else if state == CC_STATE_CONNECTING() {
      ArrayPush(lines, CCMenuLine.Make(CCText.MenuCancel(), CCMenuCmd_Leave()));
    } else {
      let noted: Bool = StrLen(ui.note) > 0;
      ArrayPush(lines, CCMenuLine.Make(CCText.MenuHost(), CCMenuCmd_Host()));
      ArrayPush(lines, CCMenuLine.Make(noted ? ui.note : CCText.MenuJoin(), CCMenuCmd_Join()));
    }
    return lines;
  }

  // Appends the mod's lines to a list the game has just filled, and starts the timer that
  // keeps them current.
  public static func Populate(controller: ref<gameuiMenuItemListGameController>, list: ref<ListController>, mainMenu: Bool) {
    if !IsDefined(list) {
      return;
    }
    controller.ccMainMenu = mainMenu;
    if mainMenu {
      let ui: ref<CCUiState> = CCUiState.Get();
      ui.mainMenuOpen = true;
      // A session is kept while a save loads. Here the player went back to the main menu
      // instead, and that ends it.
      if ui.kept {
        ui.kept = false;
        if CC_IsReady() && CC_State() != CC_STATE_OFFLINE() {
          CC_Leave();
        }
      }
    }
    let lines: array<ref<CCMenuLine>> = CCMenu.Lines(controller, mainMenu);
    let i: Int32 = 0;
    while i < ArraySize(lines) {
      // The action is one the game's own handlers ignore, so the wrapped original runs
      // unchanged for these entries: the pause menu has no case for QuickLoad and the main
      // menu none for Save.
      let data: ref<CCMenuItemData> = new CCMenuItemData();
      data.label = lines[i].label;
      data.command = lines[i].command;
      data.action = mainMenu ? PauseMenuAction.Save : PauseMenuAction.QuickLoad;
      list.PushData(data);
      i += 1;
    }
    controller.CCArmPulse();
  }

  // One round of the menu's timer. In the pause menu it also keeps the session moving,
  // because nothing else does while the game is paused.
  public static func Pulse(controller: ref<gameuiMenuItemListGameController>) {
    if !controller.ccMainMenu && CC_IsReady() {
      let system: ref<CyberCrossSystem> = CyberCrossSystem.GetInstance(CCMenu.GameOf(controller));
      if IsDefined(system) {
        system.PumpFromMenu();
      }
    }
    controller.CCRefresh(true);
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
    if !IsDefined(data) || !CC_IsReady() {
      return;
    }
    let ui: ref<CCUiState> = CCUiState.Get();
    let command: Int32 = data.command;
    ui.note = "";
    if command == CCMenuCmd_Cycle() {
      CCMenu.CycleIntent(ui);
    } else {
      let system: ref<CyberCrossSystem> = CyberCrossSystem.GetInstance(CCMenu.GameOf(controller));
      if IsDefined(system) {
        CCMenu.RunInGame(system, ui, command);
      }
    }
    // What the line says changes at once; a change of the number of lines waits for the timer.
    controller.CCRefresh(false);
  }

  // The main menu's one line steps through off, host and join.
  private static func CycleIntent(ui: ref<CCUiState>) {
    if ui.intentKind == 0 {
      ui.intentKind = 1;
      ui.intentInvite = "";
    } else if ui.intentKind == 1 {
      let invite: String = CC_ClipboardGet();
      if CCLooksLikeInvite(invite) {
        ui.intentKind = 2;
        ui.intentInvite = invite;
      } else {
        ui.ClearIntent();
        ui.note = CCText.MenuNoInvite();
      }
    } else {
      ui.ClearIntent();
    }
  }

  private static func RunInGame(system: ref<CyberCrossSystem>, ui: ref<CCUiState>, command: Int32) {
    if command == CCMenuCmd_Host() {
      system.Host();
    } else if command == CCMenuCmd_Join() {
      if !CCLooksLikeInvite(CC_ClipboardGet()) {
        ui.note = CCText.MenuNoInvite();
      } else {
        system.JoinFromClipboard();
      }
    } else if command == CCMenuCmd_CopyInvite() {
      system.CopyInvite();
    } else if command == CCMenuCmd_GoToHost() {
      system.TeleportToHost();
    } else if command == CCMenuCmd_Leave() {
      system.Leave();
    } else if command == CCMenuCmd_FriendlyFire() {
      system.SetSessionFlags(system.GetSessionFlags() ^ CC_SET_FRIENDLY_FIRE());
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
  this.CCStopPulse();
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
  CCUiState.Get().mainMenuOpen = false;
  this.CCStopPulse();
  return wrappedMethod();
}
