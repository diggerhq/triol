# SPDX-License-Identifier: Apache-2.0
cmake_language(DEFER CALL set_property TARGET JavaScriptCore APPEND_STRING PROPERTY LINK_FLAGS " -Wl,-undefined,error ${CMAKE_BINARY_DIR}/policy.o ${CMAKE_BINARY_DIR}/../libs/System/Library/Frameworks/CoreServices.framework/Versions/A/Frameworks/Metadata.framework/Versions/A/Metadata")
