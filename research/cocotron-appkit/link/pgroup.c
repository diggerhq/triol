/* Original LP64 descriptor helper for the research L04 spawn.h handles. */
int posix_spawnattr_setpgroup(void **handle, int group) {
    _Static_assert(sizeof(group) == 4, "Darwin pid_t");
    if (!handle || !*handle)
        return 22; /* EINVAL */
    /* Two shorts and two 32-bit signal sets precede psa_pgroup. */
    __builtin_memcpy((unsigned char *)*handle + 12, &group, sizeof(group));
    return 0;
}
