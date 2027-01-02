// A host fake of notifyd speaking the Tirol v0 wire format, plus the
// bootstrap look-up stub (Y01's look_up2 is not on main). It checks every
// request byte for byte against the README layout.
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
typedef uint32_t mach_port_t;
typedef struct {
  uint32_t bits, size;
  mach_port_t remote, local, voucher;
  int32_t id;
} header;
struct request {
  header h;
  uint32_t version, token, name_len;
  char name[256];
};
struct reply {
  header h;
  uint32_t version, status, token, check;
};

mach_port_t bootstrap_port = 0x103;
int fake_lookups, fake_deallocs, fake_calls;
int fake_server_up = 1;
int fake_fault; // 1 wrong id, 2 short size, 3 bad version, 4 dead dest,
                // 5 receive error, 6 duplicate token
unsigned char fake_last[sizeof(struct request)];
#define SERVER 0x2203
#define REPLY 0x3303
int bootstrap_look_up(mach_port_t bp, const char *name, mach_port_t *out) {
  assert(bp == 0x103);
  fake_lookups++;
  if (!fake_server_up || strcmp(name, "com.apple.system.notification_center"))
    return 1102; // BOOTSTRAP_UNKNOWN_SERVICE
  *out = SERVER;
  return 0;
}
mach_port_t mig_get_reply_port(void) { return REPLY; }
void mig_dealloc_reply_port(mach_port_t p) {
  assert(p == REPLY);
  fake_deallocs++;
}

static struct {
  int used;
  char name[256];
  uint32_t posted;
} tok[128];
static uint32_t next_token = 7;

int mach_msg(header *h, int option, uint32_t send, uint32_t rcv,
             mach_port_t rcv_name, uint32_t timeout, mach_port_t notify) {
  struct request *q = (struct request *)h;
  fake_calls++;
  assert(option == 3 && send == sizeof *q && rcv >= sizeof(struct reply));
  assert(rcv_name == REPLY && !timeout && !notify);
  assert(h->bits == (19 | 21 << 8) && h->size == send && h->remote == SERVER &&
         h->local == REPLY && !h->voucher);
  assert(q->version == 0 && q->name_len < 256);
  for (uint32_t i = q->name_len; i < 256; i++)
    assert(q->name[i] == 0);
  memcpy(fake_last, q, sizeof *q);
  if (fake_fault == 4)
    return 0x10000003;
  if (fake_fault == 5)
    return 0x10004003;
  int op = h->id - 0x4c1100;
  struct reply r = {{0x12, sizeof r, 0, SERVER, 0, h->id + 100}, 0, 0, 0, 0};
  char name[256] = {0};
  memcpy(name, q->name, q->name_len);
  switch (op) {
  case 1: // register_check
    assert(q->name_len && !q->token);
    r.token = fake_fault == 6 ? next_token - 1 : next_token++; // 6: reuse a live token
    tok[r.token].used = 1;
    tok[r.token].posted = 0;
    strcpy(tok[r.token].name, name);
    break;
  case 2: // post
    assert(q->name_len && !q->token);
    for (int i = 0; i < 128; i++)
      if (tok[i].used && !strcmp(tok[i].name, name))
        tok[i].posted = 1;
    break;
  case 3: // check
  case 4: // cancel
    assert(!q->name_len);
    if (q->token >= 128 || !tok[q->token].used) {
      r.status = 2;
      break;
    }
    r.check = tok[q->token].posted;
    tok[q->token].posted = 0;
    if (op == 4)
      tok[q->token].used = 0;
    break;
  default:
    assert(!"unknown op");
  }
  if (fake_fault == 1)
    r.h.id++;
  if (fake_fault == 2)
    r.h.size -= 4;
  if (fake_fault == 3)
    r.version = 1;
  memcpy(h, &r, sizeof r);
  return 0;
}
