#include <dlfcn.h>
#include <string.h>
#include <unistd.h>
#include "count.h"

static void report(const char *line) {
    (void)write(2, line, strlen(line));
    (void)write(2, "\n", 1);
}

// One nibble per library. Consume loader errors before any other call.
static int inspectLibrary(const char *path, int llvm) {
    const char *name = llvm ? "LLVMGetVersion" : "vkGetInstanceProcAddr";
    report(path);
    (void)dlerror();
    void *handle = dlopen(path, RTLD_LAZY);
    const char *error = dlerror();
    if (!handle) {
        report("open failed");
        report(error ? error : "no loader error");
        return 1;
    }

    report(name);
    (void)dlerror();
    void *symbol = dlsym(handle, name);
    error = dlerror();
    int result = 0;
    if (error || !symbol) {
        report("symbol failed");
        report(error ? error : "no loader error");
        result = 2;
    } else if (llvm) {
        unsigned major = 0, minor = 0, patch = 0;
        typedef void (*Version)(unsigned *, unsigned *, unsigned *);
        Version version = (Version)symbol;
        version(&major, &minor, &patch);
        report("LLVM major");
        char digits[32];
        size_t length = formatCount(digits, major);
        (void)write(2, digits, length);
        if (major != 21) result = 3;
    } else {
        report("Vulkan symbol found");
    }

    (void)dlerror();
    int closed = dlclose(handle);
    error = dlerror();
    if (closed || error) {
        report("close failed");
        report(error ? error : "no loader error");
        result |= 4;
    }
    return result;
}

static int inspectDependencies(const char *llvm, const char *vulkan) {
    int first = inspectLibrary(llvm, 1);
    int second = inspectLibrary(vulkan, 0);
    return first | (second << 4);
}
