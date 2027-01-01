/* Additional MIG clients. Only fixed-size messages are used here.
 * osfmk/mach/{mach_eventlink,task}.defs. */
static int exchange(u8 *m, u32 id, u32 dest, u32 bits, u32 len, u32 reply_size) {
  u32 port = mig_get_reply_port();
  p32(m, 0, bits);
  p32(m, 4, len);
  p32(m, 8, dest);
  p32(m, 12, port);
  p32(m, 16, 0);
  p32(m, 20, id);
  int kr = mach_msg((mach_msg_header_t *)m, 3, len, 128, port, 0, 0);
  if (kr) {
    if ((kr & 0xffffc000u) == 0x10004000u) mig_dealloc_reply_port(port);
    return kr;
  }
  if (g32(m, 20) != id + 100) return g32(m, 20) == 71 ? -308 : -301;
  u32 size = g32(m, 4);
  if (g32(m, 0) >> 31)
    return id == 716200 && size == reply_size ? 0 : -300;
  if (size == 36 && g32(m, 32)) return (int)g32(m, 32);
  if (size != reply_size || id == 716200) return -300;
  return (int)g32(m, 32);
}

int mach_task_is_self(u32 task) {
  if (task && task == mach_task_self_) return 1;
  u8 m[128] __attribute__((aligned(8)));
  return !exchange(m, 3455, task, 0x1513, 24, 40) && g32(m, 36);
}

int mach_eventlink_create(u32 task, u32 options, u32 *pair) {
  u8 m[128] __attribute__((aligned(8)));
  cpy(m + 24, NDR_record, 8);
  p32(m, 32, options);
  int kr = exchange(m, 716200, task, 0x1513, 36, 52);
  if (kr) return kr;
  if (g32(m, 24) != 2 || m[39] || m[51]) return -300;
  pair[0] = g32(m, 28);
  pair[1] = g32(m, 40);
  return 0;
}

int mach_eventlink_destroy(u32 link) {
  u8 m[128] __attribute__((aligned(8)));
  return exchange(m, 716201, link, 0x1511, 24, 36);
}

int mach_eventlink_associate(u32 link, u32 thread, u64 wait, u64 wait_mask,
                             u64 signal, u64 signal_mask, u32 options) {
  u8 m[128] __attribute__((aligned(8)));
  p32(m, 24, 1);
  p32(m, 28, thread);
  p32(m, 32, 0);
  p32(m, 36, 0x130000);
  cpy(m + 40, NDR_record, 8);
  p64(m, 48, wait);
  p64(m, 56, wait_mask);
  p64(m, 64, signal);
  p64(m, 72, signal_mask);
  p32(m, 80, options);
  return exchange(m, 716202, link, 0x80001513, 84, 36);
}

int mach_eventlink_disassociate(u32 link, u32 options) {
  u8 m[128] __attribute__((aligned(8)));
  cpy(m + 24, NDR_record, 8);
  p32(m, 32, options);
  return exchange(m, 716203, link, 0x1513, 36, 36);
}
