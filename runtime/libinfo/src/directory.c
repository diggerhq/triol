// getpw*/getgr* answered from the Tirol directory store (v0 text records).
#include "internal.h"

#define MAX_MEMBERS 64
static char scratch[LINE_MAX_BYTES];
static char pw_line[LINE_MAX_BYTES], gr_line[LINE_MAX_BYTES];
static struct passwd pw;
static struct group gr;
static char *gr_members[MAX_MEMBERS + 1];

enum kind { USER, GROUP };
struct key {
  const char *name; // NULL: match by id
  uint32_t id;
};

// v=0|user|name|passwd|uid|gid|class|change|expire|gecos|dir|shell
static bool parse_user(char *line, struct passwd *out) {
  char *f[12];
  uint32_t uid, gid, change, expire;
  if (!split(line, '|', f, 12) || !str_eq(f[0], "v=0") ||
      !str_eq(f[1], "user") || !*f[2] || !parse_u32(f[4], &uid) ||
      !parse_u32(f[5], &gid) || !parse_u32(f[7], &change) ||
      !parse_u32(f[8], &expire))
    return false;
  *out = (struct passwd){f[2], f[3], uid, gid, change, f[6], f[9], f[10], f[11],
                         expire};
  return true;
}

// v=0|group|name|passwd|gid|member,member
static bool parse_group(char *line, struct group *out, char **mem) {
  char *f[6];
  uint32_t gid;
  if (!split(line, '|', f, 6) || !str_eq(f[0], "v=0") ||
      !str_eq(f[1], "group") || !*f[2] || !parse_u32(f[4], &gid))
    return false;
  unsigned n = 0;
  for (char *s = f[5]; *f[5];) {
    if (n == MAX_MEMBERS)
      return false;
    mem[n++] = s;
    while (*s && *s != ',')
      s++;
    if (s == mem[n - 1])
      return false; // empty member name
    if (!*s)
      break;
    *s++ = 0;
  }
  mem[n] = NULL;
  *out = (struct group){f[2], f[3], gid, mem};
  return true;
}

static bool matches(struct key key, const char *name, uint32_t id) {
  return key.name ? str_eq(key.name, name) : key.id == id;
}

// First valid matching record wins. The previous result is only replaced on
// success, and errno is left as the caller had it on every path.
static bool lookup(enum kind kind, struct key key) {
  int saved = errno;
  bool found = false;
  if (key.name && !*key.name)
    goto out;
  if (!reader_open(DIRECTORY_PATH))
    goto out;
  for (char *line; !found && (line = reader_next());) {
    if (!*line || *line == '#')
      continue;
    mem_copy(scratch, line, str_len(line) + 1);
    if (kind == USER) {
      struct passwd p;
      found = parse_user(scratch, &p) && matches(key, p.pw_name, p.pw_uid);
    } else {
      struct group g;
      char *mem[MAX_MEMBERS + 1];
      found = parse_group(scratch, &g, mem) &&
              matches(key, g.gr_name, g.gr_gid);
    }
    if (found) {
      char *dest = kind == USER ? pw_line : gr_line;
      mem_copy(dest, line, str_len(line) + 1);
      if (kind == USER)
        parse_user(dest, &pw);
      else
        parse_group(dest, &gr, gr_members);
    }
  }
  reader_close(); // a read error ends the file early: not found
out:
  errno = saved;
  return found;
}

struct passwd *getpwnam(const char *name) {
  return name && lookup(USER, (struct key){name, 0}) ? &pw : NULL;
}
struct passwd *getpwuid(uid_t uid) {
  return lookup(USER, (struct key){NULL, uid}) ? &pw : NULL;
}
struct group *getgrnam(const char *name) {
  return name && lookup(GROUP, (struct key){name, 0}) ? &gr : NULL;
}
struct group *getgrgid(gid_t gid) {
  return lookup(GROUP, (struct key){NULL, gid}) ? &gr : NULL;
}
