// The core library's C interface as a table of function pointers resolved at run time.
#pragma once

#include "cybercross_core.h"

#include <string>

// One entry per function in cybercross_core.h. Adding a function to the header means
// adding one line here.
#define CYBERCROSS_CORE_FUNCTIONS(X)                                                                                   \
    X(cc_abi_version)                                                                                                  \
    X(cc_version)                                                                                                      \
    X(cc_init)                                                                                                         \
    X(cc_shutdown)                                                                                                     \
    X(cc_config_get)                                                                                                   \
    X(cc_config_set)                                                                                                   \
    X(cc_host)                                                                                                         \
    X(cc_join)                                                                                                         \
    X(cc_leave)                                                                                                        \
    X(cc_state)                                                                                                        \
    X(cc_last_error)                                                                                                   \
    X(cc_invite)                                                                                                       \
    X(cc_local_id)                                                                                                     \
    X(cc_stat_u32)                                                                                                     \
    X(cc_frame)                                                                                                        \
    X(cc_local_f32)                                                                                                    \
    X(cc_local_u32)                                                                                                    \
    X(cc_local_u64)                                                                                                    \
    X(cc_local_commit)                                                                                                 \
    X(cc_remote_count)                                                                                                 \
    X(cc_remote_id_at)                                                                                                 \
    X(cc_remote_select)                                                                                                \
    X(cc_remote_f32)                                                                                                   \
    X(cc_remote_u32)                                                                                                   \
    X(cc_remote_u64)                                                                                                   \
    X(cc_remote_str)                                                                                                   \
    X(cc_event_next)                                                                                                   \
    X(cc_event_u32)                                                                                                    \
    X(cc_event_u64)                                                                                                    \
    X(cc_event_f32)                                                                                                    \
    X(cc_event_str)                                                                                                    \
    X(cc_send_begin)                                                                                                   \
    X(cc_send_u32)                                                                                                     \
    X(cc_send_u64)                                                                                                     \
    X(cc_send_f32)                                                                                                     \
    X(cc_send_str)                                                                                                     \
    X(cc_send_commit)                                                                                                  \
    X(cc_clipboard_get)                                                                                                \
    X(cc_clipboard_set)                                                                                                \
    X(cc_log)                                                                                                          \
    X(cc_error_text)

namespace cybercross
{
/// Function pointers for every function of the core. All are non-null after a
/// successful Resolve.
struct CoreApi
{
#define CYBERCROSS_DECLARE(name) decltype(&::name) name = nullptr;
    CYBERCROSS_CORE_FUNCTIONS(CYBERCROSS_DECLARE)
#undef CYBERCROSS_DECLARE

    /// Looks every function up in `library` (a handle from platform::OpenLibrary).
    /// On failure the table is left empty and `error` names the first missing symbol.
    bool Resolve(void* library, std::string& error);
};
} // namespace cybercross
