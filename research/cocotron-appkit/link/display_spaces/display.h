// SPDX-License-Identifier: Apache-2.0
#pragma once
#include <stdint.h>
#include <stddef.h>
#ifdef __APPLE__
// Narrow arm64 ABI for compiling the standalone objects without an SDK.
typedef const struct __CFArray *CFArrayRef;
typedef const struct __CFNumber *CFNumberRef;
typedef const struct __CFUUID *CFUUIDRef;
typedef long CFIndex;
typedef unsigned long CFTypeID;
typedef const void *CFTypeRef;
typedef const struct __CFAllocator *CFAllocatorRef;
typedef struct Callbacks CFArrayCallBacks;
extern const CFArrayCallBacks kCFTypeArrayCallBacks;
extern CFArrayRef CFArrayCreate(CFAllocatorRef, const void **, CFIndex, const CFArrayCallBacks *);
extern CFIndex CFArrayGetCount(CFArrayRef);
extern const void *CFArrayGetValueAtIndex(CFArrayRef, CFIndex);
extern CFTypeID CFGetTypeID(CFTypeRef), CFNumberGetTypeID(void), CFArrayGetTypeID(void);
extern unsigned char CFNumberIsFloatType(CFNumberRef);
extern unsigned char CFNumberGetValue(CFNumberRef, CFIndex, void *);
extern CFNumberRef CFNumberCreate(CFAllocatorRef, CFIndex, const void *);
extern void CFRelease(CFTypeRef);
extern unsigned char CFEqual(CFTypeRef, CFTypeRef);
enum { kCFNumberSInt64Type = 4 };
#else
#include <CoreFoundation/CFArray.h>
#include <CoreFoundation/CFNumber.h>
#include <CoreFoundation/CFUUID.h>
#endif

typedef CFUUIDRef (*DisplayCopy)(uint32_t);
void TirolInstallDisplayCopy(DisplayCopy copy);
CFUUIDRef CGDisplayCreateUUIDFromDisplayID(uint32_t display);
uint32_t CGMainDisplayID(void);
uint32_t CGSMainConnectionID(void);
uint32_t CGSDefaultConnectionForThread(void);
uint64_t CGSGetActiveSpace(uint32_t connection);
uint32_t CGSSpaceGetType(uint32_t connection, uint64_t space);
CFArrayRef CGSCopySpacesForWindows(uint32_t connection, uint32_t mask, CFArrayRef windows);
