/* K08 Mac probe (original). Prints this process's csops answers as one JSON line, so a
 * Mac run gives the observed flags, blob framing and errno for each case. csops is
 * declared here from its public prototype; no SDK header is copied. */
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
#include <sys/types.h>

int csops(pid_t pid, unsigned int ops, void *useraddr, size_t usersize);

static void call(const char *name, pid_t pid, unsigned ops, size_t size, int last) {
  unsigned char buf[4096];
  memset(buf, 0xee, sizeof buf);
  errno = 0;
  int rc = csops(pid, ops, buf, size);
  int e = errno;
  printf("\"%s\":{\"rc\":%d,\"errno\":%d,\"head\":\"", name, rc, rc ? e : 0);
  size_t n = size < 24 ? size : 24;
  for (size_t i = 0; i < n; i++) printf("%02x", buf[i]);
  printf("\"}%s", last ? "" : ",");
}

int main(void) {
  pid_t me = getpid();
  printf("{");
  call("status", 0, 0, 4, 0);
  call("status_short", 0, 0, 2, 0);
  call("status_pid1", 1, 0, 4, 0);
  call("cdhash", 0, 5, 20, 0);
  call("cdhash_short", 0, 5, 19, 0);
  call("ent_hdr", 0, 7, 8, 0);
  call("ent_full", 0, 7, 4096, 0);
  call("der_full", 0, 16, 4096, 0);
  call("identity", 0, 11, 4096, 0);
  call("teamid", 0, 14, 4096, 0);
  call("blob_hdr", 0, 10, 8, 0);
  call("markhard_pid1", 1, 2, 0, 0);
  call("pidoffset", 0, 6, 8, 0);
  call("unknown_op", 0, 99, 4, 0);
  call("status_by_pid", me, 0, 4, 1);
  printf("}\n");
  return 0;
}
