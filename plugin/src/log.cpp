#include "log.hpp"

namespace cybercross::log
{
namespace
{
Sink g_sink = nullptr;
} // namespace

void SetSink(Sink sink)
{
    g_sink = sink;
}

void Write(Level level, const std::string& line)
{
    if (g_sink != nullptr)
    {
        g_sink(level, line);
    }
}
} // namespace cybercross::log
