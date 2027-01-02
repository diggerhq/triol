/* Tirol CoreText font registry (Q03). Original code.
 *
 * Faces come from CTFontManagerRegisterFontsForURL and from the directories in
 * TIROL_CT_FONT_PATH (colon-separated; default /usr/share/tirol/fonts). Tirol
 * ships only open fonts; Apple family names resolve through the alias table to
 * open families. Metric-compatible pairs are marked; the rest are substitutes
 * chosen for script coverage, not metrics. */
#include "ct_internal.h"

#include <dirent.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>

#include FT_SFNT_NAMES_H
#include FT_TRUETYPE_IDS_H

static FT_Library lib;
static CTFace **faces;
static size_t nfaces;
static int inited;

/* Apple name -> open PostScript name. */
static const struct { const char *apple, *open; int metricCompatible; } aliases[] = {
    {"Helvetica", "LiberationSans", 1},          {"Helvetica-Bold", "LiberationSans-Bold", 1},
    {"Helvetica Neue", "LiberationSans", 0},     {"HelveticaNeue", "LiberationSans", 0},
    {"Arial", "LiberationSans", 1},              {"ArialMT", "LiberationSans", 1},
    {"Arial-BoldMT", "LiberationSans-Bold", 1},  {"Times", "LiberationSerif", 1},
    {"Times-Roman", "LiberationSerif", 1},       {"Times New Roman", "LiberationSerif", 1},
    {"TimesNewRomanPSMT", "LiberationSerif", 1}, {"Courier", "LiberationMono", 1},
    {"Courier New", "LiberationMono", 1},        {"CourierNewPSMT", "LiberationMono", 1},
    {"Menlo", "LiberationMono", 0},              {"Menlo-Regular", "LiberationMono", 0},
    {"Monaco", "LiberationMono", 0},             {"SF Mono", "LiberationMono", 0},
    {"SFMono-Regular", "LiberationMono", 0},     {".AppleSystemUIFont", "Inter-Regular", 0},
    {".SFNS-Regular", "Inter-Regular", 0},       {".SFUI-Regular", "Inter-Regular", 0},
    {"SF Pro", "Inter-Regular", 0},              {"SF Pro Text", "Inter-Regular", 0},
    {"SFProText-Regular", "Inter-Regular", 0},   {"Lucida Grande", "Inter-Regular", 0},
    {"LucidaGrande", "Inter-Regular", 0},        {"Geeza Pro", "NotoSansArabic-Regular", 0},
    {"GeezaPro", "NotoSansArabic-Regular", 0},   {"Arial Hebrew", "NotoSansHebrew-Regular", 0},
    {"ArialHebrew", "NotoSansHebrew-Regular", 0}, {"Kohinoor Devanagari", "NotoSansDevanagari-Regular", 0},
    {"KohinoorDevanagari-Regular", "NotoSansDevanagari-Regular", 0}, {"Thonburi", "NotoSansThai-Regular", 0},
    {"PingFang SC", "NotoSansSC-Regular", 0},    {"PingFangSC-Regular", "NotoSansSC-Regular", 0},
    {"Hiragino Sans GB", "NotoSansSC-Regular", 0}, {"STHeiti", "NotoSansSC-Regular", 0},
};

static const char *const cascade[] = {
    "NotoSans-Regular",          "NotoSansArabic-Regular", "NotoSansHebrew-Regular", "NotoSansDevanagari-Regular",
    "NotoSansThai-Regular",      "NotoSansSC-Regular",     "LiberationSans",         NULL,
};

const char *ct_alias(const char *name) {
  for (size_t i = 0; i < sizeof(aliases) / sizeof(aliases[0]); i++)
    if (strcasecmp(aliases[i].apple, name) == 0) return aliases[i].open;
  return NULL;
}
const char *const *ct_default_cascade(void) { return cascade; }

static char *dupstr(const char *s) {
  char *d = strdup(s ? s : "");
  if (!d) abort();
  return d;
}

