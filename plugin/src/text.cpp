#include "text.hpp"

namespace cybercross::text
{
namespace
{
constexpr char32_t kReplacement = 0xFFFD;

// Decodes one code point; advances `i`. Rejects overlongs, surrogates and values past U+10FFFF.
char32_t DecodeUtf8(std::string_view s, std::size_t& i)
{
    const auto b0 = static_cast<unsigned char>(s[i]);
    std::size_t extra = 0;
    char32_t cp = 0;
    char32_t min = 0;
    if (b0 < 0x80)
    {
        ++i;
        return b0;
    }
    if (b0 >= 0xC2 && b0 <= 0xDF)
    {
        extra = 1;
        cp = b0 & 0x1Fu;
        min = 0x80;
    }
    else if (b0 >= 0xE0 && b0 <= 0xEF)
    {
        extra = 2;
        cp = b0 & 0x0Fu;
        min = 0x800;
    }
    else if (b0 >= 0xF0 && b0 <= 0xF4)
    {
        extra = 3;
        cp = b0 & 0x07u;
        min = 0x10000;
    }
    else
    {
        ++i;
        return kReplacement;
    }

    std::size_t j = i + 1;
    for (std::size_t k = 0; k < extra; ++k, ++j)
    {
        if (j >= s.size() || (static_cast<unsigned char>(s[j]) & 0xC0u) != 0x80u)
        {
            i = j;
            return kReplacement;
        }
        cp = (cp << 6) | (static_cast<unsigned char>(s[j]) & 0x3Fu);
    }
    i = j;
    if (cp < min || cp > 0x10FFFF || (cp >= 0xD800 && cp <= 0xDFFF))
    {
        return kReplacement;
    }
    return cp;
}

void AppendUtf8(std::string& out, char32_t cp)
{
    if (cp < 0x80)
    {
        out.push_back(static_cast<char>(cp));
    }
    else if (cp < 0x800)
    {
        out.push_back(static_cast<char>(0xC0 | (cp >> 6)));
        out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
    }
    else if (cp < 0x10000)
    {
        out.push_back(static_cast<char>(0xE0 | (cp >> 12)));
        out.push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3F)));
        out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
    }
    else
    {
        out.push_back(static_cast<char>(0xF0 | (cp >> 18)));
        out.push_back(static_cast<char>(0x80 | ((cp >> 12) & 0x3F)));
        out.push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3F)));
        out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
    }
}

constexpr bool kWideIsUtf16 = sizeof(wchar_t) == 2;
} // namespace

std::wstring ToWide(std::string_view utf8)
{
    std::wstring out;
    out.reserve(utf8.size());
    for (std::size_t i = 0; i < utf8.size();)
    {
        const char32_t cp = DecodeUtf8(utf8, i);
        if (kWideIsUtf16 && cp >= 0x10000)
        {
            const char32_t v = cp - 0x10000;
            out.push_back(static_cast<wchar_t>(0xD800 + (v >> 10)));
            out.push_back(static_cast<wchar_t>(0xDC00 + (v & 0x3FF)));
        }
        else
        {
            out.push_back(static_cast<wchar_t>(cp));
        }
    }
    return out;
}

std::string ToUtf8(std::wstring_view wide)
{
    std::string out;
    out.reserve(wide.size());
    for (std::size_t i = 0; i < wide.size(); ++i)
    {
        auto cp = static_cast<char32_t>(static_cast<std::make_unsigned_t<wchar_t>>(wide[i]));
        if (kWideIsUtf16 && cp >= 0xD800 && cp <= 0xDBFF)
        {
            if (i + 1 < wide.size())
            {
                const auto lo = static_cast<char32_t>(static_cast<std::make_unsigned_t<wchar_t>>(wide[i + 1]));
                if (lo >= 0xDC00 && lo <= 0xDFFF)
                {
                    cp = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                    ++i;
                }
                else
                {
                    cp = kReplacement;
                }
            }
            else
            {
                cp = kReplacement;
            }
        }
        else if ((cp >= 0xD800 && cp <= 0xDFFF) || cp > 0x10FFFF)
        {
            cp = kReplacement;
        }
        AppendUtf8(out, cp);
    }
    return out;
}

std::string PathToUtf8(const std::filesystem::path& path)
{
    const auto u8 = path.u8string();
    return std::string(u8.begin(), u8.end());
}

std::uint32_t GamePatchFromVersion(std::uint32_t major, std::uint32_t minor, std::uint32_t patch)
{
    if (major == 0 || major > 9 || minor > 9 || patch > 9)
    {
        return 0;
    }
    return major * 1000 + minor * 100 + patch * 10;
}
} // namespace cybercross::text
