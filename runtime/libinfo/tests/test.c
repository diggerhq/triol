// Host tests for L11: positive cases, negative controls and wire checks.
#include "../libinfo.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>
int *__error(void);
#define E (*__error())
extern const char *shim_root;
extern int shim_fail_read_after, shim_open_count;
extern int fake_lookups, fake_deallocs, fake_calls, fake_server_up, fake_fault;
extern unsigned char fake_last[292];
extern unsigned int bootstrap_port;
int run_probe(void);

static void directory(void) {
  E = 1234;
  struct passwd *p = getpwnam("root");
  assert(p && !strcmp(p->pw_name, "root") && !strcmp(p->pw_passwd, "*"));
  assert(p->pw_uid == 0 && p->pw_gid == 0 && !p->pw_change && !p->pw_expire);
  assert(!strcmp(p->pw_class, "") && !strcmp(p->pw_gecos, "System Administrator"));
  assert(!strcmp(p->pw_dir, "/var/root") && !strcmp(p->pw_shell, "/bin/sh"));
  assert(E == 1234);
  p = getpwuid(4294967294u);
  assert(p && !strcmp(p->pw_name, "nobody") && p->pw_gid == 4294967294u);
  assert(getpwnam("tirol")->pw_uid == 501);
  assert(!strcmp(getpwuid(9999)->pw_gecos, "Shadow")); // first match per key
  assert(getpwnam("last") && !strcmp(getpwnam("last")->pw_gecos, "no newline"));
  // Negative control: absent user gives NULL, errno unchanged, and the
  // previous result stays intact.
  p = getpwnam("daemon");
  E = 4321;
  assert(getpwnam("tirol-l11-absent") == NULL && E == 4321);
  assert(getpwuid(4242) == NULL && E == 4321);
  assert(!strcmp(p->pw_name, "daemon") && p->pw_uid == 1);
  assert(getpwnam(NULL) == NULL && getpwnam("") == NULL && E == 4321);
  const char *bad[] = {"badcount", "badversion", "baduid", "bigid",
                       "typo", "overlong", "nul"};
  for (unsigned i = 0; i < sizeof bad / sizeof *bad; i++)
    assert(getpwnam(bad[i]) == NULL);
  for (uid_t u = 600; u < 610; u++)
    assert(getpwuid(u) == NULL || u == 607);
  assert(getpwuid(607) && !strcmp(getpwuid(607)->pw_name, "last"));

  struct group *g = getgrnam("wheel");
  assert(g && g->gr_gid == 0 && !strcmp(g->gr_mem[0], "root") && !g->gr_mem[1]);
  g = getgrgid(20);
  assert(g && !strcmp(g->gr_name, "staff"));
  g = getgrgid(4294967295u);
  assert(g && !strcmp(g->gr_name, "nogroup") && g->gr_mem[0] == NULL);
  assert(getgrnam("emptymember") == NULL && getgrnam("trailing") == NULL);
  assert(getgrgid(700) == NULL && getgrnam("absent") == NULL && E == 4321);

  // A missing store and a read error mid-file are both "not found".
  shim_root = "tests/no-such-root";
  assert(getpwnam("root") == NULL && E == 4321);
  shim_root = "tests/fixtures";
  // Fail the read that would complete tirol's record: the shim reads 7 bytes
  // at a time, so the last good read ends inside "/bin/zsh" and a reader that
  // kept the partial line would return a cut shell such as "/bin/z".
  FILE *f = fopen("tests/fixtures/etc/tirol/directory.v0", "rb");
  char text[8192];
  size_t len = fread(text, 1, sizeof text, f);
  fclose(f);
  text[len] = 0;
  long zsh = strstr(text, "/Users/tirol|/bin/zsh") - text + 13;
  shim_fail_read_after = (int)(zsh / 7) + 1;
  assert(7 * shim_fail_read_after > zsh && 7 * shim_fail_read_after <= zsh + 7);
  assert(getpwnam("tirol") == NULL && E == 4321);
  shim_fail_read_after = 3;
  assert(getpwnam("tirol") == NULL && E == 4321);
  // The same fault in the hosts file: addresses read before it are dropped.
  shim_fail_read_after = 50; // 350 bytes: inside the "many" lines
  assert(getaddrinfo("many", NULL, NULL, &(struct addrinfo *){0}) == EAI_NONAME);
  shim_fail_read_after = -1;
  assert(getpwnam("tirol") && !strcmp(getpwnam("tirol")->pw_shell, "/bin/zsh"));
}

