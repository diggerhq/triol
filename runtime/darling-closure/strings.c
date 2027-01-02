// SPDX-License-Identifier: Apache-2.0
// Fixed-size MIG fields include their terminating NUL in the count.
static int copy_field(char *out, const char *src, int size, int pad) {
    if (size <= 0) return 0;
    int n = 0;
    while (n < size - 1 && src[n]) {
        out[n] = src[n];
        ++n;
    }
    out[n++] = 0;
    if (pad) {
        for (int i = n; i < size; ++i) out[i] = 0;
    }
    return n;
}

int mig_strncpy(char *out, const char *src, int size) {
    return copy_field(out, src, size, 0);
}

int mig_strncpy_zerofill(char *out, const char *src, int size) {
    return copy_field(out, src, size, 1);
}
