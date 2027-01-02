// gethostbyname/getaddrinfo through the guest resolver: numeric forms, then
// the guest hosts file. There is no DNS transport yet; other names are absent.
#include "internal.h"

int h_errno;

#define MAX_ADDRS 16
#define MAX_ALIASES 15
#define POOL 32
#define NAME_MAX_BYTES 256

struct address {
  int family;
  uint8_t bytes[16];
};
struct found {
  unsigned count;
  struct address addr[MAX_ADDRS];
  char canon[NAME_MAX_BYTES];
  char *aliases[MAX_ALIASES + 1];
  char alias_text[LINE_MAX_BYTES];
};
static struct found found;

static bool parse_numeric(const char *s, struct address *a) {
  if (parse_ipv4(s, a->bytes)) {
    a->family = AF_INET;
    return true;
  }
  if (parse_ipv6(s, a->bytes)) {
    a->family = AF_INET6;
    return true;
  }
  return false;
}

// Collects addresses of FAMILY (0 = both) for NAME from every matching hosts
// line in file order. The canonical name and aliases come from the first.
static bool hosts_lookup(const char *name, int family) {
  found.count = 0;
  found.aliases[0] = NULL;
  if (!reader_open(HOSTS_PATH))
    return false;
  for (char *line; (line = reader_next());) {
    char *t[2 + MAX_ALIASES];
    unsigned n = tokens(line, t, 2 + MAX_ALIASES);
    struct address a;
    if (n < 2 || !parse_numeric(t[0], &a) || (family && a.family != family))
      continue;
    unsigned i = 1;
    while (i < n && !str_eq_nocase(t[i], name))
      i++;
    if (i == n || found.count == MAX_ADDRS)
      continue;
    if (!found.count) {
      if (!str_copy(found.canon, sizeof found.canon, t[1]))
        continue;
      char *p = found.alias_text;
      unsigned k = 0;
      for (i = 2; i < n; i++) {
        size_t len = str_len(t[i]) + 1;
        mem_copy(p, t[i], len); // fits: tokens come from one line
        found.aliases[k++] = p;
        p += len;
      }
      found.aliases[k] = NULL;
    }
    found.addr[found.count++] = a;
  }
  if (!reader_close())
    found.count = 0;
  return found.count > 0;
}

static struct hostent host;
static char host_name[NAME_MAX_BYTES];
static uint8_t host_addr[4];
static char *host_addrs[2] = {(char *)host_addr, NULL};
static char *no_aliases[1];

struct hostent *gethostbyname(const char *name) {
  int saved = errno;
  struct address a;
  struct hostent *result = NULL;
  h_errno = HOST_NOT_FOUND;
  if (!name || !str_copy(host_name, sizeof host_name, name))
    goto out;
  host.h_aliases = no_aliases;
  if (parse_ipv4(name, a.bytes)) {
    a.family = AF_INET;
  } else if (hosts_lookup(name, AF_INET)) {
    a = found.addr[0];
    str_copy(host_name, sizeof host_name, found.canon);
    host.h_aliases = found.aliases;
  } else {
    goto out;
  }
  mem_copy(host_addr, a.bytes, 4);
  host.h_name = host_name;
  host.h_addrtype = AF_INET;
  host.h_length = 4;
  host.h_addr_list = host_addrs;
  h_errno = 0;
  result = &host;
out:
  errno = saved;
  return result;
}

// Port lookup in the services file: "name port/proto aliases...".
static bool service_lookup(const char *name, const char *proto,
                           uint32_t *port) {
  bool hit = false;
  if (!reader_open(SERVICES_PATH))
    return false;
  for (char *line; !hit && (line = reader_next());) {
    char *t[16];
    unsigned n = tokens(line, t, 16);
    if (n < 2)
      continue;
    char *slash = t[1];
    while (*slash && *slash != '/')
      slash++;
    if (!*slash)
      continue;
    *slash = 0;
    uint32_t p;
    if (!parse_u32(t[1], &p) || p > 65535 || !str_eq(slash + 1, proto))
      continue;
    for (unsigned i = 0; i < n && !hit; i++)
      if (i != 1 && str_eq(t[i], name))
        hit = true, *port = p;
  }
  return reader_close() && hit;
}

struct node {
  bool used;
  struct addrinfo ai;
  union {
    struct sockaddr sa;
    struct sockaddr_in in;
    struct sockaddr_in6 in6;
  } addr;
  char canon[NAME_MAX_BYTES];
};
static struct node pool[POOL];

