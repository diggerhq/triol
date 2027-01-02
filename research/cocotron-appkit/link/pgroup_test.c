/* Host-only check against the pinned L04 attribute representation. */
#include <assert.h>
#include <errno.h>
#include <string.h>
int posix_spawnattr_setpgroup(void **, int);

int main(void) {
    unsigned char attr[248];
    void *handle = 0;
    errno = 41;
    assert(posix_spawnattr_setpgroup(NULL, 1) == 22);
    assert(posix_spawnattr_setpgroup(&handle, 1) == 22);
    handle = &attr;
    memset(&attr, 0xa5, sizeof attr);
    const int groups[] = {0x12345678, -1, 0};
    for (unsigned i = 0; i < sizeof groups / sizeof groups[0]; ++i) {
        unsigned char expected[248];
        memset(expected, 0xa5, sizeof expected);
        memcpy(expected + 12, groups + i, 4);
        assert(posix_spawnattr_setpgroup(&handle, groups[i]) == 0);
        assert(handle == &attr && memcmp(&attr, expected, sizeof attr) == 0);
    }
    assert(errno == 41);
}
