/* Support code for the tests (original, Apache-2.0). MRC. */
#include "classes.h"
static char logbuf[512];
static unsigned loglen;
void r5_log(const char *what) {
  unsigned n = (unsigned)strlen(what);
  if (loglen + n + 2 >= sizeof logbuf) return;
  if (loglen) logbuf[loglen++] = ' ';
  for (unsigned i = 0; i < n; i++) logbuf[loglen++] = what[i];
  logbuf[loglen] = 0;
}
const char *r5_logged(void) { return logbuf; }

int r5_deallocs, r5_copies;
@implementation R5Obj
+ (id)withTag:(int)t { R5Obj *o = [[self alloc] init]; o->tag = t; return o; }
+ (id)make:(int)t { return [[self withTag:t] autorelease]; }
- (id)copyWithZone:(void *)zone { r5_copies++; return [[self class] withTag:tag]; }
- (int)tag { return tag; }
- (void)dealloc { r5_deallocs++; [super dealloc]; }
@end
void r5_log_reset(void) { loglen = 0; logbuf[0] = 0; }
