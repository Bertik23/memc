#include "memc_alloc.h"

int memc_alloc_loaded = 0;

__attribute__((constructor)) static void memc_alloc_init(void) {
    memc_alloc_loaded = 1;
}

/*
 * Placeholder for custom allocator interposition hooks.
 *
 * When implementing malloc/calloc/realloc/free via dlsym(RTLD_NEXT, ...),
 * remember that glibc's dlsym() may call calloc() internally, so guard
 * initialization against re-entrancy (e.g., with a tiny static bootstrap
 * buffer or a thread-local re-entrancy flag).
 */
