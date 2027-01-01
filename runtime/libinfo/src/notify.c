// notify_* client. Each call is one synchronous request to notifyd, found by
// bootstrap look-up. The wire format is Tirol v0 (README), not Apple's MIG.
#include "internal.h"

typedef uint32_t mach_port_t;
typedef int kern_return_t;
typedef struct {
  uint32_t msgh_bits, msgh_size;
  mach_port_t msgh_remote_port, msgh_local_port, msgh_voucher_port;
  int32_t msgh_id;
} mach_msg_header_t;
kern_return_t mach_msg(mach_msg_header_t *, int, uint32_t, uint32_t,
                       mach_port_t, uint32_t, mach_port_t);
mach_port_t mig_get_reply_port(void);
void mig_dealloc_reply_port(mach_port_t);
// From liblaunch (Y01 serves look_up2). Not part of this library.
extern mach_port_t bootstrap_port;
kern_return_t bootstrap_look_up(mach_port_t, const char *, mach_port_t *);

#define SERVICE "com.apple.system.notification_center"
#define MSGID 0x4c1100
#define NAME_CAP 256
#define MAX_TOKENS 64
enum op { REGISTER_CHECK = 1, POST = 2, CHECK = 3, CANCEL = 4 };
struct request {
  mach_msg_header_t head;
  uint32_t version, token, name_len;
  char name[NAME_CAP];
};
struct reply {
  mach_msg_header_t head;
  uint32_t version, status, token, check;
};
_Static_assert(sizeof(struct request) == 292 && sizeof(struct reply) == 40,
               "notify v0 wire sizes");

static mach_port_t server;
static struct {
  bool used, fresh;
  int token;
} tokens_[MAX_TOKENS];

static uint32_t call(enum op op, const char *name, uint32_t token,
                     struct reply *out) {
  union {
    struct request r;
    struct reply a;
  } m;
  size_t len = 0;
  if (name) {
    len = str_len(name);
    if (!len || len >= NAME_CAP)
      return NOTIFY_STATUS_INVALID_NAME;
  }
  if (!server) {
    mach_port_t port = 0;
    if (bootstrap_look_up(bootstrap_port, SERVICE, &port) || !port)
      return NOTIFY_STATUS_SERVER_NOT_FOUND;
    server = port;
  }
  mem_zero(&m, sizeof m);
  mach_port_t reply_port = mig_get_reply_port();
  m.r.head.msgh_bits = 19 | 21 << 8; // COPY_SEND remote, MAKE_SEND_ONCE local
  m.r.head.msgh_size = sizeof m.r;
  m.r.head.msgh_remote_port = server;
  m.r.head.msgh_local_port = reply_port;
  m.r.head.msgh_id = MSGID + (int32_t)op;
  m.r.token = token;
  m.r.name_len = (uint32_t)len;
  if (name)
    mem_copy(m.r.name, name, len);
  kern_return_t kr = mach_msg(&m.r.head, 3 /* SEND | RCV */, sizeof m.r,
                              sizeof m.r, reply_port, 0, 0);
  if (kr == 0x10000003 /* MACH_SEND_INVALID_DEST */) {
    server = 0; // notifyd went away; look it up again next time
    return NOTIFY_STATUS_FAILED;
  }
  if (kr) {
    if (kr >= 0x10004000 && kr < 0x10005000) // MACH_RCV_*: reply port suspect
      mig_dealloc_reply_port(reply_port);
    return NOTIFY_STATUS_FAILED;
  }
  struct reply *r = &m.a;
  if (r->head.msgh_id != MSGID + (int32_t)op + 100 ||
      r->head.msgh_size != sizeof *r || r->version != 0)
    return NOTIFY_STATUS_FAILED;
  *out = *r;
  return r->status;
}

static int slot(int token) {
  for (int i = 0; i < MAX_TOKENS; i++)
    if (tokens_[i].used && tokens_[i].token == token)
      return i;
  return -1;
}

uint32_t notify_register_check(const char *name, int *out_token) {
  struct reply r;
  int saved = errno, free_slot = -1;
  uint32_t status = NOTIFY_STATUS_OK;
  if (!name || !out_token) {
    status = name ? NOTIFY_STATUS_NULL_INPUT : NOTIFY_STATUS_INVALID_NAME;
    goto out;
  }
  for (int i = MAX_TOKENS - 1; i >= 0; i--)
    if (!tokens_[i].used)
      free_slot = i;
  if (free_slot < 0) {
    status = NOTIFY_STATUS_FAILED;
    goto out;
  }
  status = call(REGISTER_CHECK, name, 0, &r);
  if (status == NOTIFY_STATUS_OK) {
    if ((int)r.token < 0 || slot((int)r.token) >= 0) {
      status = NOTIFY_STATUS_FAILED;
      goto out;
    }
    tokens_[free_slot].used = tokens_[free_slot].fresh = true;
    tokens_[free_slot].token = (int)r.token;
    *out_token = (int)r.token;
  }
out:
  errno = saved;
  return status;
}

uint32_t notify_post(const char *name) {
  struct reply r;
  int saved = errno;
  uint32_t status =
      name ? call(POST, name, 0, &r) : NOTIFY_STATUS_INVALID_NAME;
  errno = saved;
  return status;
}

// The first check after registration reports 1, as documented for notify_check;
// the round trip still consumes any post the server recorded.
uint32_t notify_check(int token, int *check) {
  struct reply r;
  int saved = errno, i = slot(token);
  uint32_t status;
  if (i < 0)
    status = NOTIFY_STATUS_INVALID_TOKEN;
  else if (!check)
    status = NOTIFY_STATUS_NULL_INPUT;
  else if ((status = call(CHECK, NULL, (uint32_t)token, &r)) ==
           NOTIFY_STATUS_OK) {
    *check = tokens_[i].fresh || r.check;
    tokens_[i].fresh = false;
  }
  errno = saved;
  return status;
}

uint32_t notify_cancel(int token) {
  struct reply r;
  int saved = errno, i = slot(token);
  uint32_t status = NOTIFY_STATUS_INVALID_TOKEN;
  if (i >= 0) {
    tokens_[i].used = false;
    status = call(CANCEL, NULL, (uint32_t)token, &r);
  }
  errno = saved;
  return status;
}

bool notify_is_valid_token(int token) { return slot(token) >= 0; }
