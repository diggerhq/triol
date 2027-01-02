// SPDX-License-Identifier: Apache-2.0
// Single-threaded test harness. No framework is linked or installed.
using GLuint = unsigned;
using uint32_t = unsigned;
using PlatformGPUID = unsigned long long;
using GLint = int;
using CGLError = int;
using CGLRendererInfoObj = void*;
using CGLRendererProperty = int;
enum { kCGLNoError, kCGLRPAccelerated, kCGLRPRegistryIDLow, kCGLRPRegistryIDHigh };
#define WTF_EXTERN_C_BEGIN extern "C" {
#define WTF_EXTERN_C_END }
#define PAL_EXPORT
#define RTLD_NOW 2
#define RELEASE_ASSERT_WITH_MESSAGE(ok, ...) do { if (!(ok)) fail(80); } while (0)
extern "C" [[noreturn]] void fail(int) asm("exit");
using dispatch_once_t = int;
static void dispatch_once(int* once, void (^body)()) {
    if (!*once) {
        *once = 1;
        body();
    }
}
static char scenario;
static int handle, object, opened, queries, descriptions, destroys;
static void* dlopen(const char* name, int mode) {
    if (++opened != 1 || mode != RTLD_NOW || __builtin_strcmp(name, "/System/Library/Frameworks/OpenGL.framework/OpenGL"))
        fail(81);
    return scenario == 'a' ? nullptr : &handle;
}
static int query(unsigned mask, void** info, int* count) {
    if (mask != 1 || ++queries != 1) fail(82);
    if (scenario == 'e') return 1;
    *count = 1;
    *info = &object;
    return 0;
}
static int describe(void* info, int index, int property, int* value) {
    if (info != &object || index || property != ++descriptions || destroys) fail(83);
    *value = property == kCGLRPAccelerated ? scenario != 's' :
        property == kCGLRPRegistryIDLow ? int(0x87654321u) : int(0xfedcba98u);
    return scenario == '0' + property;
}
static int destroy(void* info) {
    if (info != &object || ++destroys != 1) fail(84);
    return 0;
}
static void* dlsym(void* h, const char* name) {
    if (h != &handle) fail(85);
    if (!__builtin_strcmp(name, "CGLQueryRendererInfo"))
        return scenario == 'q' ? nullptr : reinterpret_cast<void*>(query);
    if (!__builtin_strcmp(name, "CGLDescribeRenderer"))
        return scenario == 'd' ? nullptr : reinterpret_cast<void*>(describe);
    if (!__builtin_strcmp(name, "CGLDestroyRendererInfo"))
        return scenario == 'x' ? nullptr : reinterpret_cast<void*>(destroy);
    fail(86);
}
#include "pal.inc"
#include "renderer.inc"

int main(int argc, char** argv) {
    if (argc != 2) return 1;
    scenario = argv[1][0];
    auto result = gpuIDForDisplayMask(1);
    if (opened != 1) return 2;
    if (scenario == 'a' || scenario == 'q' || scenario == 'd' || scenario == 'x')
        return result || queries || descriptions || destroys;
    if (queries != 1) return 3;
    if (scenario == 'e') return result || descriptions || destroys;
    int expected = scenario == 's' ? 1 : scenario == 'f' ? 3 : scenario - '0';
    if (descriptions != expected || destroys != 1) return 4;
    return result != (scenario == 'f' ? 0xfedcba9887654321ULL : 0);
}
