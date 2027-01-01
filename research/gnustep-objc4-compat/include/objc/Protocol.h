/* SPDX-License-Identifier: Apache-2.0
 * Tirol N01-1-1 compat shim for <objc/Protocol.h> (original).
 *
 * Gap G1: objc4's <objc/Protocol.h> pulls in <objc/NSObject.h>, which declares
 * the runtime's own root class `@interface NSObject`. libs-base declares and
 * implements its own NSObject, so NSObject.m sees two interfaces for one class.
 * libs-base only needs the `Protocol` type name, which <objc/runtime.h> already
 * provides (`@class Protocol` under Objective-C). The objc4 `@interface Protocol`
 * has no usable methods (they are all marked unavailable), so nothing is lost.
 *
 * The guard macro is the one the objc4 header uses, so a later include of the
 * runtime's Protocol.h through another path is a no-op.
 */
#ifndef _OBJC_PROTOCOL_H_
#define _OBJC_PROTOCOL_H_
#include <objc/runtime.h>
#endif
