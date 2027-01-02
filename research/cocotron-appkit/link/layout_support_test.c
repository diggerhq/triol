/* Verify the entire reply including untouched words and boundary guards. */
#include <assert.h>
#include <string.h>

unsigned char NDR_record[8] = {0, 0, 0, 0, 1, 0, 0, 0};
void mig_reply_setup(const void *, void *);

static void check_queries(void);
int main(void) {
    check_queries();
    const unsigned request[] = {0x80fff211, 128, 0x303, 0x407, 0x501, 0xfffffffe};
    unsigned out[11];
    memset(out, 0xa5, sizeof out);
    mig_reply_setup(request, out + 1);
    const unsigned expected[] = {
        0xa5a5a5a5, 18, 36, 0x407, 0, 0xa5a5a5a5, 98, 0, 1, 0xa5a5a5a5, 0xa5a5a5a5
    };
    assert(!memcmp(out, expected, sizeof out));
    unsigned shared[] = {0, 24, 123, 0, 0, 400, 0, 0, 7};
    mig_reply_setup(shared, shared);
    const unsigned local[] = {0, 36, 0, 0, 0, 500, 0, 1, 7};
    assert(!memcmp(shared, local, sizeof shared));
}

static int audit_result;
int getaudit_addr(void *record, int length) {
    assert(length == 48 && (unsigned long)record % 8 == 0);
    const unsigned data[] = {1, 2, 3, 4, 16, 6, 7, 8, 9, 10, 11, 12};
    memcpy(record, data, sizeof data);
    return audit_result;
}

int getaudit(void *);
int __darling_get_platform_identity(void *);

static void check_queries(void) {
    unsigned buffer[8] = {0};
    const unsigned empty[8] = {0};
    audit_result = -1;
    assert(getaudit(buffer + 1) == -1);
    assert(!memcmp(buffer, empty, sizeof buffer));
    audit_result = 0;
    assert(getaudit(buffer + 1) == 0);
    const unsigned expected[] = {0, 1, 2, 3, 4, 6, 10, 0};
    assert(!memcmp(buffer, expected, sizeof buffer));
    assert(__darling_get_platform_identity(buffer) == 5);
    assert(!memcmp(buffer, expected, sizeof buffer));
}
