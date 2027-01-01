// Poison x0 independently of the swift_context argument in x20.
extern __attribute__((swiftcall)) unsigned *project(
    unsigned *decoy, unsigned *self __attribute__((swift_context)))
    __asm__("_$s10AppIntents15IntentParameterC14projectedValueACyxGvg");

int main(void) {
    unsigned a = 1, b = 1, decoy = 8;
    unsigned *first = project(&decoy, &a);
    if (first != &a || a != 2 || decoy != 8) return 10;
    unsigned *second = project(&decoy, &b);
    if (second != &b || b != 2 || a != 2) return 11;
    unsigned *third = project(&decoy, &a);
    if (third != first || a != 3 || b != 2 || decoy != 8) return 12;
    --*first;
    --*second;
    --*third;
    return a == 1 && b == 1 ? 37 : 13;
}
