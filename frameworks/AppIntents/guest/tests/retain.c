// Test-only ownership counter. Never linked into the framework.
unsigned *swift_retain(unsigned *count) {
    ++*count;
    return count;
}
