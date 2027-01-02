// SPDX-License-Identifier: Apache-2.0
#pragma once
#include <CoreFoundation/CFArray.h>
#include <CoreFoundation/CFError.h>
#include <CoreFoundation/CFString.h>

typedef struct Scanner *DDScannerRef;
typedef struct Result *DDResultRef;
typedef struct Query *DDScanQueryRef;

DDScannerRef DDScannerCreate(unsigned, CFIndex, CFErrorRef *);
DDScanQueryRef DDScanQueryCreateFromString(CFAllocatorRef, CFStringRef, CFRange);
Boolean DDScannerScanQuery(DDScannerRef, DDScanQueryRef);
CFArrayRef DDScannerCopyResultsWithOptions(DDScannerRef, CFIndex);
CFTypeID DDResultGetCFTypeID(void);
CFRange DDResultGetRange(DDResultRef);
