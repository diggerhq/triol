/* Original EL0 probe for the C05 QEMU virt profile. */
typedef unsigned long u64;
extern int getpid(void);
static int (*volatile current_pid)(void) = getpid;
int main(int argc, char **argv) {
  volatile unsigned char *rw = (void *)0xfffffc000ul;
  volatile unsigned char *ro = (void *)0xfffff4000ul;
  if (*(volatile unsigned *)(rw + 0x100) != 0) return 81;
  const char signature[] = "commpage 64-bit";
  for (unsigned i = 0; i < sizeof signature; i++)
    if (rw[i] != signature[i]) return 82;
  if (rw[0x22] != 1 || rw[0x25] != 14 || ro[0x25] != 14 || ro[0x37] != 14 ||
      *(volatile u64 *)(rw + 0x38) != (512ul << 20) || rw[0x90] != 1) return 83;
  u64 counter;
  __asm__ volatile("mrs %0, cntvct_el0" : "=r"(counter));
  if (!counter || argc != 2 || current_pid() <= 0) return 84;
  switch (argv[1][0]) {
    case 'w': rw[0x100] = 1; break;
    case 'r': ro[0x25] = 1; break;
    case 'x': ((void (*)(void))rw)(); break;
    case 'y': ((void (*)(void))ro)(); break;
    case 'p': return 37;
  }
  return 85;
}
