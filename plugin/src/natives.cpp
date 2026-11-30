#include "natives.hpp"

#include "bridge.hpp"
#include "log.hpp"

#include <RED4ext/RED4ext.hpp>

#include <cstddef>
#include <cstdint>
#include <iterator>
#include <string>
#include <tuple>
#include <type_traits>
#include <utility>

namespace cybercross
{
namespace
{
// ---- Mapping between C++ types and script types ----------------------------------
//
// Only the types the contract allows appear here. A function that uses any other type
// does not compile, which keeps the surface the scripts rely on small and explicit.
//   Slot  - what the game's stack reader fills in for a parameter
//   Out   - what the game hands us to write a return value into
//   Name  - the script type name

template<typename T>
struct ScriptType;

template<>
struct ScriptType<bool>
{
    using Slot = bool;
    using Out = bool;
    static constexpr const char* Name = "Bool";
    static bool Take(Slot& s)
    {
        return s;
    }
    static void Put(Out& out, bool v)
    {
        out = v;
    }
};

template<>
struct ScriptType<std::int32_t>
{
    using Slot = std::int32_t;
    using Out = std::int32_t;
    static constexpr const char* Name = "Int32";
    static std::int32_t Take(Slot& s)
    {
        return s;
    }
    static void Put(Out& out, std::int32_t v)
    {
        out = v;
    }
};

template<>
struct ScriptType<std::uint32_t>
{
    using Slot = std::uint32_t;
    using Out = std::uint32_t;
    static constexpr const char* Name = "Uint32";
    static std::uint32_t Take(Slot& s)
    {
        return s;
    }
    static void Put(Out& out, std::uint32_t v)
    {
        out = v;
    }
};

template<>
struct ScriptType<std::uint64_t>
{
    using Slot = std::uint64_t;
    using Out = std::uint64_t;
    static constexpr const char* Name = "Uint64";
    static std::uint64_t Take(Slot& s)
    {
        return s;
    }
    static void Put(Out& out, std::uint64_t v)
    {
        out = v;
    }
};

template<>
struct ScriptType<float>
{
    using Slot = float;
    using Out = float;
    static constexpr const char* Name = "Float";
    static float Take(Slot& s)
    {
        return s;
    }
    static void Put(Out& out, float v)
    {
        out = v;
    }
};

template<>
struct ScriptType<std::string>
{
    using Slot = RED4ext::CString;
    using Out = RED4ext::CString;
    static constexpr const char* Name = "String";
    static std::string Take(Slot& s)
    {
        return std::string(s.c_str(), s.Length());
    }
    static void Put(Out& out, const std::string& v)
    {
        out = RED4ext::CString(v.data(), static_cast<std::uint32_t>(v.size()));
    }
};

template<>
struct ScriptType<RED4ext::TweakDBID>
{
    using Out = RED4ext::TweakDBID;
    static constexpr const char* Name = "TweakDBID";
    static void Put(Out& out, const RED4ext::TweakDBID& v)
    {
        out = v;
    }
};

// ---- Describing a C++ function as a native -----------------------------------------

// The bridge methods are const and take strings by reference; the script side sees
// values. Decay turns `const std::string&` into the key used by ScriptType.
template<typename T>
using Plain = std::remove_cv_t<std::remove_reference_t<T>>;

template<auto Fn>
struct Signature;

template<typename R, typename... A, R (Bridge::*Fn)(A...) const>
struct Signature<Fn>
{
    using Return = R;
    using Params = std::tuple<Plain<A>...>;
    static R Call(A... args)
    {
        return (Bridge::Instance().*Fn)(args...);
    }
};

template<typename R, typename... A, R (*Fn)(A...)>
struct Signature<Fn>
{
    using Return = R;
    using Params = std::tuple<Plain<A>...>;
    static R Call(A... args)
    {
        return Fn(args...);
    }
};

template<typename R>
struct OutPointer
{
    using type = typename ScriptType<R>::Out*;
};

template<>
struct OutPointer<void>
{
    using type = void*;
};

template<auto Fn>
struct Native
{
    using Sig = Signature<Fn>;
    using R = typename Sig::Return;
    using Params = typename Sig::Params;
    using OutPtr = typename OutPointer<R>::type;

    // The shape every script native has: context, frame, return slot, unused.
    static void Handler(RED4ext::IScriptable*, RED4ext::CStackFrame* frame, OutPtr out, int64_t)
    {
        Run(frame, out, std::make_index_sequence<std::tuple_size_v<Params>>{});
    }

    template<std::size_t... I>
    static void Run(RED4ext::CStackFrame* frame, OutPtr out, std::index_sequence<I...>)
    {
        std::tuple<typename ScriptType<std::tuple_element_t<I, Params>>::Slot...> slots{};
        // Parameters must be consumed in declaration order, and all of them, or the
        // frame is left in the middle of the call's bytecode.
        (RED4ext::GetParameter(frame, &std::get<I>(slots)), ...);
        frame->code++; // skip ParamEnd

        try
        {
            if constexpr (std::is_void_v<R>)
            {
                Sig::Call(ScriptType<std::tuple_element_t<I, Params>>::Take(std::get<I>(slots))...);
            }
            else
            {
                R result = Sig::Call(ScriptType<std::tuple_element_t<I, Params>>::Take(std::get<I>(slots))...);
                if (out != nullptr)
                {
                    ScriptType<R>::Put(*out, result);
                }
            }
        }
        catch (...)
        {
            // Nothing may unwind into the game; hand back an empty result instead.
            if constexpr (!std::is_void_v<R>)
            {
                if (out != nullptr)
                {
                    ScriptType<R>::Put(*out, R{});
                }
            }
        }
    }

