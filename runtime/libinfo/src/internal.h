#pragma once
#include "../libinfo.h"
#pragma GCC visibility push(hidden)

// Imports from L04 libsystem_kernel (raw BSD stubs, no cancellation points).
// Declared non-variadic: Darwin arm64 passes variadic arguments on the stack.
int __open_nocancel(const char *, int, int);
long __read_nocancel(int, void *, size_t);
int __close_nocancel(int);
int *__error(void);
#define errno (*__error())

#define DIRECTORY_PATH "/etc/tirol/directory.v0"
#define HOSTS_PATH "/etc/hosts"
#define SERVICES_PATH "/etc/services"
#define LINE_MAX_BYTES 1024

// One shared line reader: the profile is single-threaded and no lookup nests
// another. Lines longer than 1023 bytes or holding NUL are skipped whole; a
// read error ends the file and marks it failed.
struct reader {
  int fd;
  unsigned start, end;
  bool eof, failed;
  char buf[4096];
  char line[LINE_MAX_BYTES];
};
extern struct reader rd;
bool reader_open(const char *path);
char *reader_next(void);
bool reader_close(void); // false if the file failed part-way

size_t str_len(const char *);
bool str_eq(const char *, const char *);
bool str_eq_nocase(const char *, const char *);
void mem_copy(void *, const void *, size_t);
void mem_zero(void *, size_t);
bool str_copy(char *dest, size_t cap, const char *src);
bool parse_u32(const char *, uint32_t *);
bool is_space(char);
// Splits S in place on SEP into exactly N fields.
bool split(char *s, char sep, char **fields, unsigned n);
// Whitespace tokens up to MAX; stops at '#'. Returns the count.
unsigned tokens(char *s, char **out, unsigned max);
bool parse_ipv4(const char *, uint8_t out[4]);
bool parse_ipv6(const char *, uint8_t out[16]);
#pragma GCC visibility pop
