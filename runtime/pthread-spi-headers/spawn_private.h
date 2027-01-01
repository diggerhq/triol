// SPDX-License-Identifier: Apache-2.0
#pragma once
#include <spawn.h>
#include <stdint.h>

int posix_spawnattr_get_qos_clamp_np(const posix_spawnattr_t *, uint64_t *);
int posix_spawnattr_set_qos_clamp_np(const posix_spawnattr_t *, uint64_t);
