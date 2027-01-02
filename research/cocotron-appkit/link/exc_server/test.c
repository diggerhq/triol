// Test executable only. Export actual dynamic symbols for the dispatcher.
typedef unsigned int W;
extern int exc_server(W *, W *);
static W input[1317], reply[1308];
static volatile W calls;

#define CHECK(x) do { if (!(x)) return __LINE__; } while (0)

#ifndef OMIT
static int status;
int catch_exception_raise(W p, W thread, W task, int ex, int *code, W count) {
    ++calls;
    CHECK(p == 33 && thread == 99 && task == 101 && ex == 6);
    CHECK(count <= 2 && (!count || code[0] == -7) && (count < 2 || code[1] == 42));
    return status;
}

int catch_exception_raise_state(W p, int ex, const int *code, W count,
                                int *flavor, const W *old, W n, W *out, W *capacity) {
    ++calls;
    CHECK(p == 33 && ex == 6 && *capacity == 1296 && *flavor == 9);
    CHECK(count == 1 && code[0] == -7);
    *flavor += 2;
    *capacity = n + (status == 1);
    for (W i = 0; i < n; ++i) out[i] = old[i] ^ 123;
    return status == 1 ? 0 : status;
}

int catch_exception_raise_state_identity(W p, W thread, W task, int ex,
                                         int *code, W count, int *flavor,
                                         W *old, W n, W *out, W *capacity) {
    CHECK(thread == 99 && task == 101);
    return catch_exception_raise_state(p, ex, code, count, flavor, old, n, out, capacity);
}
#endif

static void request(W id, W codes, W n) {
    W i = id == 2402 ? 6 : 13;
    input[0] = (id == 2402 ? 0 : 0x80000000u) | 0x1112;
    input[2] = 17;
    input[3] = 33;
    input[4] = 1;
    input[5] = id;
    input[6] = 2;
    input[7] = 99;
    input[9] = input[12] = 17 << 16;
    input[10] = 101;
    input[i++] = 0;
    input[i++] = 1;
    input[i++] = 6;
    input[i++] = codes;
    if (codes) input[i++] = -7;
    if (codes == 2) input[i++] = 42;
    if (id != 2401) {
        input[i++] = 9;
        input[i++] = n;
        for (W j = 0; j < n; ++j) input[i++] = j + 8;
    }
    input[1] = i * 4;
}

static int check(int handled, int result, W invoked, W size) {
    W before = calls;
    for (W i = 0; i < 1308; ++i) reply[i] = 0xfeed;
    return exc_server(input, reply) == handled && calls == before + invoked &&
        reply[0] == 18 && reply[1] == size && reply[2] == 17 &&
        !reply[3] && !reply[4] && reply[5] == input[5]+100 &&
        !reply[6] && reply[7] == 1 && (int)reply[8] == result &&
        reply[1307] == 0xfeed;
}

int main(void) {
    request(2401, 2, 0);
    input[5] = 2400;
    CHECK(check(0, -303, 0, 36));
    input[5] = 2404;
    CHECK(check(0, -303, 0, 36));
    for (W id = 2401; id <= 2403; ++id) {
        request(id, 1, 2);
        W bytes = input[1];
        for (W i = 0; i < bytes; ++i) {
            input[1] = i;
            CHECK(check(1, -304, 0, 36));
        }
        input[1] = bytes + 4;
        CHECK(check(1, -304, 0, 36));
        input[1] = bytes;
        input[0] ^= 0x80000000u;
        CHECK(check(1, -304, 0, 36));
        request(id, 1, 2);
        input[id == 2402 ? 9 : 16] = ~0u;
        CHECK(check(1, -304, 0, 36));
        if (id != 2401) {
            request(id, 1, 2);
            input[id == 2402 ? 12 : 19] = 1297;
            CHECK(check(1, -304, 0, 36));
        }
        if (id != 2402) {
            request(id, 1, 2);
            input[6] = 1;
            CHECK(check(1, -304, 0, 36));
            input[6] = 2;
            input[9] = 16 << 16;
            CHECK(check(1, -300, 0, 36));
            input[9] = 17 << 16;
            input[12] |= 1 << 24;
            CHECK(check(1, -300, 0, 36));
        }
    }
#ifdef OMIT
    request(OMIT, 1, 2);
    return exc_server(input, reply); // must terminate with SIGABRT
#else
    for (W n = 0; n <= 2; ++n) {
        request(2401, n, 0);
        CHECK(check(1, 0, 1, 36) && reply[9] == 0xfeed);
    }
    for (W id = 2401; id <= 2403; ++id) {
        request(id, 1, 2);
        status = 5;
        CHECK(check(1, 5, 1, 36));
        status = -305;
        CHECK(check(1, -305, 1, 36));
        status = 0;
        if (id == 2401) continue;
        for (W n = 0; n <= 1296; n += 648) {
            request(id, 1, n);
            CHECK(check(1, 0, 1, 44 + 4*n));
            CHECK(reply[9] == 11 && reply[10] == n);
            for (W i = 0; i < n; ++i) CHECK(reply[11+i] == ((i+8)^123));
        }
        status = 1;
        CHECK(check(1, -307, 1, 36));
        status = 0;
    }
    return 0;
#endif
}