static int count(struct addrinfo *a) {
  int n = 0;
  for (; a; a = a->ai_next)
    n++;
  return n;
}
static const uint8_t *bytes(struct addrinfo *a) {
  return a->ai_family == AF_INET
             ? (const uint8_t *)&((struct sockaddr_in *)a->ai_addr)->sin_addr
             : ((struct sockaddr_in6 *)a->ai_addr)->sin6_addr.s6_addr;
}

static void resolver(void) {
  E = 55;
  struct hostent *h = gethostbyname("LocalHost");
  assert(h && !strcmp(h->h_name, "localhost") && h->h_addrtype == AF_INET);
  assert(h->h_length == 4 && !memcmp(h->h_addr, "\x7f\0\0\1", 4));
  assert(!h->h_addr_list[1] && !h->h_aliases[0]);
  h = gethostbyname("tirol-guest");
  assert(h && !strcmp(h->h_name, "tirol-guest.local"));
  assert(!strcmp(h->h_aliases[0], "tirol-guest") && !h->h_aliases[1]);
  assert(!memcmp(h->h_addr, "\x0a\0\x02\x0f", 4));
  h = gethostbyname("10.9.8.7");
  assert(h && !memcmp(h->h_addr, "\x0a\x09\x08\x07", 4));
  assert(gethostbyname("tirol-l11-absent.invalid") == NULL && h_errno == 1);
  assert(gethostbyname("bogus") == NULL && gethostbyname("linklocal") == NULL);
  assert(E == 55);

  struct addrinfo hints = {0}, *res = (void *)1, *a;
  assert(getaddrinfo("localhost", "80", NULL, &res) == 0 && count(res) == 4);
  a = res;
  int want[4][3] = {{AF_INET6, SOCK_DGRAM, IPPROTO_UDP},
                    {AF_INET6, SOCK_STREAM, IPPROTO_TCP},
                    {AF_INET, SOCK_DGRAM, IPPROTO_UDP},
                    {AF_INET, SOCK_STREAM, IPPROTO_TCP}};
  for (int i = 0; i < 4; i++, a = a->ai_next) {
    assert(a->ai_family == want[i][0] && a->ai_socktype == want[i][1]);
    assert(a->ai_protocol == want[i][2] && !a->ai_canonname);
    assert(a->ai_addr->sa_family == want[i][0]);
    assert(a->ai_addrlen == a->ai_addr->sa_len);
    assert(a->ai_addrlen == (want[i][0] == AF_INET ? 16u : 28u));
    const uint8_t *p = (const uint8_t *)&((struct sockaddr_in *)a->ai_addr)->sin_port;
    assert(p[0] == 0 && p[1] == 80);
  }
  assert(bytes(res)[15] == 1 && bytes(res->ai_next->ai_next)[0] == 127);
  freeaddrinfo(res);

  hints.ai_family = AF_INET;
  hints.ai_socktype = SOCK_STREAM;
  hints.ai_flags = AI_CANONNAME;
  assert(getaddrinfo("tirol-guest", "www", &hints, &res) == 0 && count(res) == 1);
  assert(!strcmp(res->ai_canonname, "tirol-guest.local"));
  assert(((uint8_t *)&((struct sockaddr_in *)res->ai_addr)->sin_port)[1] == 80);
  freeaddrinfo(res);
  assert(getaddrinfo("localhost", "ssh", NULL, &res) == 0 && count(res) == 2);
  assert(res->ai_socktype == SOCK_STREAM); // udp has no ssh entry
  freeaddrinfo(res);

  // Numeric and passive forms.
  hints = (struct addrinfo){0};
  hints.ai_flags = AI_NUMERICHOST;
  hints.ai_socktype = SOCK_DGRAM;
  assert(getaddrinfo("fe80::1:2", "0", &hints, &res) == 0 && count(res) == 1);
  assert(!memcmp(bytes(res), "\xfe\x80\0\0\0\0\0\0\0\0\0\0\0\x01\0\x02", 16));
  freeaddrinfo(res);
  assert(getaddrinfo("::ffff:1.2.3.4", NULL, &hints, &res) == 0);
  assert(!memcmp(bytes(res) + 10, "\xff\xff\x01\x02\x03\x04", 6));
  freeaddrinfo(res);
  hints.ai_flags = AI_PASSIVE;
  assert(getaddrinfo(NULL, "8080", &hints, &res) == 0 && count(res) == 2);
  assert(res->ai_family == AF_INET6 && !bytes(res)[15]);
  assert(res->ai_next->ai_family == AF_INET && !bytes(res->ai_next)[0]);
  freeaddrinfo(res);
  hints.ai_family = AF_INET6;
  hints.ai_flags = AI_V4MAPPED;
  assert(getaddrinfo("tirol-guest", NULL, &hints, &res) == 0 && count(res) == 1);
  assert(res->ai_family == AF_INET6 && bytes(res)[11] == 0xff && bytes(res)[15] == 15);
  freeaddrinfo(res);
  hints.ai_flags = 0;
  assert(getaddrinfo("tirol-guest", NULL, &hints, &res) == EAI_NONAME && !res);

  // Negative controls.
  const char *bad_numeric[] = {"1.2.3", "1.2.3.256", "01.2.3.4", "1.2.3.4.",
                               "1:::2", ":1", "1:", "12345::", "1::2::3",
                               "1:2:3:4:5:6:7:8:9", "::1.2.3", "localhost"};
  hints = (struct addrinfo){0};
  hints.ai_flags = AI_NUMERICHOST;
  for (unsigned i = 0; i < sizeof bad_numeric / sizeof *bad_numeric; i++)
    assert(getaddrinfo(bad_numeric[i], NULL, &hints, &res) == EAI_NONAME && !res);
  assert(getaddrinfo(NULL, NULL, NULL, &res) == EAI_NONAME);
  assert(getaddrinfo("tirol-l11-absent.invalid", "80", NULL, &res) == EAI_NONAME);
  assert(getaddrinfo("localhost", "nope", NULL, &res) == EAI_SERVICE);
  assert(getaddrinfo("localhost", "65536", NULL, &res) == EAI_SERVICE);
  assert(getaddrinfo("localhost", "bogus", NULL, &res) == EAI_SERVICE);
  hints = (struct addrinfo){0};
  hints.ai_flags = AI_NUMERICSERV;
  assert(getaddrinfo("localhost", "http", &hints, &res) == EAI_NONAME);
  hints.ai_flags = 0x8000;
  assert(getaddrinfo("localhost", NULL, &hints, &res) == EAI_BADFLAGS);
  hints.ai_flags = 0;
  hints.ai_family = 7;
  assert(getaddrinfo("localhost", NULL, &hints, &res) == EAI_FAMILY);
  hints.ai_family = 0;
  hints.ai_socktype = 9;
  assert(getaddrinfo("localhost", NULL, &hints, &res) == EAI_SOCKTYPE);
  hints.ai_socktype = SOCK_STREAM;
  hints.ai_protocol = IPPROTO_UDP;
  assert(getaddrinfo("localhost", NULL, &hints, &res) == EAI_BADHINTS);
  hints.ai_protocol = 0;
  hints.ai_next = &hints;
  assert(getaddrinfo("localhost", NULL, &hints, &res) == EAI_BADHINTS);
  assert(!strcmp(gai_strerror(EAI_NONAME),
                 "nodename nor servname provided, or not known"));
  assert(!strcmp(gai_strerror(99), "Unknown error"));

  // The fixed pool: 16 addresses x 2 socket types fill it exactly; with one
  // node held the same query fails cleanly and leaks nothing.
  assert(getaddrinfo("many", NULL, NULL, &res) == 0 && count(res) == 32);
  freeaddrinfo(res);
  struct addrinfo *held;
  assert(getaddrinfo("localhost", "7", &(struct addrinfo){.ai_family = AF_INET,
                     .ai_socktype = SOCK_DGRAM}, &held) == 0 && count(held) == 1);
  assert(getaddrinfo("many", NULL, NULL, &res) == EAI_MEMORY && !res);
  freeaddrinfo(held);
  for (int i = 0; i < 100; i++) {
    assert(getaddrinfo("many", NULL, NULL, &res) == 0);
    freeaddrinfo(res);
  }
  assert(E == 55);
}

