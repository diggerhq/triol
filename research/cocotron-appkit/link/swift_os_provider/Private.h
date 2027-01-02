// SPDX-License-Identifier: Apache-2.0
// Prefix only the private copy of L10 compiled into this image.
#define os_log_create l10_create
#define os_log_type_enabled l10_enabled
#define _os_log_impl l10_impl
#include "oslog.h"
