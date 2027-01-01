/* SPDX-License-Identifier: Apache-2.0
 * X02 TEST CONFIGURATION: L05 stand-in Darwin header (arm64 macOS 11+).
 * Original; declares only what X02 compiles, with values from public Darwin
 * ABI facts listed in vectors/darwin-facts.json.  Not an Apple SDK header.
 */
#pragma once
/* "C" locale only, inline: no libSystem import. */
static inline int isdigit(int c) { return c >= 0x30 && c <= 0x39; }
static inline int isspace(int c) { return c == 0x20 || (c >= 0x09 && c <= 0x0d); }
static inline int isalpha(int c) { return (c | 0x20) >= 0x61 && (c | 0x20) <= 0x7a; }
static inline int isalnum(int c) { return isdigit(c) || isalpha(c); }
static inline int isprint(int c) { return c >= 0x20 && c < 0x7f; }
