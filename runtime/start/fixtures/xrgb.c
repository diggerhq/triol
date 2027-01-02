#include "xrgb.h"
// Signed Darwin EL0 client for the X01 wl_shm/xdg-shell subset, using native
// little-endian Wayland words. Leave the connection live for EL1 readback.
typedef unsigned long word;
static long call(long nr, word a, word b, word c) {
  register long x0 __asm__("x0") = a;
  register word x1 __asm__("x1") = b;
  register word x2 __asm__("x2") = c;
  register long x16 __asm__("x16") = nr;
  __asm__ volatile("svc #0x80\n\tcneg x0, x0, cs" : "+r"(x0), "+r"(x1)
                   : "r"(x2), "r"(x16) : "cc", "memory");
  return x0;
}
struct address { unsigned char len, family; char path[104]; };
struct vector { const unsigned *base; word size; };
struct control { unsigned len, level, type; int fd; };
struct message {
  word name, namelen;
  struct vector *iov;
  word count;
  struct control *control;
  unsigned size, flags;
};
enum { DISPLAY=1, REGISTRY, FIRST, COMPOSITOR, SHM, WM, SURFACE, ROLE, TOP,
       POOL, BUFFER, LAST };
#define HEADER(bytes, op) (((bytes) << 16) | (op))
#define SEND(array) (call(4, sock, (word)(array), sizeof(array)) == sizeof(array))

// Read one complete event even if a stream read crosses a chunk boundary.
static int receive(int sock, unsigned *event) {
  unsigned size = 8, pos = 0;
  while (pos < size) {
    long n = call(3, sock, (word)event + pos, size - pos);
    if (n <= 0) return 0;
    pos += n;
    if (pos == 8) {
      size = event[1] >> 16;
      if (size < 8 || size > 64 || size % 4) return 0;
    }
  }
  return 1;
}

// Convert a matching registry.global into registry.bind, retaining the
// advertised name and padded interface string. Bind only after the roundtrip.
static int bind_global(int sock, unsigned *event, const char *iface, unsigned len,
                       unsigned id, unsigned scale) {
  unsigned words = (len + 3) / 4;
  if (event[1] != HEADER(20 + 4 * words, 0) || event[3] != len ||
      !event[4 + words]) return 0;
  for (unsigned i = 0; i < len; ++i)
    if (((char *)&event[4])[i] != iface[i]) return 0;
  unsigned size = 24 + 4 * words;
  event[1] = HEADER(size, 0);
  unsigned version = id == COMPOSITOR ? (scale == 2 ? 3 : 1) : 1;
  if (event[4 + words] < version) return 0;
  event[4 + words] = version;
  event[5 + words] = id;
  return call(4, sock, (word)event, size) == size;
}

