/* Included after the pinned L04 spawn.h to share its action allocator. */
int posix_spawn_file_actions_addchdir_np(void **handle, const char *path) {
    if (!handle || !*handle || !path) return 22;
    u32 len = 0;
    while (len < 1024 && path[len]) ++len;
    if (len == 1024) return 63; /* ENAMETOOLONG */

    /* Snapshot before growth, which can move the action list. */
    char saved[1024];
    cpy(saved, path, len + 1);
    int error = append_action(handle, 5, 0, 0);
    if (error) return error;
    actions *list = *handle;
    spawn_action *action = &list->items[list->count - 1];
    _Static_assert(__builtin_offsetof(spawn_action, target) == 8 &&
                   sizeof(spawn_action) >= 8 + 1024, "PSFA_CHDIR path");
    cpy((u8 *)action + 8, saved, len + 1);
    return 0;
}
