// Functions implemented by the CyberCross plugin. Each one forwards to the function of
// the same purpose in the core library (crates/cc-ffi/include/cybercross_core.h), which
// documents the behaviour, the field ids and the event layouts.
//
// These declarations and the plugin's registrations must match exactly: name, parameter
// order, parameter types and return type.
//
// They are declared at global scope on purpose. Inside a module the compiler stores a
// native under its qualified name ("Some.Module.CC_IsReady"), while the plugin registers
// the bare name, and the game binds the two by name. The CC_ prefix keeps them apart
// from everything else.

// True once the plugin has loaded the core and the core has started.
public native func CC_IsReady() -> Bool
public native func CC_Version() -> String

public native func CC_ConfigGet(key: String) -> String
public native func CC_ConfigSet(key: String, value: String) -> Int32

public native func CC_Host() -> Int32
public native func CC_Join(invite: String) -> Int32
public native func CC_Leave() -> Void
public native func CC_State() -> Int32
public native func CC_LastError() -> Int32
public native func CC_ErrorText(code: Int32) -> String
public native func CC_Invite() -> String
public native func CC_LocalId() -> Uint32
public native func CC_Stat(which: Uint32) -> Uint32

public native func CC_Frame(dt: Float) -> Uint32

public native func CC_LocalF32(field: Uint32, value: Float) -> Void
public native func CC_LocalU32(field: Uint32, value: Uint32) -> Void
public native func CC_LocalU64(field: Uint32, value: Uint64) -> Void
public native func CC_LocalCommit() -> Void

public native func CC_RemoteCount() -> Uint32
public native func CC_RemoteIdAt(index: Uint32) -> Uint32
public native func CC_RemoteSelect(id: Uint32) -> Bool
public native func CC_RemoteF32(field: Uint32) -> Float
public native func CC_RemoteU32(field: Uint32) -> Uint32
public native func CC_RemoteU64(field: Uint32) -> Uint64
public native func CC_RemoteStr(field: Uint32) -> String

public native func CC_EventNext() -> Int32
public native func CC_EventU32(slot: Uint32) -> Uint32
public native func CC_EventU64(slot: Uint32) -> Uint64
public native func CC_EventF32(slot: Uint32) -> Float
public native func CC_EventStr() -> String

public native func CC_SendBegin(type: Int32) -> Void
public native func CC_SendU32(slot: Uint32, value: Uint32) -> Void
public native func CC_SendU64(slot: Uint32, value: Uint64) -> Void
public native func CC_SendF32(slot: Uint32, value: Float) -> Void
public native func CC_SendStr(text: String) -> Void
public native func CC_SendCommit() -> Int32

public native func CC_ClipboardGet() -> String
public native func CC_ClipboardSet(text: String) -> Int32
public native func CC_Log(level: Uint32, text: String) -> Void

// Turns the 64-bit number used on the network back into a TweakDB id. The reverse
// direction is the game's own TDBID.ToNumber.
public native func CC_ToTDBID(value: Uint64) -> TweakDBID
