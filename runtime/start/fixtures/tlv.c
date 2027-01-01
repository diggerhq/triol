/* Original C05 synthetic Mach-O pair. Compile once as a dependency and once as main. */
#ifdef DEPENDENCY
#define VALUE 37
#else
#define VALUE 83
#endif
static __thread volatile int initialized = VALUE;
static __thread volatile int zero;
static int seen;

__attribute__((constructor)) static void initializer_reads_tlv(void) {
  seen = initialized == VALUE && zero == 0;
  initialized++;
}

#ifdef DEPENDENCY
int dependency_ok(void) { return seen && initialized == VALUE + 1 && zero == 0; }
#else
int dependency_ok(void);
static int (*volatile check_dependency)(void) = dependency_ok;
int main(void) {
  return seen && initialized == VALUE + 1 && zero == 0 && check_dependency() ? 37 : 91;
}
#endif
