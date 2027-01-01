/* H03 fixture: Hello.app/Contents/MacOS/Hello, arm64 slice (original, Apache-2.0).
 *
 * argv[1] is the host challenge as 32 lower-case hex digits. main decodes it and writes the
 * 16 bytes to stdout through libSystem's `write`. It returns 37 only if argv[0] is the
 * bundle path the guest resolved from Info.plist (so the launch came through the bundle),
 * write returned 16 and getpid gave a positive pid; otherwise a status in 80..89.
 * Imports go through bound pointers, not stubs (runtime/start/fixtures/prog.c explains). */
typedef long ssize_t;
typedef unsigned long size_t;
ssize_t write(int, const void *, size_t);
int getpid(void);

static ssize_t (*volatile const p_write)(int, const void *, size_t) = write;
static int (*volatile const p_getpid)(void) = getpid;

static const char want0[] = "/Applications/Hello.app/Contents/MacOS/Hello";

static int hexval(char c) {
  if (c >= '0' && c <= '9') return c - '0';
  if (c >= 'a' && c <= 'f') return c - 'a' + 10;
  return -1;
}

int main(int argc, char **argv) {
  unsigned char buf[16];
  if (argc != 2) return 80;
  const char *h = argv[1];
  for (int i = 0; i < 16; i++) {
    int hi = hexval(h[2 * i]), lo = hi < 0 ? -1 : hexval(h[2 * i + 1]);
    if (lo < 0) return 81;
    buf[i] = (unsigned char)(hi << 4 | lo);
  }
  if (h[32] != 0) return 81;
  if (p_write(1, buf, sizeof buf) != (ssize_t)sizeof buf) return 83;
  for (int i = 0; i < (int)sizeof want0; i++)
    if (argv[0][i] != want0[i]) return 84;
  if (p_getpid() <= 0) return 85;
  return 37;
}
