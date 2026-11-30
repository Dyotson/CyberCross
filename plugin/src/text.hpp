// String helpers shared by the parts of the plugin that do not depend on the game SDK.
#pragma once

#include <cstddef>
#include <cstdint>
#include <filesystem>
#include <string>
#include <string_view>
#include <type_traits>

namespace cybercross::text
{
/// Largest string accepted from the core. A bound keeps a faulty length from turning
/// into a multi-gigabyte allocation on the game thread.
inline constexpr std::uint32_t kMaxCoreString = 16u * 1024u * 1024u;

/// Converts UTF-8 to the platform's wide string (UTF-16 on Windows, UTF-32 elsewhere).
/// Invalid sequences become U+FFFD.
std::wstring ToWide(std::string_view utf8);

/// Converts a wide string back to UTF-8. Unpaired surrogates become U+FFFD.
std::string ToUtf8(std::wstring_view wide);

/// The UTF-8 form of a filesystem path, independent of the platform's native encoding.
std::string PathToUtf8(const std::filesystem::path& path);

/// Maps the product version the loader reports (2, 5, 0 for patch 2.5) to the number
/// the core expects: the content patch times 1000 (2500). CD Projekt RED writes patch
/// "2.13" as 2.1.3, so minor and patch are the next two decimal digits. Returns 0 when
/// the version is empty or out of range.
std::uint32_t GamePatchFromVersion(std::uint32_t major, std::uint32_t minor, std::uint32_t patch);

/// Reads a string from a core function that follows the "returns the full length"
/// convention: first into a small stack buffer, and again into a heap buffer when the
/// text did not fit. `call(buf, cap)` must return the full length without the NUL.
template<typename Call>
std::string ReadCoreString(Call&& call)
{
    char small[512];
    const std::uint32_t full = call(small, static_cast<std::uint32_t>(sizeof(small)));
    if (full < sizeof(small))
    {
        return std::string(small, full);
    }

    const std::uint32_t wanted = full > kMaxCoreString ? kMaxCoreString : full;
    std::string big(static_cast<std::size_t>(wanted) + 1, '\0');
    const std::uint32_t again = call(big.data(), wanted + 1);
    // The text can change between the two calls (clipboard, event queue); never trust
    // the second length beyond what the buffer holds.
    big.resize(again < wanted ? again : wanted);
    return big;
}
} // namespace cybercross::text
