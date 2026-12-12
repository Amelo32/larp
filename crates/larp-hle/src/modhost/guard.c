/*
 * Calls into SDK mods under structured exception handling, so that a fault
 * inside a mod stops that mod and not the game (`modhost/mod.rs`).
 */
#include <windows.h>

typedef void (*larp_mod_call2)(void* a, void* b);
typedef int (*larp_mod_init)(const void* api, void* mod, void* desc);

static int filter(EXCEPTION_POINTERS* info, void** address) {
    *address = info->ExceptionRecord->ExceptionAddress;
    return EXCEPTION_EXECUTE_HANDLER;
}

/* f(a, b); 0, or the exception's code and *address where it was raised. */
unsigned long larp_mod_guarded_call(larp_mod_call2 f, void* a, void* b, void** address) {
    __try {
        f(a, b);
        return 0;
    } __except (filter(GetExceptionInformation(), address)) {
        return GetExceptionCode();
    }
}

/* *result = init(api, mod, desc); as larp_mod_guarded_call. */
unsigned long larp_mod_guarded_init(larp_mod_init init, const void* api, void* mod, void* desc, int* result,
                                    void** address) {
    __try {
        *result = init(api, mod, desc);
        return 0;
    } __except (filter(GetExceptionInformation(), address)) {
        return GetExceptionCode();
    }
}
