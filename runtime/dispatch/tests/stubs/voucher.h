/* Test-only OS object with an observable retain count. */
struct voucher_s { unsigned refs; };
void os_release(void *object);
