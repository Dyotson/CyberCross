// Registration of the native functions declared in mod/scripts/Native.reds.
#pragma once

namespace cybercross
{
/// Registers every native function with the game's RTTI. Call it from a RED4ext
/// post-register callback, once. The functions work whether or not the core started;
/// without the core they return zero or an empty string.
void RegisterNatives();
} // namespace cybercross
