/* C04 demo executable (original, Apache-2.0). Never executed here: it exists so that
 * A12's planner resolves its imports against the guest library by install name. */
typedef long ssize_t;
typedef unsigned long size_t;
ssize_t write(int, const void *, size_t);
int getpid(void);
int *__error(void);
void _exit(int) __attribute__((noreturn));
void exit(int) __attribute__((noreturn));

int main(void) {
  static const char msg[] = "c04\n";
  if (write(1, msg, 4) != 4) _exit(*__error());
  exit(getpid() > 0 ? 37 : 1);
}
