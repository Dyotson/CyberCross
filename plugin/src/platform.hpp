// The few places where Windows and macOS differ. Everything else in the plugin is shared.
#pragma once

#include <cstdint>
#include <filesystem>
#include <string>

namespace cybercross::platform
{
/// Directory that contains this plugin's own library file.
std::filesystem::path ModuleDirectory();

/// Opens a dynamic library by absolute path, resolving its own dependencies from its
/// own directory. Returns nullptr and fills `error` on failure.
void* OpenLibrary(const std::filesystem::path& path, std::string& error);

/// Address of an exported symbol, or nullptr.
void* FindSymbol(void* library, const char* name);

/// Releases a library opened with OpenLibrary.
void CloseLibrary(void* library);

/// File name of the core library for this platform, without a directory.
const char* CoreLibraryName();

/// True when the Windows build runs under Wine or Proton.
bool RunningUnderWine();

/// The CC_PLATFORM_* value to report to the core.
std::uint32_t PlatformId();

/// Short description of the host for the build string, for example "windows" or "wine 9.0".
std::string HostDescription();
} // namespace cybercross::platform
