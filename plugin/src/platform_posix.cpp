#ifdef _WIN32
#error This file implements the macOS side of platform.hpp (and Linux for the tests).
#endif

#include "platform.hpp"

#include "cybercross_core.h"

#include <dlfcn.h>

namespace cybercross::platform
{
namespace
{
void ModuleAnchor() {}
} // namespace

std::filesystem::path ModuleDirectory()
{
    Dl_info info{};
    if (dladdr(reinterpret_cast<const void*>(&ModuleAnchor), &info) == 0 || info.dli_fname == nullptr)
    {
        return {};
    }
    std::error_code ec;
    auto resolved = std::filesystem::canonical(info.dli_fname, ec);
    return (ec ? std::filesystem::path(info.dli_fname) : resolved).parent_path();
}

void* OpenLibrary(const std::filesystem::path& path, std::string& error)
{
    // RTLD_LOCAL: the core's symbols must not leak into the game's global namespace.
    void* handle = dlopen(path.c_str(), RTLD_NOW | RTLD_LOCAL);
    if (handle == nullptr)
    {
        const char* reason = dlerror();
        error = reason != nullptr ? reason : "dlopen failed";
    }
    return handle;
}

void* FindSymbol(void* library, const char* name)
{
    return dlsym(library, name);
}

void CloseLibrary(void* library)
{
    if (library != nullptr)
    {
        dlclose(library);
    }
}

const char* CoreLibraryName()
{
#if defined(__APPLE__)
    return "libcybercross_core.dylib";
#else
    return "libcybercross_core.so";
#endif
}

bool RunningUnderWine()
{
    return false;
}

std::uint32_t PlatformId()
{
#if defined(__APPLE__)
    return CC_PLATFORM_MACOS;
#else
    // Only reached by the test build; the plugin itself is not built for Linux.
    return CC_PLATFORM_HEADLESS;
#endif
}

std::string HostDescription()
{
#if defined(__APPLE__)
    return "macos";
#else
    return "headless";
#endif
}
} // namespace cybercross::platform
