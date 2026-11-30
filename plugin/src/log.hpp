// A tiny sink so the SDK-free code can report problems through the loader's logger.
#pragma once

#include <string>

namespace cybercross::log
{
enum class Level
{
    Info,
    Warn,
    Error
};

/// Receives one finished UTF-8 line.
using Sink = void (*)(Level level, const std::string& line);

/// Installs the sink. Without one, messages are dropped.
void SetSink(Sink sink);

/// Sends a line to the sink.
void Write(Level level, const std::string& line);
} // namespace cybercross::log
