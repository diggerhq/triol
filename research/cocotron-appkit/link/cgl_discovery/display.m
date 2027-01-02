// SPDX-License-Identifier: Apache-2.0
// Observe the single-screen CPU profile without opening a window or GL context.
#import <CoreGraphics/CGDirectDisplay.h>
#ifdef TIROL_CHECK_SCREEN
#import <AppKit/NSScreen.h>
#endif
#include <dlfcn.h>
#include <unistd.h>

#define MARK(line) do { if (write(1, line "\n", sizeof(line)) != sizeof(line)) return 40; } while (0)

int main(void) {
    @autoreleasepool {
        uint32_t na = 0, no = 0;
        CGDirectDisplayID active[2] = {0}, online[2] = {0};
        if (CGGetActiveDisplayList(2, active, &na) || na != 1 || active[0] != 1) return 41;
        if (CGGetOnlineDisplayList(2, online, &no) || no != 1 || online[0] != active[0]) return 42;
        CGDirectDisplayID main = CGMainDisplayID();
        if (main != online[0] || !CGDisplayIsActive(main) || !CGDisplayIsOnline(main)) return 43;
        CGOpenGLDisplayMask mask = CGDisplayIDToOpenGLDisplayMask(main);
        if (mask != 1 || CGOpenGLDisplayMaskToDisplayID(mask) != main) return 44;
        if (CGDisplayIDToOpenGLDisplayMask(0) || CGDisplayIDToOpenGLDisplayMask(2) ||
            CGOpenGLDisplayMaskToDisplayID(0) || CGOpenGLDisplayMaskToDisplayID(2)) return 45;
        MARK("CG main=active=online=1 mask=1");

        // A broken loader must not pass as an optional-framework miss.
        void *cg = dlopen("/System/Library/Frameworks/CoreGraphics.framework/Versions/A/CoreGraphics", RTLD_NOW);
        if (!cg) return 46;
        void *address = dlsym(cg, "CGDisplayIDToOpenGLDisplayMask");
        if (!address || ((CGOpenGLDisplayMask (*)(CGDirectDisplayID))address)(main) != mask)
            return 47;
        if (dlclose(cg)) return 48;

        // Same path and mode as PAL's OpenGLLibrary(true). Do not call
        // the required wrappers to test whether the framework is present.
        void *gl = dlopen("/System/Library/Frameworks/OpenGL.framework/OpenGL", RTLD_NOW);
        if (gl) {
            int complete = dlsym(gl, "CGLQueryRendererInfo") &&
                dlsym(gl, "CGLDescribeRenderer") && dlsym(gl, "CGLDestroyRendererInfo");
            if (dlclose(gl)) return 49;
            return complete ? 50 : 51;
        }
        MARK("OpenGL unavailable");
#ifdef TIROL_CHECK_SCREEN
        NSArray *screens = [NSScreen screens];
        if ([screens count] != 1) return 52;
        NSScreen *screen = [screens objectAtIndex:0];
        NSNumber *number = [[screen deviceDescription] objectForKey:@"NSScreenNumber"];
        if (!number) return 53;
        CGDirectDisplayID screenID = [number intValue];
        if (!screenID) {
            MARK("NSScreenNumber=0 mask=0");
            return 54;
        }
        if (screenID != main || CGDisplayIDToOpenGLDisplayMask(screenID) != mask) return 55;
        MARK("NSScreenNumber=1 mask=1");
#endif
    }
    return 37;
}
