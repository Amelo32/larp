/*
 * larp_mod.h - the larp mod SDK's C ABI, version 1.0.
 *
 * A mod is a DLL in mods\sdk\ that exports:
 *
 *     LARP_EXPORT int32_t larp_mod_init(const LarpApi* api, LarpMod* mod, LarpModDesc* desc);
 *
 * It fills `desc` (at least abi_version, name and the callbacks it wants)
 * and returns LARP_OK. Every callback runs on the title's update thread,
 * once per simulated frame, before the title's own frame. Keep them short.
 *
 * Versioning: LARP_MOD_ABI_VERSION is (major << 16 | minor). Minor versions
 * only append to the structs below; check LARP_API_HAS(api, entry) before
 * using an entry newer than the ABI you require. Mirrors
 * crates/larp-mod-api/src/abi.rs (kept in step by a unit test).
 */
#ifndef LARP_MOD_H
#define LARP_MOD_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define LARP_MOD_ABI_MAJOR 1
#define LARP_MOD_ABI_MINOR 0
#define LARP_MOD_ABI_VERSION ((LARP_MOD_ABI_MAJOR << 16) | LARP_MOD_ABI_MINOR)

#define LARP_EXPORT __declspec(dllexport)

#define LARP_OK 0
#define LARP_ERR_INVALID (-1)
#define LARP_ERR_UNAVAILABLE (-2)
#define LARP_ERR_FAULT (-3)
#define LARP_ERR_TOO_SMALL (-4)
#define LARP_ERR_NOT_IN_PLAY (-5)

#define LARP_LOG_ERROR 0
#define LARP_LOG_WARN 1
#define LARP_LOG_INFO 2
#define LARP_LOG_DEBUG 3

#define LARP_EVENT_IN_PLAY_CHANGED 1 /* a = 1 entering play, 0 leaving */
#define LARP_EVENT_PLAYER_CHANGED 2  /* a = old handle, b = new handle */
#define LARP_EVENT_VEHICLE_ENTERED 3 /* a = vehicle handle */
#define LARP_EVENT_VEHICLE_EXITED 4  /* a = vehicle handle */
#define LARP_EVENT_GAME_SAVED 5      /* text = save container name */
#define LARP_EVENT_GAME_LOADED 6     /* text = save container read (a load, or a menu reading it) */
#define LARP_EVENT_RELOADED 7        /* the mod itself was hot reloaded */

#define LARP_PAD_MENU 0x1
#define LARP_PAD_VIEW 0x2
#define LARP_PAD_A 0x4
#define LARP_PAD_B 0x8
#define LARP_PAD_X 0x10
#define LARP_PAD_Y 0x20
#define LARP_PAD_UP 0x40
#define LARP_PAD_DOWN 0x80
#define LARP_PAD_LEFT 0x100
#define LARP_PAD_RIGHT 0x200
#define LARP_PAD_LEFT_SHOULDER 0x400
#define LARP_PAD_RIGHT_SHOULDER 0x800
#define LARP_PAD_LEFT_STICK 0x1000
#define LARP_PAD_RIGHT_STICK 0x2000

/* The title's entity handle: index bits 0-16, type bits 17-21, generation above. */
typedef uint32_t LarpEntity;
#define LARP_NO_ENTITY 0u

/* The host's record of one mod (opaque). */
typedef struct LarpMod LarpMod;

typedef struct LarpVec3 {
    float x, y, z;
} LarpVec3;

typedef struct LarpCamera {
    LarpVec3 position;
    LarpVec3 forward; /* unit vector the camera looks along */
    float fov_degrees;
} LarpCamera;

typedef struct LarpPad {
    uint32_t buttons; /* LARP_PAD_* */
    float left_trigger, right_trigger;
    float left_x, left_y, right_x, right_y;
} LarpPad;

