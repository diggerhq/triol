// SPDX-License-Identifier: Apache-2.0
#include <signal.h>
typedef void (*TirolSignal)(int);
static inline TirolSignal _Nonnull tirolIgnoredSignal(void) { return SIG_IGN; }
