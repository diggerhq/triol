// SPDX-License-Identifier: Apache-2.0
#include <signal.h>
#include <stdint.h>

extern uintptr_t ignoredBits(void);
int main(void) {
  uintptr_t token = ignoredBits();
  if (token != (uintptr_t)SIG_IGN || token != ignoredBits())
    return 1;
  if (token == (uintptr_t)SIG_DFL || token == (uintptr_t)SIG_ERR)
    return 2;
  return 37;
}
