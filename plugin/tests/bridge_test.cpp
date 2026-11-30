// Exercises everything in the plugin that does not need the game: string helpers, the
// function table and the bridge, against a stub core library.
#include "bridge.hpp"
#include "platform.hpp"
#include "text.hpp"

#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <string>

namespace
{
int g_failures = 0;

void Check(bool ok, const char* expr, int line)
{
    if (!ok)
    {
        std::fprintf(stderr, "FAILED line %d: %s\n", line, expr);
        ++g_failures;
    }
}

#define CHECK(expr) Check((expr), #expr, __LINE__)

using cybercross::Bridge;
using cybercross::CoreStartup;
namespace text = cybercross::text;

void TestText()
{
    CHECK(text::GamePatchFromVersion(2, 5, 0) == 2500);
    CHECK(text::GamePatchFromVersion(2, 1, 3) == 2130);
    CHECK(text::GamePatchFromVersion(0, 0, 0) == 0);
    CHECK(text::GamePatchFromVersion(2, 12, 0) == 0);

    const std::string mixed = "a\xC3\xA9\xE2\x82\xAC\xF0\x9F\x98\x80z";
    CHECK(text::ToUtf8(text::ToWide(mixed)) == mixed);
    CHECK(text::ToWide("\xF0\x9F\x98\x80").size() == (sizeof(wchar_t) == 2 ? 2u : 1u));
    // A lone continuation byte and a truncated sequence both become U+FFFD.
    CHECK(text::ToUtf8(text::ToWide("a\x80z")) == "a\xEF\xBF\xBDz");
    CHECK(text::ToUtf8(text::ToWide("\xE2\x82")) == "\xEF\xBF\xBD");
    // An overlong encoding of '/' must not decode to '/'.
    CHECK(text::ToWide("\xC0\xAF").find(L'/') == std::wstring::npos);
    CHECK(text::PathToUtf8(std::filesystem::path("/tmp/x")) == "/tmp/x");

    auto exact = [](std::size_t length) {
        return text::ReadCoreString([&](char* buf, std::uint32_t cap) {
            const std::string s(length, 'k');
            if (buf != nullptr && cap > 0)
            {
                const std::size_t n = s.size() < cap - 1 ? s.size() : cap - 1;
                std::memcpy(buf, s.data(), n);
                buf[n] = '\0';
            }
            return static_cast<std::uint32_t>(s.size());
        });
    };
    CHECK(exact(0).empty());
    CHECK(exact(511).size() == 511);
    CHECK(exact(512).size() == 512);
    CHECK(exact(100000).size() == 100000);

    // The text shrinks between the two calls: the result must not read past what was written.
    int calls = 0;
    const std::string shrunk = text::ReadCoreString([&](char* buf, std::uint32_t cap) {
        ++calls;
        const std::size_t length = calls == 1 ? 900 : 700;
        const std::size_t n = length < cap - 1 ? length : cap - 1;
        std::memset(buf, 'a', n);
        buf[n] = '\0';
        return static_cast<std::uint32_t>(length);
    });
    CHECK(shrunk.size() == 700 && calls == 2);
}

void TestInert()
{
    Bridge fresh;
    CHECK(!fresh.IsReady());
    CHECK(fresh.Host() == 0);
    CHECK(fresh.Join("x") == 0);
    CHECK(fresh.State() == 0);
    CHECK(fresh.Version().empty());
    CHECK(fresh.ConfigGet("long").empty());
    CHECK(fresh.RemoteCount() == 0);
    CHECK(fresh.RemoteF32(1) == 0.0f);
    CHECK(fresh.RemoteU64(1) == 0);
    CHECK(!fresh.RemoteSelect(11));
    CHECK(fresh.EventStr().empty());
    CHECK(fresh.SendCommit() == 0);
    CHECK(fresh.ClipboardSet("x") == 0);
    fresh.Leave();
    fresh.LocalCommit();
    fresh.Stop();
}

void TestStartFailures(const std::filesystem::path& dir)
{
    const auto file = [&](const char* name) { return dir / (std::string("libstub_") + name + ".so"); };

    CoreStartup s;
    s.dataDir = dir;
    s.platform = CC_PLATFORM_HEADLESS;
    s.gamePatch = 2500;
    s.gameBuild = "test";

    std::string error;
    Bridge a;
    s.library = dir / "does_not_exist.so";
    CHECK(!a.Start(s, error) && !error.empty() && !a.IsReady());

    Bridge b;
    s.library = file("badabi");
    error.clear();
    CHECK(!b.Start(s, error) && error.find("interface version 99") != std::string::npos && !b.IsReady());

    Bridge c;
    s.library = file("missing");
    error.clear();
    CHECK(!c.Start(s, error) && error.find("cc_log") != std::string::npos && !c.IsReady());

    Bridge d;
    s.library = file("initfail");
    error.clear();
    CHECK(!d.Start(s, error) && error.find("internal error") != std::string::npos && !d.IsReady());
    CHECK(d.Host() == 0);
}

void TestRunning(const std::filesystem::path& dir)
{
    CoreStartup s;
    s.library = dir / "libstub_good.so";
    s.dataDir = dir / "data";
    s.platform = CC_PLATFORM_MACOS;
    s.gamePatch = 2500;
    s.gameBuild = "test";

    Bridge b;
    std::string error;
    CHECK(b.Start(s, error));
    CHECK(error.empty());
    CHECK(b.IsReady());
    CHECK(b.Start(s, error)); // a second start is a no-op

    CHECK(b.Version() == "0.0.0-stub");
    CHECK(b.ConfigGet("dir") == (dir / "data").string());
    CHECK(b.ConfigGet("platform") == "3");
    CHECK(b.ConfigGet("patch") == "2500");
    CHECK(b.ConfigGet("long").size() == 2000);
    CHECK(b.ConfigSet("ab", "cde") == 5);

    CHECK(b.Host() == 7);
    CHECK(b.Join("12345") == 5);
    CHECK(b.State() == CC_STATE_HOSTING);
    CHECK(b.LastError() == CC_ERR_FULL);
    CHECK(b.ErrorText(CC_ERR_INTERNAL) == "internal error");
    CHECK(b.Invite() == "cc1-invite");
    CHECK(b.LocalId() == 1);
    CHECK(b.Stat(21) == 42);
    CHECK(b.Frame(0.016f) == 16);

    CHECK(b.RemoteCount() == 3);
    CHECK(b.RemoteIdAt(2) == 12);
    CHECK(b.RemoteSelect(11));
    CHECK(!b.RemoteSelect(12));
    CHECK(b.RemoteF32(2) == 2.5f);
    CHECK(b.RemoteU32(2) == 3);
    CHECK(b.RemoteU64(5) == 0x100000005ull);
    CHECK(b.RemoteStr(CC_F_NAME) == "V");

    CHECK(b.EventNext() == CC_EV_CHAT);
    CHECK(b.EventU32(1) == 101);
    CHECK(b.EventU64(3) == 0xFFFFFFFF00000003ull);
    CHECK(b.EventF32(2) == 3.0f);
    CHECK(b.EventStr() == "hello \xC3\xA9");

    b.SendBegin(CC_OUT_CHAT);
    b.SendU32(0, 9);
    CHECK(b.SendCommit() == CC_OUT_CHAT * 1000 + 9);

    CHECK(b.ClipboardSet("copied") == CC_OK);
    CHECK(b.ClipboardGet() == "copied");

    b.Stop();
    CHECK(!b.IsReady());
    CHECK(b.Host() == 0);
    CHECK(b.Version().empty());
    b.Stop(); // stopping twice is harmless

    // The core can be started again after a stop.
    CHECK(b.Start(s, error));
    CHECK(b.ConfigGet("shutdowns") == "0" || b.ConfigGet("shutdowns") == "1");
    b.Stop();
}

void TestPlatform()
{
    const auto dir = cybercross::platform::ModuleDirectory();
    CHECK(!dir.empty());
    CHECK(std::filesystem::exists(dir));
    CHECK(!cybercross::platform::RunningUnderWine());
    CHECK(cybercross::platform::PlatformId() != 0);
    CHECK(std::strlen(cybercross::platform::CoreLibraryName()) > 0);
}
} // namespace

int main(int argc, char** argv)
{
    if (argc != 2)
    {
        std::fprintf(stderr, "usage: bridge_test <directory with the stub libraries>\n");
        return 2;
    }
    const std::filesystem::path dir = std::filesystem::absolute(argv[1]);

    TestText();
    TestInert();
    TestStartFailures(dir);
    TestRunning(dir);
    TestPlatform();

    if (g_failures == 0)
    {
        std::puts("bridge_test: all checks passed");
        return 0;
    }
    std::fprintf(stderr, "bridge_test: %d check(s) failed\n", g_failures);
    return 1;
}