/* Forced on pad 0 until the mod sets another; all zero is nothing. */
typedef struct LarpPadOverride {
    uint32_t hold;   /* buttons the title does not see */
    uint32_t press;  /* buttons the title sees pressed */
    uint32_t analog; /* bit 0 left stick, bit 1 right stick, bit 2 triggers replaced */
    float left_x, left_y, right_x, right_y;
    float left_trigger, right_trigger;
} LarpPadOverride;

typedef struct LarpTick {
    uint32_t size;
    int32_t in_play; /* 1 with no front end, pause or map */
    uint64_t frame;
    float dt; /* seconds since the last tick */
    uint32_t _pad;
    double time; /* seconds since the host started */
} LarpTick;

typedef struct LarpEvent {
    uint32_t size;
    uint32_t kind; /* LARP_EVENT_* */
    uint64_t a, b;
    const char* text; /* UTF-8 or NULL, valid during the call */
} LarpEvent;

typedef struct LarpNativeCall {
    uint32_t arg_count, result_count;
    uint64_t args[32];
    uint64_t results[4];
} LarpNativeCall;

typedef struct LarpModDesc {
    uint32_t abi_version; /* LARP_MOD_ABI_VERSION */
    uint32_t size;        /* set by the host to sizeof(LarpModDesc) it knows */
    const char* name;     /* [A-Za-z0-9_-]{1,48}: also the storage folder */
    const char* version;
    void* user; /* passed back to every callback */
    void (*on_tick)(void* user, const LarpTick* tick);
    void (*on_event)(void* user, const LarpEvent* event);
    void (*on_unload)(void* user);
} LarpModDesc;

typedef struct LarpApi {
    uint32_t abi_version;
    uint32_t size;

    void (*log)(LarpMod* mod, int32_t level, const char* message);

    /* Input: virtual keys (VK_*), only while the game window has focus. */
    int32_t (*key_down)(int32_t virtual_key);
    int32_t (*key_pressed)(LarpMod* mod, int32_t virtual_key); /* since this mod's last tick */
    int32_t (*pad)(uint32_t slot, LarpPad* out);
    void (*pad_override)(LarpMod* mod, const LarpPadOverride* over);

    /* UI: a line in this tick's mod panel; a notification for `millis`. */
    void (*text)(LarpMod* mod, const char* line, uint32_t rgb);
    void (*notify)(LarpMod* mod, const char* text, uint32_t millis);

    /* The title image and memory; read/write never fault (LARP_ERR_FAULT). */
    uintptr_t (*image_base)(void);
    uint64_t (*image_size)(void);
    const char* (*build_id)(void); /* BLAKE3 of the executable, hex */
    int32_t (*read)(uintptr_t address, void* out, size_t len);
    int32_t (*write)(uintptr_t address, const void* data, size_t len);
    /* The absolute address of title+rva if it starts with `prologue`, else 0. */
    uintptr_t (*title_function)(uint32_t rva, const uint8_t* prologue, size_t len);

    /* World. */
    int32_t (*player)(LarpEntity* out);
    int32_t (*player_vehicle)(LarpEntity* out);
    int32_t (*entity_position)(LarpEntity entity, LarpVec3* out);
    int32_t (*camera)(LarpCamera* out);

    /* Per-mod key/value storage beside the game's saves; value NULL deletes.
       storage_get returns the value's length, or LARP_ERR_*. */
    int32_t (*storage_get)(LarpMod* mod, const char* key, char* out, size_t cap);
    int32_t (*storage_set)(LarpMod* mod, const char* key, const char* value);

    /* Script natives by hash: LARP_ERR_UNAVAILABLE until the table is found. */
    int32_t (*native_call)(uint64_t hash, LarpNativeCall* call);
} LarpApi;

#define LARP_API_HAS(api, entry) \
    ((api)->size >= offsetof(LarpApi, entry) + sizeof((api)->entry))

typedef int32_t (*LarpModInitFn)(const LarpApi* api, LarpMod* mod, LarpModDesc* desc);

#ifdef __cplusplus
}
#endif

#endif /* LARP_MOD_H */
