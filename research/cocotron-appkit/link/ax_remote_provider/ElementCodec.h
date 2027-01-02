// SPDX-License-Identifier: Apache-2.0
// Private to the pinned HIServices implementation and its codec test.
#pragma once
#include "AXCodec.h"
#include "AXUIElementInternal.h"
#include <HIServices/AXServer.h>
#include <stdlib.h>
#include <string.h>

// AXCodec encodes only 'e' + a little-endian uint64. Carry the missing
// serving process identity alongside it, without serializing native structs.
enum { prefixSize = 12, tokenSize = prefixSize + 9 };

static Boolean primaryToken(uint64_t token) {
    return token && !(token & (kAXServerAlternateTokenBit | kAXServerSecondAlternateTokenBit));
}

static CFDataRef encodeElement(AXUIElementRef element, pid_t pid, UInt32 version) {
    if (!element || CFGetTypeID(element) != AXUIElementGetTypeID() ||
        !primaryToken(element->token) || pid <= 0 || !version)
        return NULL;
    AXWriter writer = { NULL, 0, 0, pid, version };
    UInt32 owner = CFSwapInt32HostToLittle((UInt32)pid);
    UInt32 generation = CFSwapInt32HostToLittle(version);
    CFDataRef result = NULL;
    if (axWriteBytes(&writer, "TAX\1", 4) &&
        axWriteBytes(&writer, &owner, sizeof owner) &&
        axWriteBytes(&writer, &generation, sizeof generation) &&
        axWriteValue(&writer, element) == kAXErrorSuccess && writer.length == tokenSize)
        result = CFDataCreate(NULL, writer.bytes, writer.length);
    free(writer.bytes);
    return result;
}

// Structural decode only. Never publish the reference before AXTransport
// has authenticated a live response for this exact pid and generation.
static AXUIElementRef decodeElement(CFDataRef data, pid_t self) {
    if (!data || CFGetTypeID(data) != CFDataGetTypeID() || CFDataGetLength(data) != tokenSize)
        return NULL;
    UInt8 bytes[tokenSize];
    CFDataGetBytes(data, CFRangeMake(0, tokenSize), bytes);
    if (memcmp(bytes, "TAX\1", 4) || bytes[prefixSize] != 'e')
        return NULL;
    UInt32 owner, version;
    memcpy(&owner, bytes + 4, 4);
    memcpy(&version, bytes + 8, 4);
    owner = CFSwapInt32LittleToHost(owner);
    version = CFSwapInt32LittleToHost(version);
    if (!owner || owner > INT32_MAX || owner == (UInt32)self || !version)
        return NULL;
    AXReader reader = { bytes + prefixSize, bytes + tokenSize, (pid_t)owner, version };
    AXUIElementRef element = axReadValue(&reader);
    if (!element) return NULL;
    if (reader.next != reader.end || CFGetTypeID(element) != AXUIElementGetTypeID() ||
        element->systemWide || !primaryToken(element->token) ||
        element->pid != reader.pid || element->pidVersion != version) {
        CFRelease(element);
        return NULL;
    }
    return element;
}
