// SPDX-License-Identifier: Apache-2.0
#import <Foundation/Foundation.h>
#import <ServiceManagement/ServiceManagement.h>
#include <errno.h>
#include <stdio.h>
#include <unistd.h>
#define MARK(x) write(2, x "\n", sizeof(x))

static int failure(CFErrorRef error, CFIndex expected) {
  if (!error)
    return 0;
  CFIndex code = CFErrorGetCode(error);
  char buf[64];
  int n = snprintf(buf, sizeof(buf), "error %ld\n", (long)code);
  write(2, buf, n);
  int ok = CFEqual(CFErrorGetDomain(error), CFSTR("CFErrorDomainLaunchd")) &&
           code == expected;
  CFRelease(error);
  return ok;
}

int main(void) {
  @autoreleasepool {
    if (!CFEqual(kSMDomainSystemLaunchd, CFSTR("kSMDomainSystemLaunchd")) ||
        !CFEqual(kSMDomainUserLaunchd, CFSTR("kSMDomainUserLaunchd")))
      return 40;
    MARK("domains");
    CFErrorRef error = NULL;
    if (SMJobSubmit(kSMDomainSystemLaunchd, (CFDictionaryRef) @{}, NULL,
                    &error) ||
        !failure(error, 10))
      return 41;
    if (SMJobSubmit(kSMDomainUserLaunchd, (CFDictionaryRef) @{}, NULL, NULL))
      return 42;
    MARK("invalid dictionaries");
    NSString *label = @"org.tirol.test.no-executable";
    error = NULL;
    if (SMJobSubmit(kSMDomainUserLaunchd, (CFDictionaryRef) @{@"Label" : label},
                    NULL, &error) ||
        !failure(error, ENOTCONN))
      return 43;
    MARK("submit failed");
    error = NULL;
    if (SMJobRemove(kSMDomainSystemLaunchd, (CFStringRef)label, NULL, false,
                    &error) ||
        !failure(error, ENOTCONN))
      return 44;
    MARK("remove failed");
    return 37;
  }
}
