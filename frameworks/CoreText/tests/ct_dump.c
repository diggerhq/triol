/* ct_dump: lay out the Q03 corpus with the public CoreText API and print JSON.
 * Original code. Uses only CoreText/CoreFoundation calls that exist on macOS, so the
 * same file builds on a Mac against the system frameworks (see tests/mac/README.md):
 *   usage: ct_dump <corpus.txt> <font-dir>
 * Every .ttf/.otf in <font-dir> is registered with CTFontManagerRegisterFontsForURL. */
#include <CoreFoundation/CoreFoundation.h>
#include <CoreText/CoreText.h>

#include <dirent.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void register_fonts(const char *dir) {
  DIR *d = opendir(dir);
  if (!d) { fprintf(stderr, "cannot open %s\n", dir); exit(2); }
  struct dirent *e;
  while ((e = readdir(d))) {
    const char *x = strrchr(e->d_name, '.');
    if (!x || (strcmp(x, ".ttf") && strcmp(x, ".otf"))) continue;
    char p[4096];
    snprintf(p, sizeof p, "%s/%s", dir, e->d_name);
    CFURLRef u = CFURLCreateFromFileSystemRepresentation(NULL, (const UInt8 *)p, (CFIndex)strlen(p), false);
    CTFontManagerRegisterFontsForURL(u, kCTFontManagerScopeProcess, NULL);
    CFRelease(u);
  }
  closedir(d);
}

static void put_cfstr(CFStringRef s) {
  char b[512];
  if (!s || !CFStringGetCString(s, b, sizeof b, kCFStringEncodingUTF8)) strcpy(b, "?");
  printf("\"%s\"", b);
}

static CFStringRef cfs(const char *s) { return CFStringCreateWithCString(NULL, s, kCFStringEncodingUTF8); }

/* Font cache so equal (name,size,cascade) pieces share one attribute object. */
static struct { char key[600]; CTFontRef f; } cache[64];
static int ncache;

