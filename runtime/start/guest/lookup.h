/* Original, fixed-closure EL0 implementation of the legacy lookup interface.
 * LP64 dyld_all_image_infos v16 offsets. No shared cache or dynamic loading. */
struct image_info {
  const void *header;
  const char *path;
  u64 modified;
};
struct image_list {
  u32 version, count;
  const struct image_info *images;
  void *notify;
  u8 detached, initialized;
  const void *interpreter;
  void *jit;
  const char *version_string;
  u64 reserved_a[6];
  const struct image_list *self;
  u64 initial_count;
  u64 reserved_b[9];
  const char *interpreter_path;
  u64 reserved_c[15];
  u32 platform;
};
_Static_assert(__builtin_offsetof(struct image_list, platform) == 320, "platform offset");
static struct image_info records[MAX_IMAGES];
static struct image_list list;

static const struct image_list *all_images(void) { return &list; }

static int lookup(const char *name, void **result) {
  const char *key = "__dyld_get_all_image_infos";
  if (!result)
    return 0;
  *result = 0;
  if (!name)
    return 0;
  while (*key && *key == *name) {
    key++;
    name++;
  }
  if (*key || *name)
    return 0;
  *result = (void *)all_images;
  return 1;
}

static void install_lookup(const u8 *h, u64 end, u64 at, u64 img_off, u32 count) {
  if (!inside(at, 13, end) || h[at] != 0)
    fail(1);
  u64 slot = rd64(h + at + 1);
  list.platform = rd32(h + at + 9);
  at += 13;
  if (!slot || (slot & 7) || !list.platform)
    fail(1);
  list.version = 16;
  list.count = count;
  list.initial_count = count;
  list.images = records;
  list.detached = 1;
  list.self = &list;
  list.interpreter = (const void *)rd64(h + 40);
  list.interpreter_path = (const char *)(h + rd32(h + 96));
  list.version_string = "Tirol C05";
  for (u32 i = 0; i < count; ++i) {
    if (at >= end || h[at] != '/')
      fail(1);
    records[i].header = (const void *)rd64(h + img_off + i * 16);
    records[i].path = (const char *)(h + at);
    while (at < end && h[at])
      at++;
    if (at == end)
      fail(1);
    at++;
  }
  if (at != end || *(volatile u64 *)slot)
    fail(1);
  *(volatile u64 *)slot = (u64)lookup;
}
