/* One original translation unit, compiled once per image with -DNAME=<image>. Each image
   exports one function; the app also defines its entry symbol. The linker keeps every
   dylib named on its command line as a load command whether or not it is called, which is
   all search-path resolution looks at. */
#define CAT2(a, b) a##b
#define CAT(a, b) CAT2(a, b)

int CAT(fn_, NAME)(int x) { return x + 1; }

#ifdef ENTRY
int entry(void) { return 0; }
#endif
