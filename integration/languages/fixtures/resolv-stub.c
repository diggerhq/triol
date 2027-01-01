/* F08-5 stub: an empty stand-in for /usr/lib/libresolv.9.dylib. gofmt links
 * libresolv but binds nothing from it (runtime/languages/go/gofmt.report.json), so a
 * library with no exports lets C05 get past missing_dylib. Original code. Used only
 * by launches 2 and 3, which are labelled as probes; F08-2 owns the real answer. */
int f085_resolv_stub(void) { return 0; }
