// Host stand-ins for the L04 imports: file calls go to the real host files
// under a fixture root, and __error is the host errno.
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <unistd.h>
const char *shim_root = "tests/fixtures";
int shim_fail_read_after = -1; // fail the Nth read call (0-based), -1 never
int shim_open_count;
static int reads;
int __open_nocancel(const char *path, int flags, int mode) {
  char full[512];
  snprintf(full, sizeof full, "%s%s", shim_root, path);
  shim_open_count++;
  reads = 0;
  errno = 999; // the library must hide this from its caller
  return open(full, flags, mode);
}
long __read_nocancel(int fd, void *buf, size_t n) {
  if (shim_fail_read_after >= 0 && reads++ == shim_fail_read_after) {
    errno = EIO;
    return -1;
  }
  errno = 998;
  // Small reads exercise lines that span buffer refills.
  return read(fd, buf, n > 7 ? 7 : n);
}
int __close_nocancel(int fd) {
  errno = 997;
  return close(fd);
}
int *__error(void) { return &errno; }
