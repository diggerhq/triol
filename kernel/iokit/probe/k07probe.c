/* K07 Mac-side probe (not yet run: no Mac in this worker; see README "Unknowns").
 * Build on macOS: cc -o k07probe probe/k07probe.c -framework IOKit -framework CoreFoundation
 * Prints the same facts qemu/expect/pass.txt pins, so a Mac run and a Tirol run can be diffed:
 *   K07P MATCH IOPlatformExpertDevice count=<n>
 *   K07P PROP model type=OSData|OSString|other
 *   K07P PROP IOPlatformSerialNumber type=...
 */
#include <CoreFoundation/CoreFoundation.h>
#include <IOKit/IOKitLib.h>
#include <stdio.h>

static const char *type_of(CFTypeRef v) {
    if (!v) return "missing";
    if (CFGetTypeID(v) == CFDataGetTypeID()) return "OSData";
    if (CFGetTypeID(v) == CFStringGetTypeID()) return "OSString";
    if (CFGetTypeID(v) == CFNumberGetTypeID()) return "OSNumber";
    return "other";
}

int main(void) {
    io_iterator_t it = 0;
    kern_return_t kr = IOServiceGetMatchingServices(kIOMainPortDefault,
        IOServiceMatching("IOPlatformExpertDevice"), &it);
    if (kr != KERN_SUCCESS) { printf("K07P FAIL matching kr=%#x\n", kr); return 1; }
    int count = 0;
    io_object_t pe, first = 0;
    while ((pe = IOIteratorNext(it))) {
        if (!first) first = pe; else IOObjectRelease(pe);
        count++;
    }
    printf("K07P MATCH IOPlatformExpertDevice count=%d\n", count);
    if (!first) return 1;
    const char *keys[] = { "model", "IOPlatformSerialNumber", "IOPlatformUUID" };
    for (unsigned i = 0; i < 3; i++) {
        CFStringRef k = CFStringCreateWithCString(NULL, keys[i], kCFStringEncodingUTF8);
        CFTypeRef v = IORegistryEntryCreateCFProperty(first, k, kCFAllocatorDefault, 0);
        printf("K07P PROP %s type=%s\n", keys[i], type_of(v));
        if (v) CFRelease(v);
        CFRelease(k);
    }
    IOObjectRelease(first);
    IOObjectRelease(it);
    return 0;
}
