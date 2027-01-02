// SPDX-License-Identifier: Apache-2.0
#include <CoreFoundation/CFArray.h>
#include <CoreFoundation/CFDictionary.h>
#include <CoreFoundation/CFString.h>
#include <CoreFoundation/CFNumber.h>
#include <pthread.h>
#include <stdlib.h>
#include <stdbool.h>
#include <string.h>
#include <assert.h>
#include "legacy.h"
typedef struct OpaqueTSMDocumentID *TSMDocumentID;
typedef int32_t OSStatus;
typedef int16_t OSErr;
typedef uint32_t UInt32, InterfaceTypeList[1], TSMDocumentPropertyTag;
#ifndef __APPLE__
enum { noErr = 0 };
#endif
enum { paramErr = -50, memFullErr = -108, tsmInvalidDocIDErr = -2505,
       tsmDocNotActiveErr = -2507, tsmDocPropertyNotFoundErr = -2528,
       tsmDocPropertyBufferTooSmallErr = -2529, kTSMDocumentEnabledInputSourcesPropertyTag = 0x656e6973 };
