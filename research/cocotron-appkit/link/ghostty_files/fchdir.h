// SPDX-License-Identifier: Apache-2.0
// Included after the L04 spawn allocator in the #806 MIG translation unit.
int posix_spawn_file_actions_addfchdir_np(void **actions_ptr, int fd) {
    if (!actions_ptr || !*actions_ptr) return 22;
    if ((unsigned)fd >= 10240) return 9;
    return append_action(actions_ptr, 6, fd, 0);
}
