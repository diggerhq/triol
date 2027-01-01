// Tirol AppKit interface: shared macros. Original, declarations only.
// Written from Apple's public AppKit documentation (names, signatures and
// enum values are interface facts). No SDK header was read or copied.
#ifndef TIROL_APPKIT_DEFINES_H
#define TIROL_APPKIT_DEFINES_H

#import <Foundation/Foundation.h>

#ifdef __cplusplus
#define APPKIT_EXTERN extern "C"
#else
#define APPKIT_EXTERN extern
#endif

// Foundation normally provides these. Define them only when the Foundation
// in use (a host stub today, N-series later) does not.
#ifndef NS_ENUM
#define NS_ENUM(_type, _name) enum _name : _type _name; enum _name : _type
#endif
#ifndef NS_OPTIONS
#define NS_OPTIONS(_type, _name) enum _name : _type _name; enum _name : _type
#endif

// Classes used only as parameter or return types here. Redundant if
// Foundation already declared them. Lightweight generics are omitted so the
// headers also work with non-generic stub Foundations (same ABI and selectors).
@class NSString, NSArray, NSDate;
typedef NSString *NSRunLoopMode;
typedef double NSTimeInterval;

// Instance-variable hook. The public classes declare no instance variables.
// On the non-fragile ABI (the arm64 Mach-O target) the implementation keeps
// them in @implementation or a class extension and this file is not needed.
// Fragile runtimes (the GCC libobjc host build) need every subclass to see
// the layout, so the implementation may supply <AppKit/TirolIvars.h> on the
// include path, defining TIROL_IVARS_<Class> for each class below. It must be
// the same file for every translation unit that links together.
#if __has_include(<AppKit/TirolIvars.h>)
#import <AppKit/TirolIvars.h>
#endif
#ifndef TIROL_IVARS_NSResponder
#define TIROL_IVARS_NSResponder
#endif
#ifndef TIROL_IVARS_NSEvent
#define TIROL_IVARS_NSEvent
#endif
#ifndef TIROL_IVARS_NSView
#define TIROL_IVARS_NSView
#endif
#ifndef TIROL_IVARS_NSWindow
#define TIROL_IVARS_NSWindow
#endif
#ifndef TIROL_IVARS_NSApplication
#define TIROL_IVARS_NSApplication
#endif

#endif
