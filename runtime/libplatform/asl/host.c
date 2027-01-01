/* Linux-only adapters and differential tests. Apache-2.0. */
#include <float.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

struct sbuf;
typedef struct sbuf *str;
str _simple_salloc(void);
void _simple_sfree(str);
char *_simple_string(str);
int _simple_sprintf(str, const char *, ...);
void _simple_asl_log(int, const char *, const char *);
void _simple_asl_log_prog(int, const char *, const char *, const char *);
str _simple_asl_msg_new(void);
void _simple_asl_msg_set(str, const char *, const char *);
void _simple_asl_send(str);

static int maps;
void *__mmap(void *p, size_t n, int prot, int flags, int fd, long off) {
  (void)p; (void)prot; (void)flags; (void)fd; (void)off;
  maps++;
  return malloc(n);
}
int __munmap(void *p, size_t n) {
  (void)n;
  maps--;
  free(p);
  return 0;
}
long __write_nocancel(int fd, const void *p, size_t n) {
  return write(fd, p, n > 7 ? 7 : n);
}

static void delivery(void) {
  for (int i = -1; i <= 8; i++) {
    char buf[32];
    snprintf(buf, sizeof buf, "level %d %%f", i);
    _simple_asl_log(i, NULL, buf);
  }
  _simple_asl_log_prog(3, "test", "failure\n", "cli");
  _simple_asl_log_prog(6, NULL, "hidden", NULL);
  _simple_asl_log(3, NULL, NULL);
  for (int i = 0; i < 4; i++) {
    str b = _simple_asl_msg_new();
    _simple_asl_msg_set(b, "Message", "literal %s [Level 7]");
    if (i) _simple_asl_msg_set(b, "Level", i == 1 ? "3" : i == 2 ? "6" : "30");
    _simple_asl_send(b);
  }
}

static int comparisons;
static void compare(const char *fmt, double x) {
  char expected[2048];
  int len = snprintf(expected, sizeof expected, fmt, x, 42);
  str s = _simple_salloc();
  _simple_sprintf(s, fmt, x, 42);
  if (len < 0 || (size_t)len >= sizeof expected || strcmp(expected, _simple_string(s))) {
    fprintf(stderr, "FAIL printf %s %a expected <%s> got <%s>\n",
            fmt, x, expected, _simple_string(s));
    exit(1);
  }
  _simple_sfree(s);
  comparisons++;
}

int main(int argc, char **argv) {
  (void)argv;
  if (argc > 1) delivery();
  else {
    const double cases[] = {0., -0., .5, -.5, 1.5, 2.5, 3.5, 1.25, -1.75,
      0.09999, 0.0000999999, .00001, .0001, 9.999, 999.99, 999999.9,
      DBL_MAX, DBL_MIN, DBL_TRUE_MIN, INFINITY, -INFINITY, NAN, -NAN};
    const char *formats[] = {"%f:%d", "%e", "%g", "%.0f", "%+.1f", "%.0g", "%#.3g",
      "% 012.2e", "%-#14.0F", "%+013G", "%.17g", "%.800f", "%.25E", "%.3g", "%.2f"};
    for (size_t i = 0; i < sizeof cases / sizeof *cases; i++)
      for (size_t j = 0; j < sizeof formats / sizeof *formats; j++)
        compare(formats[j], cases[i]);
    union { unsigned long bits; double value; } sample = {17};
    for (int i = 0; i < 4096; i++) {
      sample.bits = sample.bits * 6364136223846793005UL + 1;
      compare("%+.7f", sample.value);
      compare("%.16e", sample.value);
      compare("%#.6g", sample.value);
    }
    str s = _simple_salloc();
    char expected[128];
    const char *fmt = "%*.*f %g %d %e";
    snprintf(expected, sizeof expected, fmt, -10, 2, 1.375, .00001, 17, -0.);
    _simple_sprintf(s, fmt, -10, 2, 1.375, .00001, 17, -0.);
    if (strcmp(expected, _simple_string(s))) return 1;
    _simple_sfree(s);
    printf("PASS printf %d comparisons\n", comparisons + 1);
  }
  return maps != 0;
}
