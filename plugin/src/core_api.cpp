#include "core_api.hpp"

#include "platform.hpp"

namespace cybercross
{
bool CoreApi::Resolve(void* library, std::string& error)
{
    CoreApi found;
#define CYBERCROSS_RESOLVE(name)                                                                                       \
    found.name = reinterpret_cast<decltype(&::name)>(platform::FindSymbol(library, #name));                            \
    if (found.name == nullptr)                                                                                         \
    {                                                                                                                  \
        error = "the core library does not export " #name;                                                             \
        return false;                                                                                                  \
    }
    CYBERCROSS_CORE_FUNCTIONS(CYBERCROSS_RESOLVE)
#undef CYBERCROSS_RESOLVE
    *this = found;
    return true;
}
} // namespace cybercross
