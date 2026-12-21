#ifndef MEMC_ALLOC_H
#define MEMC_ALLOC_H

#ifdef __cplusplus
extern "C" {
#endif

/*
 * Shared header between `libmemc_alloc.so` and the `memc` backend.
 * Define allocation tracking metadata structs and symbols here as you
 * implement custom malloc/free/calloc/realloc interposition.
 */

/* Set to 1 by the shared library constructor when LD_PRELOAD succeeds. */
extern int memc_alloc_loaded;

#ifdef __cplusplus
}
#endif

#endif /* MEMC_ALLOC_H */
