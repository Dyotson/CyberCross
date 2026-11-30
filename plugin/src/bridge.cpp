#include "bridge.hpp"

#include "platform.hpp"
#include "text.hpp"

#include <utility>

namespace cybercross
{
namespace
{
// Calls a core function when the core runs, otherwise returns a value-initialised
// result (zero, false, or nothing for void).
template<typename R, typename... P, typename... A>
R Forward(bool ready, const CoreApi& api, R (*CoreApi::*fn)(P...), A&&... args)
{
    if (!ready)
    {
        return R();
    }
    return (api.*fn)(std::forward<A>(args)...);
}
} // namespace

Bridge& Bridge::Instance()
{
    static Bridge instance;
    return instance;
}

bool Bridge::Start(const CoreStartup& startup, std::string& error)
{
    if (ready_)
    {
        return true;
    }

    std::string reason;
    void* library = platform::OpenLibrary(startup.library, reason);
    if (library == nullptr)
    {
        error = "cannot load " + text::PathToUtf8(startup.library) + ": " + reason;
        return false;
    }

    CoreApi api;
    if (!api.Resolve(library, reason))
    {
        platform::CloseLibrary(library);
        error = reason;
        return false;
    }

    const std::uint32_t abi = api.cc_abi_version();
    if (abi != CC_ABI_VERSION)
    {
        platform::CloseLibrary(library);
        error = "the core library speaks interface version " + std::to_string(abi) + ", the plugin expects " +
                std::to_string(CC_ABI_VERSION);
        return false;
    }

    const std::string dataDir = text::PathToUtf8(startup.dataDir);
    const std::int32_t code = api.cc_init(dataDir.c_str(), startup.platform, startup.gamePatch, startup.gameBuild.c_str());
    if (code != CC_OK)
    {
        std::string detail = "code " + std::to_string(code);
        const std::string known = text::ReadCoreString(
            [&](char* buf, std::uint32_t cap) { return api.cc_error_text(code, buf, cap); });
        if (!known.empty())
        {
            detail += " (" + known + ")";
        }
        platform::CloseLibrary(library);
        error = "cc_init failed with " + detail;
        return false;
    }

    api_ = api;
    library_ = library;
    ready_ = true;
    return true;
}

void Bridge::Stop()
{
    if (library_ == nullptr)
    {
        return;
    }
    // Clear the flag first so nothing reaches into the library while it is going away.
    ready_ = false;
    api_.cc_shutdown();
    platform::CloseLibrary(library_);
    library_ = nullptr;
    api_ = CoreApi{};
}

std::string Bridge::Version() const
{
    if (!ready_)
    {
        return {};
    }
    return text::ReadCoreString([&](char* b, std::uint32_t c) { return api_.cc_version(b, c); });
}

std::string Bridge::ConfigGet(const std::string& key) const
{
    if (!ready_)
    {
        return {};
    }
    return text::ReadCoreString([&](char* b, std::uint32_t c) { return api_.cc_config_get(key.c_str(), b, c); });
}

std::int32_t Bridge::ConfigSet(const std::string& key, const std::string& value) const
{
    if (!ready_)
    {
        return 0;
    }
    return api_.cc_config_set(key.c_str(), value.c_str());
}

std::int32_t Bridge::Host() const
{
    return Forward(ready_, api_, &CoreApi::cc_host);
}

std::int32_t Bridge::Join(const std::string& invite) const
{
    return ready_ ? api_.cc_join(invite.c_str()) : 0;
}

void Bridge::Leave() const
{
    Forward(ready_, api_, &CoreApi::cc_leave);
}

std::int32_t Bridge::State() const
{
    return Forward(ready_, api_, &CoreApi::cc_state);
}

std::int32_t Bridge::LastError() const
{
    return Forward(ready_, api_, &CoreApi::cc_last_error);
}

std::string Bridge::ErrorText(std::int32_t code) const
{
    if (!ready_)
    {
        return {};
    }
    return text::ReadCoreString([&](char* b, std::uint32_t c) { return api_.cc_error_text(code, b, c); });
}

std::string Bridge::Invite() const
{
    if (!ready_)
    {
        return {};
    }
    return text::ReadCoreString([&](char* b, std::uint32_t c) { return api_.cc_invite(b, c); });
}

std::uint32_t Bridge::LocalId() const
{
    return Forward(ready_, api_, &CoreApi::cc_local_id);
}

std::uint32_t Bridge::Stat(std::uint32_t which) const
{
    return Forward(ready_, api_, &CoreApi::cc_stat_u32, which);
}

std::uint32_t Bridge::Frame(float dt) const
{
    return Forward(ready_, api_, &CoreApi::cc_frame, dt);
}

void Bridge::LocalF32(std::uint32_t field, float value) const
{
    Forward(ready_, api_, &CoreApi::cc_local_f32, field, value);
}

void Bridge::LocalU32(std::uint32_t field, std::uint32_t value) const
{
    Forward(ready_, api_, &CoreApi::cc_local_u32, field, value);
}

void Bridge::LocalU64(std::uint32_t field, std::uint64_t value) const
{
    Forward(ready_, api_, &CoreApi::cc_local_u64, field, value);
}

void Bridge::LocalCommit() const
{
    Forward(ready_, api_, &CoreApi::cc_local_commit);
}

std::uint32_t Bridge::RemoteCount() const
{
    return Forward(ready_, api_, &CoreApi::cc_remote_count);
}

std::uint32_t Bridge::RemoteIdAt(std::uint32_t index) const
{
    return Forward(ready_, api_, &CoreApi::cc_remote_id_at, index);
}

bool Bridge::RemoteSelect(std::uint32_t id) const
{
    return Forward(ready_, api_, &CoreApi::cc_remote_select, id) != 0;
}

float Bridge::RemoteF32(std::uint32_t field) const
{
    return Forward(ready_, api_, &CoreApi::cc_remote_f32, field);
}

std::uint32_t Bridge::RemoteU32(std::uint32_t field) const
{
    return Forward(ready_, api_, &CoreApi::cc_remote_u32, field);
}

std::uint64_t Bridge::RemoteU64(std::uint32_t field) const
{
    return Forward(ready_, api_, &CoreApi::cc_remote_u64, field);
}

std::string Bridge::RemoteStr(std::uint32_t field) const
{
    if (!ready_)
    {
        return {};
    }
    return text::ReadCoreString([&](char* b, std::uint32_t c) { return api_.cc_remote_str(field, b, c); });
}

std::int32_t Bridge::EventNext() const
{
    return Forward(ready_, api_, &CoreApi::cc_event_next);
}

std::uint32_t Bridge::EventU32(std::uint32_t slot) const
{
    return Forward(ready_, api_, &CoreApi::cc_event_u32, slot);
}

std::uint64_t Bridge::EventU64(std::uint32_t slot) const
{
    return Forward(ready_, api_, &CoreApi::cc_event_u64, slot);
}

float Bridge::EventF32(std::uint32_t slot) const
{
    return Forward(ready_, api_, &CoreApi::cc_event_f32, slot);
}

std::string Bridge::EventStr() const
{
    if (!ready_)
    {
        return {};
    }
    return text::ReadCoreString([&](char* b, std::uint32_t c) { return api_.cc_event_str(b, c); });
}

void Bridge::SendBegin(std::int32_t type) const
{
    Forward(ready_, api_, &CoreApi::cc_send_begin, type);
}

void Bridge::SendU32(std::uint32_t slot, std::uint32_t value) const
{
    Forward(ready_, api_, &CoreApi::cc_send_u32, slot, value);
}

void Bridge::SendU64(std::uint32_t slot, std::uint64_t value) const
{
    Forward(ready_, api_, &CoreApi::cc_send_u64, slot, value);
}

void Bridge::SendF32(std::uint32_t slot, float value) const
{
    Forward(ready_, api_, &CoreApi::cc_send_f32, slot, value);
}

void Bridge::SendStr(const std::string& text) const
{
    if (ready_)
    {
        api_.cc_send_str(text.c_str());
    }
}

std::int32_t Bridge::SendCommit() const
{
    return Forward(ready_, api_, &CoreApi::cc_send_commit);
}

std::string Bridge::ClipboardGet() const
{
    if (!ready_)
    {
        return {};
    }
    return text::ReadCoreString([&](char* b, std::uint32_t c) { return api_.cc_clipboard_get(b, c); });
}

std::int32_t Bridge::ClipboardSet(const std::string& text) const
{
    return ready_ ? api_.cc_clipboard_set(text.c_str()) : 0;
}

void Bridge::Log(std::uint32_t level, const std::string& text) const
{
    if (ready_)
    {
        api_.cc_log(level, text.c_str());
    }
}
} // namespace cybercross
