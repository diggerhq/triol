/* SPDX-License-Identifier: Apache-2.0
 * X02 TEST CONFIGURATION: L05 stand-in Darwin header (arm64 macOS 11+).
 * Original; declares only what X02 compiles, with values from public Darwin
 * ABI facts listed in vectors/darwin-facts.json.  Not an Apple SDK header.
 */
#pragma once
#include <sys/types.h>
struct iovec { void *iov_base; size_t iov_len; };
