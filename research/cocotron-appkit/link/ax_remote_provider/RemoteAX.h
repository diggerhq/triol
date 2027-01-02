// SPDX-License-Identifier: Apache-2.0
#pragma once
#include <HIServices/AXUIElement.h>

// Private boundary. Both results follow the Core Foundation Create rule.
CFDataRef TirolAXCopyRemoteToken(AXUIElementRef local);
AXUIElementRef TirolAXCreateRemoteElement(CFDataRef data);
