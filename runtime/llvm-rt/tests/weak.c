// Small A12 reproducer with no C++ headers or runtime imports.
__attribute__((weak)) int value(void) { return 42; }
int main(void) { return value(); }