static CTFontRef font_for(const char *name, double size, const char *cascade) {
  char key[600];
  snprintf(key, sizeof key, "%s@%g/%s", name, size, cascade ? cascade : "");
  for (int i = 0; i < ncache; i++)
    if (!strcmp(cache[i].key, key)) return cache[i].f;
  CFStringRef n = cfs(name);
  CTFontRef f;
  if (cascade && *cascade) {
    CFMutableArrayRef list = CFArrayCreateMutable(NULL, 0, &kCFTypeArrayCallBacks);
    char tmp[512];
    snprintf(tmp, sizeof tmp, "%s", cascade);
    for (char *t = strtok(tmp, ","); t; t = strtok(NULL, ",")) {
      CFStringRef tn = cfs(t);
      const void *k[] = {kCTFontNameAttribute}, *v[] = {tn};
      CFDictionaryRef a = CFDictionaryCreate(NULL, k, v, 1, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
      CTFontDescriptorRef d = CTFontDescriptorCreateWithAttributes(a);
      CFArrayAppendValue(list, d);
      CFRelease(d);
      CFRelease(a);
      CFRelease(tn);
    }
    const void *k[] = {kCTFontNameAttribute, kCTFontCascadeListAttribute}, *v[] = {n, list};
    CFDictionaryRef a = CFDictionaryCreate(NULL, k, v, 2, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
    CTFontDescriptorRef d = CTFontDescriptorCreateWithAttributes(a);
    f = CTFontCreateWithFontDescriptor(d, size, NULL);
    CFRelease(d);
    CFRelease(a);
    CFRelease(list);
  } else {
    f = CTFontCreateWithName(n, size, NULL);
  }
  CFRelease(n);
  if (ncache == 64) exit(3);
  snprintf(cache[ncache].key, sizeof cache[ncache].key, "%s", key);
  cache[ncache].f = f;
  return cache[ncache++].f;
}

static const char *field(const char *fields, const char *name, char *out, size_t n) {
  size_t l = strlen(name);
  for (const char *p = fields; (p = strstr(p, name)); p++) {
    if ((p == fields || p[-1] == ' ') && p[l] == '=') {
      size_t i = 0;
      for (p += l + 1; *p && *p != ' ' && i + 1 < n; p++) out[i++] = *p;
      out[i] = 0;
      return out;
    }
  }
  return NULL;
}

static void dump_line(const char *id, CFAttributedStringRef as, int first) {
  CTLineRef line = CTLineCreateWithAttributedString(as);
  CGFloat asc, desc, lead;
  double w = CTLineGetTypographicBounds(line, &asc, &desc, &lead);
  printf("%s{\"case\":\"%s\",\"width\":%.6f,\"ascent\":%.6f,\"descent\":%.6f,\"leading\":%.6f,\"runs\":[", first ? "" : ",\n", id,
         w, (double)asc, (double)desc, (double)lead);
  CFArrayRef runs = CTLineGetGlyphRuns(line);
  for (CFIndex r = 0; r < CFArrayGetCount(runs); r++) {
    CTRunRef run = CFArrayGetValueAtIndex(runs, r);
    CFIndex n = CTRunGetGlyphCount(run);
    CTFontRef f = CFDictionaryGetValue(CTRunGetAttributes(run), kCTFontAttributeName);
    CFStringRef ps = CTFontCopyPostScriptName(f);
    CFRange sr = CTRunGetStringRange(run);
    CGGlyph *g = malloc(sizeof(CGGlyph) * (size_t)(n + 1));
    CGPoint *p = malloc(sizeof(CGPoint) * (size_t)(n + 1));
    CGSize *a = malloc(sizeof(CGSize) * (size_t)(n + 1));
    CFIndex *ix = malloc(sizeof(CFIndex) * (size_t)(n + 1));
    CTRunGetGlyphs(run, CFRangeMake(0, 0), g);
    CTRunGetPositions(run, CFRangeMake(0, 0), p);
    CTRunGetAdvances(run, CFRangeMake(0, 0), a);
    CTRunGetStringIndices(run, CFRangeMake(0, 0), ix);
    printf("%s{\"font\":", r ? "," : "");
    put_cfstr(ps);
    printf(",\"size\":%.6f,\"rtl\":%s,\"range\":[%ld,%ld],\"glyphs\":[", (double)CTFontGetSize(f),
           (CTRunGetStatus(run) & kCTRunStatusRightToLeft) ? "true" : "false", (long)sr.location, (long)sr.length);
    for (CFIndex i = 0; i < n; i++) printf("%s%u", i ? "," : "", (unsigned)g[i]);
    printf("],\"idx\":[");
    for (CFIndex i = 0; i < n; i++) printf("%s%ld", i ? "," : "", (long)ix[i]);
    printf("],\"pos\":[");
    for (CFIndex i = 0; i < n; i++) printf("%s[%.6f,%.6f]", i ? "," : "", (double)p[i].x, (double)p[i].y);
    printf("],\"adv\":[");
    for (CFIndex i = 0; i < n; i++) printf("%s[%.6f,%.6f]", i ? "," : "", (double)a[i].width, (double)a[i].height);
    printf("]}");
    free(g); free(p); free(a); free(ix);
    CFRelease(ps);
  }
  printf("]}");
  CFRelease(line);
}

int main(int argc, char **argv) {
  if (argc != 3) { fprintf(stderr, "usage: ct_dump <corpus.txt> <font-dir>\n"); return 2; }
  register_fonts(argv[2]);
  FILE *fp = fopen(argv[1], "r");
  if (!fp) { perror(argv[1]); return 2; }
  char buf[8192], id[128] = "", font[256] = "", cascade[512] = "";
  double size = 12;
  CFMutableAttributedStringRef as = NULL;
  int first = 1;
  printf("[\n");
  while (fgets(buf, sizeof buf, fp)) {
    buf[strcspn(buf, "\n")] = 0;
    if (!strncmp(buf, "case ", 5)) {
      snprintf(id, sizeof id, "%s", buf + 5);
      as = CFAttributedStringCreateMutable(NULL, 0);
      font[0] = cascade[0] = 0;
    } else if (!strncmp(buf, "p ", 2) && as) {
      char *bar = strstr(buf, "| ");
      if (!bar) return 4;
      *bar = 0;
      const char *fields = buf + 2, *text = bar + 2;
      char v[512];
      if (field(fields, "font", v, sizeof v)) {
        char *at = strrchr(v, '@');
        *at = 0;
        snprintf(font, sizeof font, "%s", v);
        size = atof(at + 1);
        cascade[0] = 0;
      }
      if (field(fields, "cascade", v, sizeof v)) snprintf(cascade, sizeof cascade, "%s", v);
      CFStringRef s = cfs(text);
      CFIndex at = CFAttributedStringGetLength(as), len = CFStringGetLength(s);
      CFAttributedStringReplaceString(as, CFRangeMake(at, 0), s);
      CFAttributedStringSetAttribute(as, CFRangeMake(at, len), kCTFontAttributeName, font_for(font, size, cascade));
      if (field(fields, "kern", v, sizeof v)) {
        double k = atof(v);
        CFNumberRef kn = CFNumberCreate(NULL, kCFNumberDoubleType, &k);
        CFAttributedStringSetAttribute(as, CFRangeMake(at, len), kCTKernAttributeName, kn);
        CFRelease(kn);
      }
      CFRelease(s);
    } else if (!strcmp(buf, "end") && as) {
      dump_line(id, as, first);
      first = 0;
      CFRelease(as);
      as = NULL;
    }
  }
  printf("\n]\n");
  fclose(fp);
  return 0;
}
