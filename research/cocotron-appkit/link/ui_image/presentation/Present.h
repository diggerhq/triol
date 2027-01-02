// SPDX-License-Identifier: Apache-2.0
#pragma once
@class NSView;
double TirolWidth(NSView * _Nonnull view);
double TirolHeight(NSView * _Nonnull view);
int TirolPresent(NSView * _Nonnull view, const unsigned char * _Nonnull rgba, int width, int height);
