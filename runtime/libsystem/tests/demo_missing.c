/* C04 negative demo (original, Apache-2.0): imports a name the guest library does not
 * export, so the plan must fail with unresolved_symbol. */
int printf(const char *, ...);
int main(void) { return printf("x") > 0; }
