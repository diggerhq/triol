// Host adapters for the pinned C provider and selected WebKit branches.
// The stock control must reach the IPC sentinel and increment the marker.
#include <cassert>
#include <cerrno>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <sys/wait.h>
#include <unistd.h>

static int marks;
static bool noMemory;
[[maybe_unused]] static void sandbox_record_applied() { ++marks; }
[[maybe_unused]] static char* duplicate(const char* s) {
    return noMemory ? nullptr : strdup(s);
}
#define strdup duplicate
extern "C" {
#include "provider.inc"
}
#undef strdup

struct String {
    const char* data() const { return "unsupported"; }
    String utf8() const { return *this; }
};
using CString = String;
namespace FileSystem {
String fileSystemRepresentation(String s) { return s; }
}
struct SandboxInitializationParameters {
    const SandboxInitializationParameters& namedParameterVector() const { return *this; }
    const SandboxInitializationParameters& span() const { return *this; }
    const char* const* data() const { return nullptr; }
    size_t count() const { return 0; }
};
#define SANDBOX_NAMED_EXTERNAL 1
#define ALLOW_DEPRECATED_DECLARATIONS_BEGIN
#define ALLOW_DEPRECATED_DECLARATIONS_END
#define WTFLogAlways(...) ((void)0)
#include "slow.inc"

static bool applySandbox(int, const SandboxInitializationParameters& sandboxInitializationParameters, int) {
    String profileOrProfilePath;
    bool isProfilePath = true;
    bool sandboxProfile = false; // cache directory unavailable
#include "fallback.inc"
    abort();
}

static void initializeSandbox(int parameters, SandboxInitializationParameters sandboxParameters) {
    int dataVaultParentDirectory = 0;
#define CRASH() abort()
#include "guard.inc"
#undef CRASH
}

static void startup() {
    int parameters = 0;
#include "startup.inc"
    _exit(42); // would proceed to initializeProcess and client IPC
}

int main() {
    pid_t pid = fork();
    assert(pid >= 0);
    if (!pid)
        startup();
    int status;
    assert(waitpid(pid, &status, 0) == pid);
    char* first = nullptr;
    const char* params[] = {"HOME", "/private", nullptr};
    int rc = sandbox_init_with_parameters("unsupported", 1, params, &first);
#ifdef STOCK
    assert(WIFEXITED(status) && WEXITSTATUS(status) == 42);
    assert(rc == 0 && marks == 1 && !first);
#else
    assert(WIFSIGNALED(status) && WTERMSIG(status) == SIGABRT);
    assert(rc == -1 && errno == ENOTSUP && first && *first);
    char* second = nullptr;
    assert(sandbox_init_with_parameters(nullptr, 0, nullptr, &second) == -1);
    assert(second && second != first && !strcmp(first, second));
    sandbox_free_error(first);
    sandbox_free_error(second);
    assert(sandbox_init_with_parameters("", 0, nullptr, nullptr) == -1 && errno == ENOTSUP);
    noMemory = true;
    char sentinel = 0;
    char* failed = &sentinel;
    assert(sandbox_init_with_parameters("x", 0, nullptr, &failed) == -1);
    assert(!failed && errno == ENOMEM && !marks);
    sandbox_free_error(failed);
#endif
}
