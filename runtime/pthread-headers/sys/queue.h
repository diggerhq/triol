// SPDX-License-Identifier: Apache-2.0
#pragma once
#include <types_internal.h>
#define TAILQ_REMOVE(head,it,link) do { \
    if ((it)->link.next) (it)->link.next->link.prev = (it)->link.prev; \
    else (head)->last = (it)->link.prev; \
    *(it)->link.prev = (it)->link.next; \
} while (0)