/* English (Windows, US) name record as UTF-8, or NULL. */
static char *sfnt_name(FT_Face f, unsigned nameId) {
  FT_UInt n = FT_Get_Sfnt_Name_Count(f);
  for (FT_UInt i = 0; i < n; i++) {
    FT_SfntName sn;
    if (FT_Get_Sfnt_Name(f, i, &sn)) continue;
    if (sn.name_id != nameId || sn.platform_id != TT_PLATFORM_MICROSOFT || sn.language_id != 0x409) continue;
    char *out = malloc(sn.string_len * 2 + 1);
    if (!out) abort();
    size_t o = 0;
    for (FT_UInt k = 0; k + 1 < sn.string_len; k += 2) {
      unsigned c = (unsigned)sn.string[k] << 8 | sn.string[k + 1];
      if (c < 0x80) out[o++] = (char)c;
      else if (c < 0x800) { out[o++] = (char)(0xC0 | c >> 6); out[o++] = (char)(0x80 | (c & 0x3F)); }
      else { out[o++] = (char)(0xE0 | c >> 12); out[o++] = (char)(0x80 | ((c >> 6) & 0x3F)); out[o++] = (char)(0x80 | (c & 0x3F)); }
    }
    out[o] = 0;
    return out;
  }
  return NULL;
}

static CTFace *face_load(const char *path, long index, long *numFaces) {
  FT_Face ft;
  if (FT_New_Face(lib, path, index, &ft)) return NULL;
  if (numFaces) *numFaces = ft->num_faces;
  if (!FT_IS_SFNT(ft) || !ft->units_per_EM) {
    FT_Done_Face(ft);
    return NULL;
  }
  hb_blob_t *blob = hb_blob_create_from_file_or_fail(path);
  if (!blob) {
    FT_Done_Face(ft);
    return NULL;
  }
  CTFace *f = calloc(1, sizeof(*f));
  if (!f) abort();
  f->path = dupstr(path);
  f->index = index;
  f->ft = ft;
  f->upem = ft->units_per_EM;
  f->hbf = hb_face_create(blob, (unsigned)index);
  hb_blob_destroy(blob);
  f->hb = hb_font_create(f->hbf);
  hb_font_set_scale(f->hb, (int)f->upem, (int)f->upem);
  const char *ps = FT_Get_Postscript_Name(ft);
  f->postscript = dupstr(ps);
  char *fam = sfnt_name(ft, TT_NAME_ID_TYPOGRAPHIC_FAMILY);
  if (!fam) fam = sfnt_name(ft, TT_NAME_ID_FONT_FAMILY);
  f->family = fam ? fam : dupstr(ft->family_name);
  char *sty = sfnt_name(ft, TT_NAME_ID_TYPOGRAPHIC_SUBFAMILY);
  if (!sty) sty = sfnt_name(ft, TT_NAME_ID_FONT_SUBFAMILY);
  f->style = sty ? sty : dupstr(ft->style_name);
  char *full = sfnt_name(ft, TT_NAME_ID_FULL_NAME);
  f->full = full ? full : dupstr(f->postscript);
  f->registered = 1;
  return f;
}

static int add_face(CTFace *f) {
  for (size_t i = 0; i < nfaces; i++)
    if (faces[i]->registered && strcmp(faces[i]->postscript, f->postscript) == 0) return 0; /* first wins */
  faces = realloc(faces, (nfaces + 1) * sizeof(*faces));
  if (!faces) abort();
  faces[nfaces++] = f;
  return 1;
}

/* Registers every face in a file. Returns the number added. */
static int register_file(const char *path) {
  long num = 1;
  int added = 0;
  for (long i = 0; i < num; i++) {
    CTFace *f = face_load(path, i, &num);
    if (!f) break;
    if (add_face(f)) added++;
    else { FT_Done_Face(f->ft); hb_font_destroy(f->hb); hb_face_destroy(f->hbf); free(f->path); free(f->postscript); free(f->family); free(f->style); free(f->full); free(f); }
  }
  return added;
}

static int has_font_ext(const char *n) {
  const char *d = strrchr(n, '.');
  return d && (!strcasecmp(d, ".ttf") || !strcasecmp(d, ".otf") || !strcasecmp(d, ".ttc"));
}

static int cmpstr(const void *a, const void *b) { return strcmp(*(char *const *)a, *(char *const *)b); }

/* Deterministic: files sorted by name within each directory. */
static void scan_dir(const char *dir) {
  DIR *d = opendir(dir);
  if (!d) return;
  char **names = NULL;
  size_t n = 0;
  for (struct dirent *e; (e = readdir(d));) {
    if (!has_font_ext(e->d_name)) continue;
    names = realloc(names, (n + 1) * sizeof(char *));
    if (!names) abort();
    names[n++] = dupstr(e->d_name);
  }
  closedir(d);
  if (n) qsort(names, n, sizeof(char *), cmpstr);
  for (size_t i = 0; i < n; i++) {
    char path[4096];
    if (snprintf(path, sizeof path, "%s/%s", dir, names[i]) < (int)sizeof path) register_file(path);
    free(names[i]);
  }
  free(names);
}

