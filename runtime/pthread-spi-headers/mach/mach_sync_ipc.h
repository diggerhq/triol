// SPDX-License-Identifier: Apache-2.0
#pragma once
#include <mach/mach.h>

typedef enum {
    THREAD_SPECIAL_REPLY_PORT_ALL = 0
} thread_destruct_special_reply_port_rights_t;

kern_return_t thread_destruct_special_reply_port(
    mach_port_name_t, thread_destruct_special_reply_port_rights_t);
