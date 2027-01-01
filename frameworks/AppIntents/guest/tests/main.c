extern __attribute__((swiftcall)) _Bool check_default(const void *, const void *);

int main(void) {
    static const unsigned long type = 1, witness = 2;
    return check_default(&type, &witness) ? 9 : 37;
}
