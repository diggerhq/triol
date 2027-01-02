// SPDX-License-Identifier: Apache-2.0
#include <Block.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

// The pinned Darling libtrace os_log_spi.c hook borrows this record.
struct message {
  uint64_t trace_id;
  char padding[80];
  const char *format;
  const uint8_t *buffer;
  size_t size;
  const uint8_t *private_data;
  size_t private_size;
  const char *subsystem, *category;
};
typedef void (^Hook)(uint8_t, struct message *);
extern Hook os_log_set_hook(uint8_t, Hook);
extern char *os_log_copy_message_string(struct message *);
extern int probe(void);
static int seen, bad;
int main(void) {
  static const char *const expected[] = {"startup complete", "failed", "fault"};
  static const uint8_t types[] = {1, 16, 17};
  Hook hook = ^(uint8_t level, struct message *m) {
    int i = seen++;
    char *decoded = os_log_copy_message_string(m);
    if (i >= 3 || types[i] != level || !decoded ||
        strcmp(decoded, expected[i]) || strcmp(m->format, expected[i]) ||
        m->size != 2 || m->buffer[0] || m->buffer[1] ||
        strcmp(m->subsystem, "dev.tirol") ||
        strcmp(m->category, i == 1 ? "other" : "startup"))
      bad = 1;
    free(decoded);
  };
  if (os_log_set_hook(1, hook))
    return 2;
  int rc = probe();
  Hook old = os_log_set_hook(1, NULL);
  if (old != hook)
    return 3;
  Block_release(old);
  if (rc != 37)
    return rc;
  return seen == 3 && !bad ? 37 : 4;
}