    // Fills in the return type and parameter types. The script declaration wins when
    // it is compiled, but describing the function keeps the RTTI complete if it is
    // looked up before then.
    static void Describe(RED4ext::CGlobalFunction* func)
    {
        static constexpr const char* kArgNames[] = {"a0", "a1", "a2", "a3", "a4", "a5"};
        static_assert(std::tuple_size_v<Params> <= std::size(kArgNames), "add more parameter names");

        if constexpr (!std::is_void_v<R>)
        {
            func->SetReturnType(ScriptType<R>::Name);
        }
        [[maybe_unused]] std::size_t index = 0;
        std::apply([&](auto... p) { (func->AddParam(ScriptType<decltype(p)>::Name, kArgNames[index++]), ...); },
                   Params{});
    }
};

// Reinterprets the 64-bit number used on the network as a TweakDB id. The 64 bits are the
// same in the SDK for Windows and for macOS (32-bit hash, 8-bit length, 24-bit offset).
RED4ext::TweakDBID ToTDBID(std::uint64_t value)
{
    RED4ext::TweakDBID id;
    id.value = value;
    return id;
}

// ---- The table -----------------------------------------------------------------------

template<auto Fn>
void Add(RED4ext::CRTTISystem* rtti, const char* name)
{
    auto* func = RED4ext::CGlobalFunction::Create(name, name, &Native<Fn>::Handler);
    if (func == nullptr)
    {
        log::Write(log::Level::Error, std::string("could not create the native function ") + name);
        return;
    }

    RED4ext::CBaseFunction::Flags flags{};
    flags.isNative = true;
    flags.isStatic = true;
    func->flags = flags;

    Native<Fn>::Describe(func);
    rtti->RegisterFunction(func);
}
} // namespace

void RegisterNatives()
{
    auto* rtti = RED4ext::CRTTISystem::Get();
    if (rtti == nullptr)
    {
        log::Write(log::Level::Error, "the game's type system is not available; no native functions registered");
        return;
    }

    // One line per native; keep in step with mod/scripts/Native.reds.
    Add<&Bridge::IsReady>(rtti, "CC_IsReady");
    Add<&Bridge::Version>(rtti, "CC_Version");

    Add<&Bridge::ConfigGet>(rtti, "CC_ConfigGet");
    Add<&Bridge::ConfigSet>(rtti, "CC_ConfigSet");

    Add<&Bridge::Host>(rtti, "CC_Host");
    Add<&Bridge::Join>(rtti, "CC_Join");
    Add<&Bridge::Leave>(rtti, "CC_Leave");
    Add<&Bridge::State>(rtti, "CC_State");
    Add<&Bridge::LastError>(rtti, "CC_LastError");
    Add<&Bridge::ErrorText>(rtti, "CC_ErrorText");
    Add<&Bridge::Invite>(rtti, "CC_Invite");
    Add<&Bridge::LocalId>(rtti, "CC_LocalId");
    Add<&Bridge::Stat>(rtti, "CC_Stat");

    Add<&Bridge::Frame>(rtti, "CC_Frame");

    Add<&Bridge::LocalF32>(rtti, "CC_LocalF32");
    Add<&Bridge::LocalU32>(rtti, "CC_LocalU32");
    Add<&Bridge::LocalU64>(rtti, "CC_LocalU64");
    Add<&Bridge::LocalCommit>(rtti, "CC_LocalCommit");

    Add<&Bridge::RemoteCount>(rtti, "CC_RemoteCount");
    Add<&Bridge::RemoteIdAt>(rtti, "CC_RemoteIdAt");
    Add<&Bridge::RemoteSelect>(rtti, "CC_RemoteSelect");
    Add<&Bridge::RemoteF32>(rtti, "CC_RemoteF32");
    Add<&Bridge::RemoteU32>(rtti, "CC_RemoteU32");
    Add<&Bridge::RemoteU64>(rtti, "CC_RemoteU64");
    Add<&Bridge::RemoteStr>(rtti, "CC_RemoteStr");

    Add<&Bridge::EventNext>(rtti, "CC_EventNext");
    Add<&Bridge::EventU32>(rtti, "CC_EventU32");
    Add<&Bridge::EventU64>(rtti, "CC_EventU64");
    Add<&Bridge::EventF32>(rtti, "CC_EventF32");
    Add<&Bridge::EventStr>(rtti, "CC_EventStr");

    Add<&Bridge::SendBegin>(rtti, "CC_SendBegin");
    Add<&Bridge::SendU32>(rtti, "CC_SendU32");
    Add<&Bridge::SendU64>(rtti, "CC_SendU64");
    Add<&Bridge::SendF32>(rtti, "CC_SendF32");
    Add<&Bridge::SendStr>(rtti, "CC_SendStr");
    Add<&Bridge::SendCommit>(rtti, "CC_SendCommit");

    Add<&Bridge::ClipboardGet>(rtti, "CC_ClipboardGet");
    Add<&Bridge::ClipboardSet>(rtti, "CC_ClipboardSet");
    Add<&Bridge::Log>(rtti, "CC_Log");

    Add<&ToTDBID>(rtti, "CC_ToTDBID");
}
} // namespace cybercross
