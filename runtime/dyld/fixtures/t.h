/* L02 fixtures: the test libSystem's interface. Original code, Apache-2.0. */
#ifndef L02_T_H
#define L02_T_H
typedef unsigned long t_u64;
void t_puts(const char *s);        /* writes s to fd 1 */
void t_line(const char *a, const char *b); /* "a b\n" */
void t_hex(t_u64 v);
void t_dec(long v);
void t_nl(void);
int t_streq(const char *a, const char *b);
t_u64 t_frames(void);              /* harness-only: pool frames in use */
void exit(int) __attribute__((noreturn));
struct mach_header_64;
#endif