static void notify(void) {
  int t1 = -1, t2 = -1, check = -1;
  E = 66;
  fake_server_up = 0;
  assert(notify_register_check("dev.tirol.a", &t1) == NOTIFY_STATUS_SERVER_NOT_FOUND);
  fake_server_up = 1;
  assert(notify_register_check("dev.tirol.a", &t1) == 0 && t1 >= 0);
  // Pinned v0 request bytes for register_check("dev.tirol.a").
  static const unsigned char want[48] = {
      0x13, 0x15, 0, 0, 0x24, 0x01, 0, 0, 0x03, 0x22, 0, 0, 0x03, 0x33, 0, 0,
      0, 0, 0, 0, 0x01, 0x11, 0x4c, 0, 0, 0, 0, 0, 0, 0, 0, 0,
      11, 0, 0, 0, 'd', 'e', 'v', '.', 't', 'i', 'r', 'o', 'l', '.', 'a', 0};
  assert(!memcmp(fake_last, want, sizeof want));
  assert(notify_register_check("dev.tirol.a", &t2) == 0 && t2 != t1);
  assert(notify_is_valid_token(t1) && notify_is_valid_token(t2));
  assert(notify_check(t1, &check) == 0 && check == 1); // first check
  assert(notify_check(t1, &check) == 0 && check == 0);
  assert(notify_post("dev.tirol.a") == 0);
  assert(notify_check(t1, &check) == 0 && check == 1);
  assert(notify_check(t1, &check) == 0 && check == 0);
  assert(notify_check(t2, &check) == 0 && check == 1);
  assert(notify_post("dev.tirol.nobody-listens") == 0);
  assert(notify_check(t2, &check) == 0 && check == 0);
  // Negative controls.
  assert(notify_cancel(t1) == 0 && !notify_is_valid_token(t1));
  assert(notify_check(t1, &check) == NOTIFY_STATUS_INVALID_TOKEN);
  assert(notify_cancel(t1) == NOTIFY_STATUS_INVALID_TOKEN);
  assert(notify_check(12345, &check) == NOTIFY_STATUS_INVALID_TOKEN);
  assert(notify_check(t2, NULL) == NOTIFY_STATUS_NULL_INPUT);
  assert(notify_register_check(NULL, &t1) == NOTIFY_STATUS_INVALID_NAME);
  assert(notify_register_check("x", NULL) == NOTIFY_STATUS_NULL_INPUT);
  assert(notify_register_check("", &t1) == NOTIFY_STATUS_INVALID_NAME);
  char longname[257];
  memset(longname, 'n', 256);
  longname[256] = 0;
  assert(notify_post(longname) == NOTIFY_STATUS_INVALID_NAME);
  longname[255] = 0;
  assert(notify_post(longname) == 0);
  int calls = fake_calls, lookups = fake_lookups;
  for (fake_fault = 1; fake_fault <= 3; fake_fault++)
    assert(notify_post("dev.tirol.a") == NOTIFY_STATUS_FAILED);
  fake_fault = 5;
  assert(notify_post("dev.tirol.a") == NOTIFY_STATUS_FAILED && fake_deallocs == 1);
  fake_fault = 6;
  int t3 = -1;
  assert(notify_register_check("dev.tirol.b", &t3) == NOTIFY_STATUS_FAILED && t3 == -1);
  fake_fault = 4; // notifyd died: the cached port is dropped
  assert(notify_post("dev.tirol.a") == NOTIFY_STATUS_FAILED);
  fake_fault = 0;
  assert(notify_post("dev.tirol.a") == 0 && fake_lookups == lookups + 1);
  assert(fake_calls == calls + 7);
  assert(notify_cancel(t2) == 0 && E == 66);
  // The token table is bounded.
  int many[64];
  for (int i = 0; i < 64; i++)
    assert(notify_register_check("dev.tirol.c", &many[i]) == 0);
  assert(notify_register_check("dev.tirol.c", &t3) == NOTIFY_STATUS_FAILED);
  for (int i = 0; i < 64; i++)
    assert(notify_cancel(many[i]) == 0);
}

int main(int argc, char **argv) {
  if (argc > 1 && !strcmp(argv[1], "probe"))
    return run_probe();
  directory();
  resolver();
  notify();
  fprintf(stderr, "ok directory resolver notify\n");
  return 0;
}
