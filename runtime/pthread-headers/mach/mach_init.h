// SPDX-License-Identifier: Apache-2.0
#pragma once
#include <mach/mach.h>
extern mach_port_t mach_task_self_;
#define mach_task_self() mach_task_self_
extern vm_size_t vm_page_size;
