#ifndef _WIN32
#error This file implements the Windows side of platform.hpp.
#endif

#include "platform.hpp"

#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <Windows.h>

#include "cybercross_core.h"

namespace cybercross::platform
{
namespace
{
const char* WineVersion()
{
    // ntdll exports this only under Wine, which makes it the documented way to tell the
    // two apart without reading the registry.
    const HMODULE ntdll = GetModuleHandleW(L"ntdll.dll");
    if (ntdll == nullptr)
    {
        return nullptr;
    }
    using GetVersion = const char*(__cdecl*)();
    const auto fn = reinterpret_cast<GetVersion>(reinterpret_cast<void*>(GetProcAddress(ntdll, "wine_get_version")));
    return fn != nullptr ? fn() : nullptr;
}

void ModuleAnchor() {}
} // namespace

std::filesystem::path ModuleDirectory()
{
    HMODULE self = nullptr;
    if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                            reinterpret_cast<LPCWSTR>(&ModuleAnchor), &self))
    {
        return {};
    }

    std::wstring buffer(MAX_PATH, L'\0');
    for (;;)
    {
        const DWORD n = GetModuleFileNameW(self, buffer.data(), static_cast<DWORD>(buffer.size()));
        if (n == 0)
        {
            return {};
        }
        if (n < buffer.size())
        {
            buffer.resize(n);
            break;
        }
        if (buffer.size() >= 32768)
        {
            return {};
        }
        buffer.resize(buffer.size() * 2);
    }
    return std::filesystem::path(buffer).parent_path();
}

void* OpenLibrary(const std::filesystem::path& path, std::string& error)
{
    const HMODULE module = LoadLibraryExW(path.c_str(), nullptr, LOAD_WITH_ALTERED_SEARCH_PATH);
    if (module == nullptr)
    {
        error = "LoadLibrary failed with error " + std::to_string(GetLastError());
        return nullptr;
    }
    return module;
}

void* FindSymbol(void* library, const char* name)
{
    return reinterpret_cast<void*>(GetProcAddress(static_cast<HMODULE>(library), name));
}

void CloseLibrary(void* library)
{
    if (library != nullptr)
    {
        FreeLibrary(static_cast<HMODULE>(library));
    }
}

const char* CoreLibraryName()
{
    return "cybercross_core.dll";
}

bool RunningUnderWine()
{
    return WineVersion() != nullptr;
}

std::uint32_t PlatformId()
{
    return RunningUnderWine() ? CC_PLATFORM_LINUX : CC_PLATFORM_WINDOWS;
}

std::string HostDescription()
{
    const char* wine = WineVersion();
    return wine != nullptr ? std::string("wine ") + wine : std::string("windows");
}
} // namespace cybercross::platform
