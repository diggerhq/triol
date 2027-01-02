// SPDX-License-Identifier: Apache-2.0
// Test-only single-thread loader and a small dictionary fixture for profile 0.
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <optional>
#define WTF_EXTERN_C_BEGIN extern "C" {
#define WTF_EXTERN_C_END }
#define SUPPRESS_UNRETAINED_LOCAL
#define _STORE_IN_DLSYM_SECTION
#define ASSERT(ok) do { if (!(ok)) std::exit(81); } while (0)
#define RELEASE_ASSERT_WITH_MESSAGE(ok, ...) do { if (!(ok)) std::exit(later ? 82 : 80); } while (0)
using Boolean = unsigned char;
using CMVideoCodecType = uint32_t;
using CFStringRef = const char*;
using CFDictionaryRef = const char*;
extern int opens, lookups, calls, refs, closes;
extern bool later;
extern char scenario;
#include "macros.inc"

#define RTLD_NOW 2
void* dlopen(const char*, int);
int dlclose(void*);
#ifdef LOADER
using dispatch_once_t = int;
static void dispatch_once(int* state, void (^body)()) {
    if (!*state) {
        *state = 1;
        body();
    }
}
void* dlopen(const char* path, int mode) {
    ++opens;
    ASSERT(mode == RTLD_NOW);
    ASSERT(!strcmp(path, "/System/Library/Frameworks/VideoToolbox.framework/VideoToolbox"));
    if (strchr("aw", scenario)) return nullptr;
    ++refs;
    return &opens;
}
int dlclose(void* handle) {
    ASSERT(handle == &opens && refs > 0);
    ++closes;
    --refs;
    return 0;
}
static Boolean hardware(CMVideoCodecType codec) {
    ASSERT(codec == 'av01');
    ++calls;
    return scenario == 'y';
}
static CFDictionaryRef capabilities() {
    ++calls;
    return scenario == 'n' ? nullptr : "capabilities";
}
static void* dlsym(void* handle, const char* name) {
    ++lookups;
    if (!handle) return nullptr;
    ASSERT(handle == &opens && refs > 0);
    if (scenario == 'm') return nullptr;
    if (!strcmp(name,"VTIsHardwareDecodeSupported")) return reinterpret_cast<void*>(hardware);
    if (!strcmp(name,"VTCopyAV1DecoderCapabilitiesDictionary")) return reinterpret_cast<void*>(capabilities);
    // Lookup 1 is the dictionary function. The next seven are required
    // capabilities, followed by the optional HDR limit.
    if (scenario >= '2' && scenario <= '9' && lookups == scenario - '0') return nullptr;
    static CFStringRef keys[8];
    ASSERT(lookups >= 2 && lookups <= 9);
    keys[lookups - 2] = name;
    return &keys[lookups - 2];
}
#include "source.inc"
#else
int opens, lookups, calls, refs, closes;
bool later;
char scenario;
#include "header.inc"
namespace WebCore {
struct AV1CodecConfigurationRecord { int profile=0, level=2, chromaSubsampling=110, bitDepth=8; bool monochrome=false; };
struct VideoConfiguration {};
struct MediaCapabilitiesInfo { bool supported=false, powerEfficient=false, smooth=false; };
static bool isMainThread() { return true; }
static bool validateAV1ConfigurationRecord(const auto&) { return scenario != 'i'; }
static bool validateAV1PerLevelConstraints(const auto&,const auto&) { return scenario != 'l'; }
static bool isConfigurationRecordHDR(const auto&) { return false; }
using CFArrayRef = const char*;
using CFNumberRef = const char*;
struct Ref {
    const char* ptr;
    const char* get() const { return ptr; }
    explicit operator bool() const { return ptr; }
};
static Ref adoptCF(const char* p) { return {p}; }
template<class T> static T dynamic_cf_cast(const char* p) { return p; }
static constexpr auto kCFBooleanTrue = "true";
static constexpr int kCFAllocatorDefault=0, kCFNumberSInt16Type=0;
static const char* CFDictionaryGetValue(const char* dict, const char* key) {
    if (!strcmp(dict,"capabilities")) {
        if (!strcmp(key,"kVTDecoderCodecCapability_SupportedProfiles")) return "profiles";
        if (!strcmp(key,"kVTDecoderCodecCapability_PerProfileSupport")) return "perProfile";
    }
    if (!strcmp(dict,"perProfile") && !strcmp(key,"0")) return "profile";
    if (!strcmp(dict,"profile") && !strcmp(key,"kVTDecoderProfileCapability_IsHardwareAccelerated")) return kCFBooleanTrue;
    return nullptr;
}
static const char* CFNumberCreate(int,int,const int16_t* profile) { ASSERT(!*profile); return "0"; }
static int CFArrayGetCount(const char*) { return 1; }
static int CFRangeMake(int,int size) { return size; }
static bool CFArrayContainsValue(const char* array,int,const char*) {
    ASSERT(!strcmp(array,"profiles"));
    return scenario != 'n' && scenario != 'u';
}
static bool CFNumberGetValue(const char*,int,int16_t*) { std::abort(); }
struct String {
    String(const char*) {}
    static String number(int value) { ASSERT(!value); return String("0"); }
    Ref createCFString() { return {"0"}; }
};
template<class T> T parseInteger(String) { std::abort(); }
struct Values { bool contains(int) { std::abort(); } };
static Values makeVector(const char*,auto) { std::abort(); }
bool av1HardwareDecoderAvailableInProcess();
#include "av1.inc"
}