int tirol_present_xrgb(const void *pixels, word bytes, unsigned width,
                       unsigned height, word stride, unsigned scale) {
  if (!pixels || !width || !height || width > 800 || height > 600 ||
      (scale != 1 && scale != 2) || width % scale || height % scale) return 57;
  word row = width * 4;
  if (stride < row || bytes < row || bytes - 1 > ~0UL - (word)pixels ||
      (height - 1) > (bytes - row) / stride) return 57;
  long sock;
  unsigned event[16];
#ifdef C05_REPEAT
  // Single-threaded, one boot. A protocol failure poisons this connection.
  static int saved;
  static unsigned frames, first_width, first_height, first_scale;
  if (frames >= 2) return 59;
  if (frames && (width != first_width || height != first_height || scale != first_scale))
    return 57;
  int second = frames == 1;
  frames = 2;
  if (second) {
    sock = saved;
    goto submit;
  }
#endif
  static const struct address name = {sizeof(name), 1, "/tmp/wayland-0"};
  sock = call(97, 1, 1, 0);
  if (sock == -78) return 78;
  if (sock < 0 || call(98, sock, (word)&name, sizeof(name))) return 41;

  static const unsigned hello[] = {
    DISPLAY, HEADER(12, 1), REGISTRY, DISPLAY, HEADER(12, 0), FIRST
  };
  if (!SEND(hello)) return 42;
  unsigned globals[4][16];
  for (int i = 0; i < 4; ++i)
    if (!receive(sock, globals[i]) || globals[i][0] != REGISTRY) return 43;
  if (!receive(sock, event) || event[0] != FIRST || event[1] != HEADER(12, 0) ||
      !receive(sock, event) || event[0] != DISPLAY || event[1] != HEADER(12, 1) ||
      event[2] != FIRST) return 44;
  unsigned mask = 0;
  for (int i = 0; i < 4; ++i) {
#define BIND(iface, id) bind_global(sock, globals[i], iface, sizeof(iface), id, scale)
    if (BIND("wl_compositor", COMPOSITOR)) mask |= 1;
    else if (BIND("wl_shm", SHM)) mask |= 2;
    else if (BIND("xdg_wm_base", WM)) mask |= 4;
  }
  if (mask != 7) return 45;
  static const unsigned setup[] = {
    COMPOSITOR, HEADER(12, 0), SURFACE,
    WM, HEADER(16, 2), ROLE, SURFACE,
    ROLE, HEADER(12, 1), TOP,
    SURFACE, HEADER(8, 6) // initial empty commit
  };
  if (!SEND(setup)) return 46;
  for (unsigned fmt = 0; fmt < 2; ++fmt)
    if (!receive(sock, event) || event[0] != SHM ||
        event[1] != HEADER(12, 0) || event[2] != fmt) return 47;
  if (!receive(sock, event) || event[0] != TOP || event[1] != HEADER(20, 0) ||
      !receive(sock, event) || event[0] != ROLE || event[1] != HEADER(12, 0)) return 48;
  unsigned ack[] = {ROLE, HEADER(12, 4), event[2]};
  if (!SEND(ack)) return 49;

#ifdef C05_REPEAT
submit:
  ;
#endif
  const char *path = "/tmp/tirol-xrgb";
  long fd = call(5, (word)path, 0xa02, 0600);
  if (fd < 0) return 50;
  int failed = call(10, (word)path, 0, 0) != 0;
  for (unsigned y = 0; !failed && y < height; ++y) {
    word start = (word)pixels + y * stride;
    failed = call(4, fd, start, row) != (long)row;
  }
  if (failed) {
    call(6, fd, 0, 0);
    return 50;
  }
  const unsigned pool[] = {SHM, HEADER(16, 0), POOL, width * height * 4};
  struct vector iov = {pool, sizeof(pool)};
  struct control rights = {16, 0xffff, 1, (int)fd};
  struct message msg = {0, 0, &iov, 1, &rights, sizeof(rights), 0};
  long sent = call(28, sock, (word)&msg, 0);
  if (call(6, fd, 0, 0) || sent != sizeof(pool)) return 51;

  const unsigned create[] = {
    POOL, HEADER(32, 0), BUFFER, 0, width, height, width*4, 1, // XRGB8888
    POOL, HEADER(8, 1),
  };
  if (!SEND(create)) return 52;
  if (scale == 2) {
    const unsigned set_scale[] = {SURFACE, HEADER(12, 8), scale};
    if (!SEND(set_scale)) return 52;
  }
  const unsigned paint[] = {
    SURFACE, HEADER(20, 1), BUFFER, 0, 0,
    SURFACE, HEADER(24, 2), 0, 0, width/scale, height/scale,
#ifndef SKIP_COMMIT
    SURFACE, HEADER(8, 6),
#endif
    DISPLAY, HEADER(12, 0), LAST
  };
  if (!SEND(paint)) return 52;
  if (!receive(sock, event) || event[0] != DISPLAY || event[1] != HEADER(12, 1) ||
      event[2] != POOL) return 56;
#ifndef SKIP_COMMIT
  if (!receive(sock, event) || event[0] != BUFFER || event[1] != HEADER(8, 0)) return 53;
#endif
  if (!receive(sock, event) || event[0] != LAST || event[1] != HEADER(12, 0) ||
      !receive(sock, event) || event[0] != DISPLAY || event[1] != HEADER(12, 1) ||
      event[2] != LAST) return 54;
#ifndef SKIP_COMMIT
#ifdef C05_REPEAT
  if (!second) {
    // X01 copied the committed texture. Retire the immutable snapshot and
    // wait for delete_id before reusing the buffer ID for a new file.
    const unsigned destroy[] = {BUFFER, HEADER(8, 0)};
    if (!SEND(destroy) || !receive(sock, event) || event[0] != DISPLAY ||
        event[1] != HEADER(12, 1) || event[2] != BUFFER) return 56;
    saved = sock;
    first_width = width;
    first_height = height;
    first_scale = scale;
    frames = 1;
    return 0;
  }
#endif
  if (!receive(sock, event) || event[0] != TOP || event[1] != HEADER(8, 1)) return 55;
#endif
  return 0;
}
