// Owns the loaded core library and gives each native function a safe counterpart: when
// the core is not running, every call returns zero or an empty string.
#pragma once

#include "core_api.hpp"

#include <cstdint>
#include <filesystem>
#include <string>

namespace cybercross
{
/// Parameters for starting the core.
struct CoreStartup
{
    std::filesystem::path library; ///< Absolute path of the core library.
    std::filesystem::path dataDir; ///< Directory for cybercross.cfg and cybercross.log.
    std::uint32_t platform = 0;    ///< CC_PLATFORM_*.
    std::uint32_t gamePatch = 0;   ///< Content patch times 1000.
    std::string gameBuild;         ///< Platform build string.
};

/// Bridge between the game's native functions and the core. Everything here runs on the
/// game thread, as the core requires.
class Bridge
{
public:
    /// The single instance used by the registered natives.
    static Bridge& Instance();

    /// Loads the library, checks its interface version and calls cc_init. Returns false
    /// and fills `error` on any failure, leaving the bridge inert.
    bool Start(const CoreStartup& startup, std::string& error);

    /// Calls cc_shutdown and unloads the library. Safe to call when not started.
    void Stop();

    /// True once the core has started.
    bool IsReady() const
    {
        return ready_;
    }

    std::string Version() const;

    std::string ConfigGet(const std::string& key) const;
    std::int32_t ConfigSet(const std::string& key, const std::string& value) const;

    std::int32_t Host() const;
    std::int32_t Join(const std::string& invite) const;
    void Leave() const;
    std::int32_t State() const;
    std::int32_t LastError() const;
    std::string ErrorText(std::int32_t code) const;
    std::string Invite() const;
    std::uint32_t LocalId() const;
    std::uint32_t Stat(std::uint32_t which) const;

    std::uint32_t Frame(float dt) const;

    void LocalF32(std::uint32_t field, float value) const;
    void LocalU32(std::uint32_t field, std::uint32_t value) const;
    void LocalU64(std::uint32_t field, std::uint64_t value) const;
    void LocalCommit() const;

    std::uint32_t RemoteCount() const;
    std::uint32_t RemoteIdAt(std::uint32_t index) const;
    bool RemoteSelect(std::uint32_t id) const;
    float RemoteF32(std::uint32_t field) const;
    std::uint32_t RemoteU32(std::uint32_t field) const;
    std::uint64_t RemoteU64(std::uint32_t field) const;
    std::string RemoteStr(std::uint32_t field) const;

    std::int32_t EventNext() const;
    std::uint32_t EventU32(std::uint32_t slot) const;
    std::uint64_t EventU64(std::uint32_t slot) const;
    float EventF32(std::uint32_t slot) const;
    std::string EventStr() const;

    void SendBegin(std::int32_t type) const;
    void SendU32(std::uint32_t slot, std::uint32_t value) const;
    void SendU64(std::uint32_t slot, std::uint64_t value) const;
    void SendF32(std::uint32_t slot, float value) const;
    void SendStr(const std::string& text) const;
    std::int32_t SendCommit() const;

    std::string ClipboardGet() const;
    std::int32_t ClipboardSet(const std::string& text) const;
    void Log(std::uint32_t level, const std::string& text) const;

private:
    CoreApi api_;
    void* library_ = nullptr;
    bool ready_ = false;
};
} // namespace cybercross