int main(int argc, char** argv) {
    using namespace WebCore;
    ASSERT(argc == 2);
    scenario = argv[1][1];
    if (scenario == 'w') {
        ASSERT(!isVideoToolboxFrameworkAvailable());
        // A pre-existing optional miss consumes the shared once token.
        ASSERT(!VideoToolboxLibrary(false) && opens == 1);
    }
    if (*argv[1] == 'h') {
        setAV1HardwareDecoderAvailable(true);
        ASSERT(av1HardwareDecoderAvailable() && opens == (scenario == 'w'));
        for (int i=0; i<2; ++i)
            ASSERT(av1HardwareDecoderAvailableInProcess() == (scenario == 'y'));
        ASSERT(calls == !!strchr("yn", scenario));
    } else {
        auto result = validateAV1Parameters({}, {});
        ASSERT(bool(result) == !!strchr("y9", scenario));
        if (result) ASSERT(result->supported && result->powerEfficient);
        ASSERT(calls == !!strchr("ynu9", scenario));
        if (scenario >= '2' && scenario <= '9') ASSERT(lookups == scenario - '0');
    }
    bool skipped = strchr("il",scenario);
#ifdef GUARDED
    ASSERT(opens == (skipped ? 0 : scenario == 'a' ? 1 : 2));
    ASSERT(closes == !strchr("awil", scenario));
#else
    ASSERT(opens == !skipped && !closes);
#endif
    ASSERT(refs == !strchr("awil", scenario));
    if (strchr("il",scenario)) ASSERT(!lookups);
    if (scenario == 'm') ASSERT(lookups == 1);
#ifdef GUARDED
    if (strchr("aw",scenario)) ASSERT(!lookups);
    if (scenario == 'a' && argv[1][2] == 'r') {
        later = true;
        VideoToolboxLibrary(false); // must still enter the required-load assertion
        return 83;
    }
    if (scenario == 'a' && argv[1][2] == 'p') {
        scenario = 'y'; // simulate later availability in the host fixture
        ASSERT(VideoToolboxLibrary(false) && opens == 2 && refs == 1);
    }
    if (scenario == 'y')
        ASSERT(VideoToolboxLibrary(false) && opens == 2 && refs == 1);
#endif
}
#endif