void freeaddrinfo(struct addrinfo *ai) {
  while (ai) {
    struct node *n = (struct node *)((char *)ai - __builtin_offsetof(struct node, ai));
    ai = ai->ai_next;
    n->used = false;
  }
}

static struct node *take(void) {
  for (unsigned i = 0; i < POOL; i++)
    if (!pool[i].used) {
      mem_zero(&pool[i], sizeof pool[i]);
      pool[i].used = true;
      return &pool[i];
    }
  return NULL;
}

static uint16_t be16(uint32_t v) {
  uint8_t b[2] = {(uint8_t)(v >> 8), (uint8_t)v};
  uint16_t r;
  mem_copy(&r, b, 2);
  return r;
}

#define KNOWN_FLAGS                                                            \
  (AI_PASSIVE | AI_CANONNAME | AI_NUMERICHOST | AI_NUMERICSERV | AI_ALL |      \
   AI_V4MAPPED_CFG | AI_ADDRCONFIG | AI_V4MAPPED)

static int resolve(const char *node, const char *service,
                   const struct addrinfo *hints, struct addrinfo **res) {
  int flags = 0, family = AF_UNSPEC, socktype = 0, protocol = 0;
  if (hints) {
    if (hints->ai_addrlen || hints->ai_canonname || hints->ai_addr ||
        hints->ai_next)
      return EAI_BADHINTS;
    flags = hints->ai_flags;
    family = hints->ai_family;
    socktype = hints->ai_socktype;
    protocol = hints->ai_protocol;
  }
  if (!node && !service)
    return EAI_NONAME;
  if (flags & ~KNOWN_FLAGS)
    return EAI_BADFLAGS;
  if (family != AF_UNSPEC && family != AF_INET && family != AF_INET6)
    return EAI_FAMILY;
  if (socktype < 0 || socktype > SOCK_RAW)
    return EAI_SOCKTYPE;
  if (protocol &&
      !(protocol == IPPROTO_TCP && (socktype == 0 || socktype == SOCK_STREAM)) &&
      !(protocol == IPPROTO_UDP && (socktype == 0 || socktype == SOCK_DGRAM)) &&
      socktype != SOCK_RAW)
    return EAI_BADHINTS;

  // Socket types to emit: datagram before stream, as the reference profile
  // is expected to order them (unverified until the Mac capture).
  struct kind {
    int socktype, protocol;
    uint32_t port;
  } kinds[2];
  unsigned nkinds = 0;
  if ((socktype == 0 || socktype == SOCK_DGRAM) &&
      (protocol == 0 || protocol == IPPROTO_UDP))
    kinds[nkinds++] = (struct kind){SOCK_DGRAM, IPPROTO_UDP, 0};
  if ((socktype == 0 || socktype == SOCK_STREAM) &&
      (protocol == 0 || protocol == IPPROTO_TCP))
    kinds[nkinds++] = (struct kind){SOCK_STREAM, IPPROTO_TCP, 0};
  if (socktype == SOCK_RAW) {
    if (service)
      return EAI_SERVICE;
    kinds[nkinds++] = (struct kind){SOCK_RAW, protocol, 0};
  }
  if (service) {
    uint32_t port;
    if (parse_u32(service, &port)) {
      if (port > 65535)
        return EAI_SERVICE;
      for (unsigned i = 0; i < nkinds; i++)
        kinds[i].port = port;
    } else if (flags & AI_NUMERICSERV) {
      return EAI_NONAME;
    } else {
      unsigned keep = 0;
      for (unsigned i = 0; i < nkinds; i++)
        if (service_lookup(service,
                           kinds[i].socktype == SOCK_DGRAM ? "udp" : "tcp",
                           &kinds[i].port))
          kinds[keep++] = kinds[i];
      nkinds = keep;
      if (!nkinds)
        return EAI_SERVICE;
    }
  }

  struct address addrs[MAX_ADDRS];
  unsigned naddrs = 0;
  const char *canon = node;
  if (!node) {
    bool passive = flags & AI_PASSIVE;
    if (family != AF_INET) {
      addrs[naddrs] = (struct address){AF_INET6, {0}};
      if (!passive)
        addrs[naddrs].bytes[15] = 1;
      naddrs++;
    }
    if (family != AF_INET6) {
      addrs[naddrs] = (struct address){AF_INET, {0}};
      if (!passive)
        addrs[naddrs].bytes[0] = 127, addrs[naddrs].bytes[3] = 1;
      naddrs++;
    }
  } else if (parse_numeric(node, &addrs[0])) {
    naddrs = 1;
    if (family == AF_INET6 && addrs[0].family == AF_INET &&
        (flags & AI_V4MAPPED)) {
      struct address m = {AF_INET6, {0}};
      m.bytes[10] = m.bytes[11] = 0xff;
      mem_copy(m.bytes + 12, addrs[0].bytes, 4);
      addrs[0] = m;
    }
    if (family && addrs[0].family != family)
      return EAI_NONAME;
  } else if (flags & AI_NUMERICHOST) {
    return EAI_NONAME;
  } else {
    if (!hosts_lookup(node, 0))
      return EAI_NONAME;
    canon = found.canon;
    bool any6 = false;
    for (unsigned i = 0; i < found.count; i++)
      any6 |= found.addr[i].family == AF_INET6;
    // IPv6 before IPv4, otherwise file order.
    for (int pass = 0; pass < 2; pass++)
      for (unsigned i = 0; i < found.count; i++) {
        struct address a = found.addr[i];
        if ((a.family == AF_INET6) != (pass == 0))
          continue;
        if (family == AF_INET6 && a.family == AF_INET) {
          if (!(flags & AI_V4MAPPED) || (any6 && !(flags & AI_ALL)))
            continue;
          struct address m = {AF_INET6, {0}};
          m.bytes[10] = m.bytes[11] = 0xff;
          mem_copy(m.bytes + 12, a.bytes, 4);
          a = m;
        } else if (family && a.family != family) {
          continue;
        }
        addrs[naddrs++] = a;
      }
    if (!naddrs)
      return EAI_NONAME;
  }

  struct addrinfo *head = NULL, **tail = &head;
  for (unsigned i = 0; i < naddrs; i++)
    for (unsigned k = 0; k < nkinds; k++) {
      struct node *n = take();
      if (!n) {
        freeaddrinfo(head);
        return EAI_MEMORY;
      }
      struct addrinfo *ai = &n->ai;
      ai->ai_family = addrs[i].family;
      ai->ai_socktype = kinds[k].socktype;
      ai->ai_protocol = kinds[k].protocol;
      ai->ai_addr = &n->addr.sa;
      if (addrs[i].family == AF_INET) {
        n->addr.in.sin_len = sizeof n->addr.in;
        n->addr.in.sin_family = AF_INET;
        n->addr.in.sin_port = be16(kinds[k].port);
        mem_copy(&n->addr.in.sin_addr, addrs[i].bytes, 4);
        ai->ai_addrlen = sizeof n->addr.in;
      } else {
        n->addr.in6.sin6_len = sizeof n->addr.in6;
        n->addr.in6.sin6_family = AF_INET6;
        n->addr.in6.sin6_port = be16(kinds[k].port);
        mem_copy(&n->addr.in6.sin6_addr, addrs[i].bytes, 16);
        ai->ai_addrlen = sizeof n->addr.in6;
      }
      if (head == NULL && (flags & AI_CANONNAME) && canon) {
        if (!str_copy(n->canon, sizeof n->canon, canon)) {
          n->used = false;
          return EAI_OVERFLOW;
        }
        ai->ai_canonname = n->canon;
      }
      *tail = ai;
      tail = &ai->ai_next;
    }
  *res = head;
  return 0;
}

int getaddrinfo(const char *node, const char *service,
                const struct addrinfo *hints, struct addrinfo **res) {
  int saved = errno;
  *res = NULL;
  int rc = resolve(node, service, hints, res);
  errno = saved;
  return rc;
}

const char *gai_strerror(int code) {
  static const char *const text[] = {
      "Success",
      "Address family for hostname not supported",
      "Temporary failure in name resolution",
      "Invalid value for ai_flags",
      "Non-recoverable failure in name resolution",
      "ai_family not supported",
      "Memory allocation failure",
      "No address associated with hostname",
      "nodename nor servname provided, or not known",
      "servname not supported for ai_socktype",
      "ai_socktype not supported",
      "System error",
      "Invalid value for hints",
      "Resolved protocol is unknown",
      "Argument buffer overflow",
  };
  return code >= 0 && code < (int)(sizeof text / sizeof *text)
             ? text[code]
             : "Unknown error";
}
