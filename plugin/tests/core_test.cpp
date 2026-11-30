// Runs the plugin's bridge against the real core library instead of the stub: every
// function of the interface is looked up in it, and a session is hosted and closed
// through the same calls the natives make. Needs no game and no second player.
//
//   core_test <core library> <writable data directory>
#include "bridge.hpp"
#include "cybercross_core.h"

#include <chrono>
#include <cstdio>
#include <string>
#include <thread>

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

/// Calls Frame until the state is `wanted` or two seconds have passed, and reports whether
/// a CC_EV_STATE event announced it.
bool WaitForState(const Bridge& bridge, std::int32_t wanted, bool& announced)
{
    const auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(2);
    while (std::chrono::steady_clock::now() < deadline)
    {
        bridge.Frame(0.016f);
        for (std::int32_t ev = bridge.EventNext(); ev != CC_EV_NONE; ev = bridge.EventNext())
        {
            if (ev == CC_EV_STATE && static_cast<std::int32_t>(bridge.EventU32(0)) == wanted)
            {
                announced = true;
            }
        }
        if (bridge.State() == wanted)
        {
            return true;
        }
        std::this_thread::sleep_for(std::chrono::milliseconds(5));
    }
    return false;
}
} // namespace

int main(int argc, char** argv)
{
    if (argc != 3)
    {
        std::fprintf(stderr, "usage: core_test <core library> <data directory>\n");
        return 2;
    }

    Bridge bridge;
    CoreStartup startup;
    startup.library = argv[1];
    startup.dataDir = argv[2];
    startup.platform = CC_PLATFORM_HEADLESS;
    startup.gamePatch = 0;
    startup.gameBuild = "core_test";

    std::string error;
    if (!bridge.Start(startup, error))
    {
        std::fprintf(stderr, "the core did not start: %s\n", error.c_str());
        return 1;
    }
    CHECK(bridge.IsReady());
    CHECK(!bridge.Version().empty());
    CHECK(bridge.State() == CC_STATE_OFFLINE);
    CHECK(bridge.LocalId() == 0);
    CHECK(bridge.Invite().empty());

    // Settings go through the real parser and come back as written.
    const std::string name = "T\xC3\xA9st";
    CHECK(bridge.ConfigSet("name", name) == CC_OK);
    CHECK(bridge.ConfigGet("name") == name);
    CHECK(bridge.ConfigSet("name", "") == CC_ERR_BAD_NAME);
    CHECK(bridge.ConfigGet("name") == name);
    CHECK(bridge.ConfigSet("hub", "") == CC_OK);
    CHECK(bridge.ConfigSet("port", "0") == CC_OK);

    // Every error code has a text, and the long ones arrive whole.
    for (std::int32_t code = CC_OK; code <= CC_ERR_INTERNAL; ++code)
    {
        CHECK(!bridge.ErrorText(code).empty());
    }

    // Nothing can be sent without a session.
    bridge.SendBegin(CC_OUT_CHAT);
    bridge.SendStr("nobody is listening");
    CHECK(bridge.SendCommit() != CC_OK);

    // Host directly (no hub): the state is "connecting" at once, the invite exists, and
    // the first frames announce "hosting".
    CHECK(bridge.Host() == CC_OK);
    CHECK(bridge.State() == CC_STATE_CONNECTING);
    CHECK(bridge.Host() == CC_ERR_BUSY);
    const std::string invite = bridge.Invite();
    CHECK(invite.size() >= 23);
    CHECK(invite.find('#') != std::string::npos);
    bool announced = false;
    CHECK(WaitForState(bridge, CC_STATE_HOSTING, announced));
    CHECK(announced);
    CHECK(bridge.LocalId() == 1);
    CHECK(bridge.Stat(CC_STAT_PLAYERS) == 1);
    CHECK(bridge.RemoteCount() == 0);
    CHECK(bridge.RemoteIdAt(0) == 0);
    CHECK(!bridge.RemoteSelect(2));

    // The local player's state and a chat line are accepted while hosting alone.
    bridge.LocalF32(CC_F_POS_X, 1.0f);
    bridge.LocalF32(CC_F_POS_Y, 2.0f);
    bridge.LocalF32(CC_F_POS_Z, 3.0f);
    bridge.LocalU32(CC_F_HEALTH, 100);
    bridge.LocalCommit();
    bridge.SendBegin(CC_OUT_CHAT);
    bridge.SendStr("hello");
    CHECK(bridge.SendCommit() == CC_OK);
    bridge.Frame(0.016f);

    bridge.Leave();
    CHECK(bridge.State() == CC_STATE_OFFLINE);
    CHECK(bridge.Invite().empty());
    CHECK(bridge.LocalId() == 0);

    bridge.Log(2, "core_test finished");
    bridge.Stop();
    CHECK(!bridge.IsReady());
    CHECK(bridge.State() == CC_STATE_OFFLINE);

    if (g_failures != 0)
    {
        std::fprintf(stderr, "core_test: %d check(s) failed\n", g_failures);
        return 1;
    }
    std::printf("core_test: all checks passed\n");
    return 0;
}
