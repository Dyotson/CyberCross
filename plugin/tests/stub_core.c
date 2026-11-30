/* A stand-in for the core library, used only by the plugin's own tests. It implements the
 * whole interface with simple, predictable behaviour. */
#include "cybercross_core.h"

#include <stdio.h>
#include <string.h>

#ifdef _WIN32
#define STUB_EXPORT __declspec(dllexport)
#else
#define STUB_EXPORT __attribute__((visibility("default")))
#endif

#ifndef STUB_ABI
#define STUB_ABI CC_ABI_VERSION
#endif

static int g_started;
static char g_clip[64];
static char g_data_dir[256];
static uint32_t g_platform;
static uint32_t g_patch;
static int32_t g_send_type;
static uint32_t g_send_u32[CC_SLOTS_U32];
static int g_shutdowns;

/* Copies `text` following the "returns the full length" convention. */
static uint32_t put(const char* text, char* buf, uint32_t cap)
{
    size_t n = strlen(text);
    if (buf != NULL && cap > 0)
    {
        size_t k = n < cap - 1 ? n : cap - 1;
        memcpy(buf, text, k);
        buf[k] = '\0';
    }
    return (uint32_t)n;
}

STUB_EXPORT uint32_t cc_abi_version(void) { return STUB_ABI; }
STUB_EXPORT uint32_t cc_version(char* buf, uint32_t cap) { return put("0.0.0-stub", buf, cap); }

STUB_EXPORT int32_t cc_init(const char* data_dir, uint32_t platform, uint32_t game_patch, const char* game_build)
{
    (void)game_build;
#ifdef STUB_FAIL_INIT
    (void)data_dir;
    (void)platform;
    (void)game_patch;
    return CC_ERR_INTERNAL;
#else
    snprintf(g_data_dir, sizeof g_data_dir, "%s", data_dir);
    g_platform = platform;
    g_patch = game_patch;
    g_started = 1;
    return CC_OK;
#endif
}

STUB_EXPORT void cc_shutdown(void)
{
    g_started = 0;
    g_shutdowns++;
}

/* Keys: "dir" echoes the data directory, "platform" and "patch" the init arguments,
 * "long" returns 2000 characters, "shutdowns" is the number of cc_shutdown calls. */
STUB_EXPORT uint32_t cc_config_get(const char* key, char* buf, uint32_t cap)
{
    char tmp[2100];
    if (strcmp(key, "dir") == 0)
        return put(g_data_dir, buf, cap);
    if (strcmp(key, "platform") == 0)
    {
        snprintf(tmp, sizeof tmp, "%u", g_platform);
        return put(tmp, buf, cap);
    }
    if (strcmp(key, "patch") == 0)
    {
        snprintf(tmp, sizeof tmp, "%u", g_patch);
        return put(tmp, buf, cap);
    }
    if (strcmp(key, "shutdowns") == 0)
    {
        snprintf(tmp, sizeof tmp, "%d", g_shutdowns);
        return put(tmp, buf, cap);
    }
    if (strcmp(key, "long") == 0)
    {
        memset(tmp, 'x', 2000);
        tmp[2000] = '\0';
        return put(tmp, buf, cap);
    }
    return put("", buf, cap);
}
STUB_EXPORT int32_t cc_config_set(const char* key, const char* value) { return (int32_t)(strlen(key) + strlen(value)); }

STUB_EXPORT int32_t cc_host(void) { return 7; }
STUB_EXPORT int32_t cc_join(const char* invite) { return (int32_t)strlen(invite); }
STUB_EXPORT void cc_leave(void) {}
STUB_EXPORT int32_t cc_state(void) { return CC_STATE_HOSTING; }
STUB_EXPORT int32_t cc_last_error(void) { return CC_ERR_FULL; }
STUB_EXPORT uint32_t cc_invite(char* buf, uint32_t cap) { return put("cc1-invite", buf, cap); }
STUB_EXPORT uint32_t cc_local_id(void) { return 1; }
STUB_EXPORT uint32_t cc_stat_u32(uint32_t which) { return which * 2; }

STUB_EXPORT uint32_t cc_frame(float dt) { return (uint32_t)(dt * 1000.0f); }

STUB_EXPORT void cc_local_f32(uint32_t field, float value) { (void)field; (void)value; }
STUB_EXPORT void cc_local_u32(uint32_t field, uint32_t value) { (void)field; (void)value; }
STUB_EXPORT void cc_local_u64(uint32_t field, uint64_t value) { (void)field; (void)value; }
STUB_EXPORT void cc_local_commit(void) {}

STUB_EXPORT uint32_t cc_remote_count(void) { return 3; }
STUB_EXPORT uint32_t cc_remote_id_at(uint32_t index) { return index + 10; }
STUB_EXPORT int32_t cc_remote_select(uint32_t id) { return id == 11; }
STUB_EXPORT float cc_remote_f32(uint32_t field) { return (float)field + 0.5f; }
STUB_EXPORT uint32_t cc_remote_u32(uint32_t field) { return field + 1; }
STUB_EXPORT uint64_t cc_remote_u64(uint32_t field) { return 0x100000000ull + field; }
STUB_EXPORT uint32_t cc_remote_str(uint32_t field, char* buf, uint32_t cap)
{
    return put(field == CC_F_NAME ? "V" : "", buf, cap);
}

STUB_EXPORT int32_t cc_event_next(void) { return CC_EV_CHAT; }
STUB_EXPORT uint32_t cc_event_u32(uint32_t slot) { return slot + 100; }
STUB_EXPORT uint64_t cc_event_u64(uint32_t slot) { return 0xFFFFFFFF00000000ull | slot; }
STUB_EXPORT float cc_event_f32(uint32_t slot) { return (float)slot * 1.5f; }
STUB_EXPORT uint32_t cc_event_str(char* buf, uint32_t cap) { return put("hello \xC3\xA9", buf, cap); }

STUB_EXPORT void cc_send_begin(int32_t type) { g_send_type = type; }
STUB_EXPORT void cc_send_u32(uint32_t slot, uint32_t value)
{
    if (slot < CC_SLOTS_U32)
        g_send_u32[slot] = value;
}
STUB_EXPORT void cc_send_u64(uint32_t slot, uint64_t value) { (void)slot; (void)value; }
STUB_EXPORT void cc_send_f32(uint32_t slot, float value) { (void)slot; (void)value; }
STUB_EXPORT void cc_send_str(const char* text) { (void)text; }
/* Returns the message type plus the first u32 slot, so a test can see both arrive. */
STUB_EXPORT int32_t cc_send_commit(void) { return g_send_type * 1000 + (int32_t)g_send_u32[0]; }

STUB_EXPORT uint32_t cc_clipboard_get(char* buf, uint32_t cap) { return put(g_clip, buf, cap); }
STUB_EXPORT int32_t cc_clipboard_set(const char* text)
{
    snprintf(g_clip, sizeof g_clip, "%s", text);
    return CC_OK;
}
#ifndef STUB_OMIT_LOG
STUB_EXPORT void cc_log(uint32_t level, const char* text) { (void)level; (void)text; }
#endif
STUB_EXPORT uint32_t cc_error_text(int32_t code, char* buf, uint32_t cap)
{
    return put(code == CC_ERR_INTERNAL ? "internal error" : "other", buf, cap);
}
