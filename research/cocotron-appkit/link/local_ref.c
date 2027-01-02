// Process-local FSRef experiment. The opaque reference can be unaligned.
#include <stdint.h>
#include <string.h>
#include <sys/stat.h>
#include <pthread.h>
#include <errno.h>
#ifdef LOCAL_REF_TEST
typedef struct { unsigned char bytes[80]; } RefData;
#else
#include <darling/emulation/linux_premigration/ext/file_handle.h>
#endif

enum { slots = 32, capacity = 4096 };
typedef struct {
    uint64_t serial, device, inode;
    unsigned char reserved[56];
} Key;
_Static_assert(sizeof(Key) == sizeof(RefData), "FSRef width");
static struct {
    Key key;
    int follow;
    char path[capacity];
} entries[slots];
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static uint64_t last;

static int identify(const char *path, int follow, struct stat *st) {
    return follow ? stat(path, st) : lstat(path, st);
}

int sys_name_to_handle(const char *name, RefData *ref, int follow) {
    if (!name || !ref || name[0] != '/') return -EINVAL;
    size_t length = 0;
    while (length < capacity && name[length]) ++length;
    if (length == capacity) return -ENAMETOOLONG;
    struct stat st;
    if (identify(name, follow, &st)) return -errno;
    Key key = {0, st.st_dev, st.st_ino, {0}};
    int err = pthread_mutex_lock(&lock);
    if (err) return -err;
    for (int i = 0; i < slots; ++i) {
        Key existing = entries[i].key;
        if (existing.serial && existing.device == key.device && existing.inode == key.inode) {
            key.serial = existing.serial;
            break;
        }
    }
    if (!key.serial) {
        if (last == UINT64_MAX) {
            pthread_mutex_unlock(&lock);
            return -EOVERFLOW;
        }
        key.serial = ++last;
    }
    unsigned index = key.serial % slots;
    entries[index].key = key;
    entries[index].follow = follow;
    for (size_t i = 0; i <= length; ++i) entries[index].path[i] = name[i];
    pthread_mutex_unlock(&lock);
    for (size_t i = 0; i < sizeof key; ++i)
        ((unsigned char *)ref)[i] = ((unsigned char *)&key)[i];
    return 0;
}

int sys_handle_to_name(RefData *ref, char name[4096]) {
    if (!ref || !name) return -EINVAL;
    Key key;
    memcpy(&key, ref, sizeof key);
    if (!key.serial) return -ENOENT;
    unsigned index = key.serial % slots;
    char path[capacity];
    int err = pthread_mutex_lock(&lock);
    if (err) return -err;
    if (memcmp(&key, &entries[index].key, sizeof key)) {
        pthread_mutex_unlock(&lock);
        return -ENOENT;
    }
    int follow = entries[index].follow;
    size_t size = strlen(entries[index].path) + 1;
    for (size_t i = 0; i < size; ++i) path[i] = entries[index].path[i];
    pthread_mutex_unlock(&lock);
    struct stat st;
    if (identify(path, follow, &st)) return -errno;
    if (key.device != (uint64_t)st.st_dev || key.inode != (uint64_t)st.st_ino) return -ENOENT;
    for (size_t i = 0; i < size; ++i) name[i] = path[i];
    return 0;
}

#ifdef LOCAL_REF_TEST
#include <assert.h>
#include <stdio.h>
#include <unistd.h>
int main(void) {
    char path[capacity], out[capacity] = "unchanged";
    assert(getcwd(path, sizeof path - 32));
    char *leaf = path + strlen(path);
    strcpy(leaf, "/file");
    char longpath[capacity];
    memset(longpath, 47, sizeof longpath);
    RefData file, link, target, bad = {0};
    assert(sys_name_to_handle(longpath, &file, 0) == -ENAMETOOLONG);
    assert(sys_handle_to_name(&bad, out) && sys_name_to_handle("file", &file, 1));
    assert(sys_name_to_handle(path, &file, 1));
    assert(!mkdir("file", 0700) && !symlink("file", "link"));
    assert(!sys_name_to_handle(path, &file, 1));
    strcpy(leaf, "/link");
    assert(!sys_name_to_handle(path, &link, 0) && !sys_name_to_handle(path, &target, 1));
    assert(!memcmp(&target, &file, sizeof file) && memcmp(&link, &file, sizeof file));
    assert(!rename("file", "old") && !mkdir("file", 0700));
    assert(sys_handle_to_name(&file, out) && !strcmp(out, "unchanged"));
    assert(!sys_handle_to_name(&link, out) && !strcmp(out, path));
    bad = link;
    bad.bytes[79] ^= 1;
    assert(sys_handle_to_name(&bad, out));
    for (int i = 0; i < slots; ++i) {
        sprintf(leaf, "/dir%d", i);
        assert(!mkdir(path, 0700) && !sys_name_to_handle(path, &target, 1));
    }
    assert(sys_handle_to_name(&link, out));
    assert(!sys_handle_to_name(&target, out) && !strcmp(out, path));
    return 0;
}
#endif
