#include <errno.h>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <stdio.h>
#include <unistd.h>
static int check(const char *name, int family) {
  struct addrinfo hints = {.ai_family = AF_UNSPEC, .ai_socktype = SOCK_STREAM},
                  *res = 0;
  char line[128];
  write(1, name, __builtin_strlen(name));
  int rc = getaddrinfo(name, "4321", &hints, &res), v4 = 0, v6 = 0, bad = 0;
  if (!rc) {
    for (struct addrinfo *p = res; p; p = p->ai_next) {
      if (p->ai_family == AF_INET) {
        struct sockaddr_in *a = (void *)p->ai_addr;
        if (a->sin_addr.s_addr == htonl(0x7f000001) &&
            a->sin_port == htons(4321))
          v4++;
        else
          bad++;
      } else if (p->ai_family == AF_INET6) {
        struct sockaddr_in6 *a = (void *)p->ai_addr;
        if (IN6_IS_ADDR_LOOPBACK(&a->sin6_addr) && a->sin6_port == htons(4321))
          v6++;
        else
          bad++;
      } else
        bad++;
    }
    freeaddrinfo(res);
  }
  write(1, line,
        snprintf(line, sizeof(line), " rc=%d v4=%d v6=%d bad=%d\n", rc, v4, v6,
                 bad));
  return rc || bad || !(family == AF_INET ? v4 : v6);
}
int main(void) {
  char b[64];
  int f = open("/etc/hosts", O_RDONLY), e = errno;
  write(1, b, snprintf(b, sizeof(b), "hosts fd=%d errno=%d\n", f, e));
  if (f >= 0)
    close(f);
  int r = check("127.0.0.1", AF_INET);
  r |= check("::1", AF_INET6);
  r |= check("localhost", AF_INET);
  return r;
}
