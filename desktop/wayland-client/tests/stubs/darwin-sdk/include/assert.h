/* SPDX-License-Identifier: Apache-2.0
 * X02 TEST CONFIGURATION: L05 stand-in Darwin header (arm64 macOS 11+).
 * Original; declares only what X02 compiles, with values from public Darwin
 * ABI facts listed in vectors/darwin-facts.json.  Not an Apple SDK header.
 */
#pragma once
void __assert_rtn(const char *, const char *, int, const char *) __attribute__((noreturn));
#ifdef NDEBUG
#define assert(e) ((void)0)
#else
#define assert(e) ((e) ? (void)0 : __assert_rtn(__func__, __FILE__, __LINE__, #e))
#endif
