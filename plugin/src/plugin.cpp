// RED4ext entry points. The plugin's job is small: bring up the core library, register
// the native functions the scripts call, and hand the scripts folder to the loader.
#include "bridge.hpp"
#include "log.hpp"
#include "natives.hpp"
#include "platform.hpp"
#include "text.hpp"

#include <RED4ext/RED4ext.hpp>

#include <cstdint>
#include <string>

namespace
{
using cybercross::Bridge;
using cybercross::CoreStartup;
namespace cclog = cybercross::log;
namespace platform = cybercross::platform;
namespace text = cybercross::text;

// The loader can call Main(Load) more than once on macOS.
bool g_loaded = false;

RED4ext::v1::PluginHandle g_handle = nullptr;
const RED4ext::v1::Sdk* g_sdk = nullptr;

void WriteLog(cclog::Level level, const std::string& line)
{
    if (g_sdk == nullptr || g_sdk->logger == nullptr)
    {
        return;
    }
    const auto* logger = g_sdk->logger;
    const std::string message = "CyberCross: " + line;
    switch (level)
    {
    case cclog::Level::Info:
        logger->Info(g_handle, message.c_str());
        break;
    case cclog::Level::Warn:
        logger->Warn(g_handle, message.c_str());
        break;
    case cclog::Level::Error:
        logger->Error(g_handle, message.c_str());
        break;
    }
}

void RegisterNativeFunctions()
{
    static bool done = false;
    if (!done)
    {
        done = true;
        cybercross::RegisterNatives();
    }
}

// Loads the core and starts it. Any failure is reported once and leaves the bridge
// inert; the natives are still registered so the scripts compile and the game runs.
void StartCore()
{
    const std::filesystem::path pluginDir = platform::ModuleDirectory();
    if (pluginDir.empty())
    {
        cclog::Write(cclog::Level::Error, "cannot find the plugin's own folder; online play is disabled");
        return;
    }

    std::uint32_t patch = 0;
    std::string gameVersion = "unknown";
    if (g_sdk != nullptr && g_sdk->runtime != nullptr)
    {
        const auto& v = *g_sdk->runtime;
        patch = text::GamePatchFromVersion(v.major, v.minor, v.patch);
        gameVersion = std::to_string(v.major) + "." + std::to_string(v.minor) + "." + std::to_string(v.patch);
    }
    if (patch == 0)
    {
        cclog::Write(cclog::Level::Error, "the loader did not report a usable game version (" + gameVersion +
                                          "); online play is disabled");
        return;
    }

    CoreStartup startup;
    startup.library = pluginDir / "lib" / platform::CoreLibraryName();
    startup.dataDir = pluginDir;
    startup.platform = platform::PlatformId();
    startup.gamePatch = patch;
    startup.gameBuild = platform::HostDescription() + ", game " + gameVersion + ", plugin " CYBERCROSS_VERSION_STRING;

    std::string error;
    if (!Bridge::Instance().Start(startup, error))
    {
        cclog::Write(cclog::Level::Error, error + "; online play is disabled");
        return;
    }

    cclog::Write(cclog::Level::Info, "core " + Bridge::Instance().Version() + " started (" + startup.gameBuild + ")");
    Bridge::Instance().Log(2, "plugin loaded: " + startup.gameBuild);
}

// Windows compiles scripts through the loader, which takes folders from plugins. The
// macOS launcher instead stages "<plugin folder>/Scripts" itself before the game
// starts, so adding the folder there as well would risk defining everything twice if a
// future loader build began compiling the paths it is given.
void AddScripts()
{
#ifndef __APPLE__
    if (g_sdk == nullptr || g_sdk->scripts == nullptr || g_sdk->scripts->Add == nullptr)
    {
        return;
    }
    const auto dir = platform::ModuleDirectory() / CYBERCROSS_SCRIPTS_DIRNAME;
    const std::wstring wide = text::ToWide(text::PathToUtf8(dir));
    if (!g_sdk->scripts->Add(g_handle, wide.c_str()))
    {
        cclog::Write(cclog::Level::Warn, "the loader did not accept the scripts folder " + text::PathToUtf8(dir));
    }
#endif
}

void OnLoad(RED4ext::v1::PluginHandle handle, const RED4ext::v1::Sdk* sdk)
{
    if (g_loaded)
    {
        return;
    }
    g_loaded = true;
    g_handle = handle;
    g_sdk = sdk;
    cclog::SetSink(&WriteLog);

    if (auto* rtti = RED4ext::CRTTISystem::Get())
    {
        rtti->AddPostRegisterCallback(&RegisterNativeFunctions);
    }
    else
    {
        cclog::Write(cclog::Level::Error, "the game's type system is not available; the scripts cannot work");
    }

    StartCore();
    AddScripts();
}

void OnUnload()
{
    Bridge::Instance().Stop();
    g_loaded = false;
}
} // namespace

RED4EXT_C_EXPORT bool RED4EXT_CALL Main(RED4ext::v1::PluginHandle aHandle, RED4ext::v1::EMainReason aReason,
                                        const RED4ext::v1::Sdk* aSdk)
{
    switch (aReason)
    {
    case RED4ext::v1::EMainReason::Load:
        OnLoad(aHandle, aSdk);
        break;
    case RED4ext::v1::EMainReason::Unload:
        OnUnload();
        break;
    }
    return true;
}

RED4EXT_C_EXPORT void RED4EXT_CALL Query(RED4ext::v1::PluginInfo* aInfo)
{
    aInfo->name = L"CyberCross";
    aInfo->author = L"CyberCross contributors";
    aInfo->version = RED4EXT_V1_SEMVER(CYBERCROSS_VERSION_MAJOR, CYBERCROSS_VERSION_MINOR, CYBERCROSS_VERSION_PATCH);
    // The macOS loader refuses any other value; the real game-build gate is the core's handshake.
    aInfo->runtime = RED4EXT_V1_RUNTIME_VERSION_INDEPENDENT;
    aInfo->sdk = RED4EXT_V1_SDK_VERSION_CURRENT;
}

RED4EXT_C_EXPORT uint32_t RED4EXT_CALL Supports()
{
    return RED4EXT_API_VERSION_1;
}