void ct_registry_init(void) {
  if (inited) return;
  inited = 1;
  if (FT_Init_FreeType(&lib)) abort();
  const char *env = getenv("TIROL_CT_FONT_PATH");
  char *paths = dupstr(env ? env : "/usr/share/tirol/fonts");
  for (char *save = NULL, *p = strtok_r(paths, ":", &save); p; p = strtok_r(NULL, ":", &save)) scan_dir(p);
  free(paths);
}

size_t ct_face_count(void) {
  ct_registry_init();
  return nfaces;
}
CTFace *ct_face_at(size_t i) {
  ct_registry_init();
  return i < nfaces ? faces[i] : NULL;
}

static int is_regular(const CTFace *f) { return !strcasecmp(f->style, "Regular") || !strcasecmp(f->style, "Book"); }

CTFace *ct_face_find_c(const char *name) {
  ct_registry_init();
  for (int pass = 0; pass < 2; pass++) {
    for (size_t i = 0; i < nfaces; i++)
      if (faces[i]->registered && !strcasecmp(faces[i]->postscript, name)) return faces[i];
    for (size_t i = 0; i < nfaces; i++)
      if (faces[i]->registered && !strcasecmp(faces[i]->full, name)) return faces[i];
    CTFace *fam = NULL;
    for (size_t i = 0; i < nfaces; i++)
      if (faces[i]->registered && !strcasecmp(faces[i]->family, name) && (!fam || (is_regular(faces[i]) && !is_regular(fam))))
        fam = faces[i];
    if (fam) return fam;
    const char *a = ct_alias(name);
    if (!a || pass) break;
    name = a;
  }
  return NULL;
}

CTFace *ct_face_find(CFStringRef name) {
  char *c = ct_cstr(name);
  CTFace *f = ct_face_find_c(c);
  free(c);
  return f;
}

bool ct_face_has(CTFace *f, uint32_t cp) {
  hb_codepoint_t g;
  return hb_font_get_nominal_glyph(f->hb, cp, &g) && g != 0;
}

/* ---- CTFontManager ---- */
bool CTFontManagerRegisterFontsForURL(CFURLRef url, CTFontManagerScope scope, CFErrorRef *error) {
  if (error) *error = NULL;
  ct_registry_init();
  if (scope != kCTFontManagerScopeProcess && scope != kCTFontManagerScopeNone) return false;
  uint8_t path[4096];
  if (!CFURLGetFileSystemRepresentation(url, true, path, sizeof path)) return false;
  for (size_t i = 0; i < nfaces; i++)
    if (!strcmp(faces[i]->path, (char *)path) && !faces[i]->registered) { faces[i]->registered = 1; return true; }
  return register_file((char *)path) > 0;
}

bool CTFontManagerUnregisterFontsForURL(CFURLRef url, CTFontManagerScope scope, CFErrorRef *error) {
  (void)scope;
  if (error) *error = NULL;
  ct_registry_init();
  uint8_t path[4096];
  if (!CFURLGetFileSystemRepresentation(url, true, path, sizeof path)) return false;
  bool any = false;
  /* Faces stay allocated (fonts may still reference them) but stop matching. */
  for (size_t i = 0; i < nfaces; i++)
    if (!strcmp(faces[i]->path, (char *)path) && faces[i]->registered) { faces[i]->registered = 0; any = true; }
  return any;
}

CFArrayRef CTFontManagerCopyAvailablePostScriptNames(void) {
  ct_registry_init();
  CFMutableArrayRef a = CFArrayCreateMutable(NULL, 0, &kCFTypeArrayCallBacks);
  for (size_t i = 0; i < nfaces; i++) {
    if (!faces[i]->registered) continue;
    CFStringRef s = ct_str(faces[i]->postscript);
    CFArrayAppendValue(a, s);
    CFRelease(s);
  }
  return a;
}

CFArrayRef CTFontManagerCopyAvailableFontFamilyNames(void) {
  ct_registry_init();
  CFMutableArrayRef a = CFArrayCreateMutable(NULL, 0, &kCFTypeArrayCallBacks);
  for (size_t i = 0; i < nfaces; i++) {
    if (!faces[i]->registered) continue;
    int dup = 0;
    for (size_t k = 0; k < i; k++)
      if (faces[k]->registered && !strcmp(faces[k]->family, faces[i]->family)) dup = 1;
    if (dup) continue;
    CFStringRef s = ct_str(faces[i]->family);
    CFArrayAppendValue(a, s);
    CFRelease(s);
  }
  return a;
}
