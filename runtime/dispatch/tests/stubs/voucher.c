#include "voucher.h"
void *os_retain(void *object) {
  struct voucher_s *token = object;
  __atomic_add_fetch(&token->refs, 1, __ATOMIC_SEQ_CST);
  return token;
}
void os_release(void *object) {
  struct voucher_s *token = object;
  __atomic_sub_fetch(&token->refs, 1, __ATOMIC_SEQ_CST);
}
