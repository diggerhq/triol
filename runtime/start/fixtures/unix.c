// Signed EL0 probe for Darwin Unix streams and an unlinked F01 buffer.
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
struct vector { char *base; word size; };
struct control { unsigned len, level, type; int fd; };
struct message {
  word name, namelen;
  struct vector *iov;
  word count;
  struct control *control;
  unsigned size, flags;
};
extern int getpid(void);
static int (*volatile pid)(void) = getpid;
int main(void) {
  if (pid() <= 0) return 40;
  struct address name = {sizeof(name), 1, "/tmp/wayland-0"};
  long listener = call(97, 1, 1, 0);
  if (listener == -78) return 78;
  if (listener != 3 || call(97, 2, 1, 0) != -47 || call(97, 1, 2, 0) != -43) return 41;
  long client = call(97, 1, 1, 0);
  if (client != 4 || call(98, client, 1, sizeof(name)) != -14 ||
      call(98, client, (word)&name, sizeof(name)) != -2) return 42;
  if (call(92, client, 2, 1) || call(92, client, 1, 0) != 1) return 43;
  if (call(104, listener, (word)&name, sizeof(name)) || call(106, listener, 1, 0) ||
      call(98, client, (word)&name, sizeof(name))) return 44;
  struct pollfd { int fd; short events, revents; };
  struct pollfd watch[] = {{listener, 1, 0}, {-1, 1, 7}, {31, 0, 0}};
  if (call(230, (word)watch, 3, 0) != 2 || watch[0].revents != 1 ||
      watch[1].revents || watch[2].revents != 32) return 52;
  long server = call(30, listener, 0, 0);
  if (server != 5) return 45;
  watch[0] = (struct pollfd){server, 1, 7};
  if (call(230, (word)watch, 1, 0) || watch[0].revents ||
      call(230, 1, 1, 0) != -14 || call(230, 1, 33, 0) != -22 ||
      call(230, (word)watch, 1, -1) != -35) return 53;
  watch[0].events = 5;
  if (call(230, (word)watch, 1, -1) != 1 || watch[0].revents != 4) return 54;
  const char *path = "/tmp/pool";
  long file = call(5, (word)path, 0xa02, 0600);
  if (file != 6 || call(10, (word)path, 0, 0) || call(5, (word)path, 0, 0) != -2) return 46;
  unsigned pixel = 0x13579bdf;
  if (call(4, file, (word)&pixel, 4) != 4 || call(199, file, 0, 0)) return 47;
  char tag = 'p';
  struct vector iov = {&tag, 1};
  struct control rights = {16, 0xffff, 1, (int)file};
  struct message msg = {0, 0, &iov, 1, &rights, sizeof(rights), 0};
  if (call(28, client, (word)&msg, 0) != 1 || call(6, file, 0, 0)) return 48;
  watch[0].events = 1;
  if (call(230, (word)watch, 1, -1) != 1 || watch[0].revents != 1) return 55;
  tag = 0;
  rights.fd = -1;
  if (call(27, server, (word)&msg, 0) != 1 || tag != 'p' || rights.fd != 6 ||
      rights.level != 0xffff || rights.type != 1 || msg.flags) return 49;
  pixel = 0;
  if (call(3, rights.fd, (word)&pixel, 4) != 4 || pixel != 0x13579bdf) return 50;
  if (call(6, rights.fd, 0, 0) || call(6, client, 0, 0) ||
      call(230, (word)watch, 1, 0) != 1 || watch[0].revents != 16 ||
      call(3, server, (word)&tag, 1) || call(6, server, 0, 0) ||
      call(6, listener, 0, 0) || call(6, listener, 0, 0) != -9) return 51;
  return 37;
}
