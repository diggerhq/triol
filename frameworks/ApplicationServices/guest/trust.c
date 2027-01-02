// The single-task guest has no accessibility authority or grants. A request
// to prompt is not authorization. Never use host settings or caller input.
unsigned char AXIsProcessTrusted(void) {
    return 0;
}

unsigned char AXIsProcessTrustedWithOptions(const void *options) {
    (void)options;
    return AXIsProcessTrusted();
}
