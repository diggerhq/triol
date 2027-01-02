// SPDX-License-Identifier: Apache-2.0
#include "Bridge.h"
extern int checkCF(CFDataRef, CFDataRef, CFDataRef, CFHashCode);
int main(void) {
  CFDataRef a = CFDataCreate(NULL, (const UInt8 *)"same", 4);
  CFDataRef b = CFDataCreate(NULL, (const UInt8 *)"same", 4);
  CFDataRef c = CFDataCreate(NULL, (const UInt8 *)"else", 4);
  if (!a || !b || !c) return 4;
  int result = checkCF(a, b, c, CFHash(a));
  CFRelease(a);
  CFRelease(b);
  CFRelease(c);
  return result;
}
