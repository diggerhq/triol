// Original ARM64 exc.defs demultiplexer. See README.md for wire references.
// MIG callers own separate, four-byte-aligned input and reply buffers.
// Input must include a header and the declared message. State replies need
// 44 + 4 * 1296 bytes. The C ABI supplies no separate buffer capacities.
typedef unsigned int word;
_Static_assert(sizeof(word) == 4, "Mach wire word");
typedef int (*raise_fn)(word, word, word, int, int *, word);
typedef int (*state_fn)(word, int, const int *, word, int *, const word *,
                        word, word *, word *);
typedef int (*identity_fn)(word, word, word, int, int *, word, int *,
                           word *, word, word *, word *);
extern void *dlsym(void *, const char *);
extern _Noreturn void abort(void);

enum {
    RAISE = 2401, STATE, IDENTITY,
    TYPE_ERROR = -300, BAD_ID = -303, BAD_ARGUMENTS = -304, TOO_LARGE = -307,
    MAX_STATE = 1296
};

// Lookup only after decoding a recognized request. No shared cache or
// retained image pointers. As in libsyscall, a missing catcher is fatal.
static void *catcher(const char *name) {
#ifdef __APPLE__
    void *scope = (void *)-2; // Darwin RTLD_DEFAULT
#else
    void *scope = 0; // ELF dynamic-link tests
#endif
    void *fn = dlsym(scope, name);
    if (!fn) abort();
    return fn;
}

int exc_server(word *in, word *out) {
    const word id = in[5], bytes = in[1];
    out[0] = in[0] & 255;
    out[1] = 36;
    out[2] = in[2];
    out[3] = out[4] = 0;
    out[5] = id + 100;
    out[6] = 0;
    out[7] = 1; // native little-endian NDR
    if (id < RAISE || id > IDENTITY) {
        out[8] = BAD_ID;
        return 0;
    }

    out[8] = BAD_ARGUMENTS;
    const int ports = id != STATE;
    const word ndr = ports ? 13 : 6;
    const word base = ndr + 4; // first exception code
    const word fixed = base + (id == RAISE ? 0 : 2);
    const word limit = fixed + 2 + (id == RAISE ? 0 : MAX_STATE);
    if ((in[0] >> 31) != (word)ports || bytes % 4 ||
        bytes < fixed * 4 || bytes > limit * 4) return 1;
    if (ports) {
        if (in[6] != 2) return 1;
        // Received port descriptors have type zero and disposition PORT_SEND.
        if (in[9] >> 16 != 17 || in[12] >> 16 != 17) {
            out[8] = TYPE_ERROR;
            return 1;
        }
    }
    const word count = in[base - 1];
    if (count > 2 || bytes / 4 < fixed + count) return 1;
    int exception = (int)in[base - 2];
    int *code = (int *)(in + base);
    if (id == RAISE) {
        if (bytes / 4 == base + count) {
            raise_fn fn = (raise_fn)catcher("catch_exception_raise");
            out[8] = fn(in[3], in[7], in[10], exception, code, count);
        }
        return 1;
    }

    word *state = in + base + count;
    const word old_count = state[1];
    if (old_count > MAX_STATE || bytes / 4 != fixed + count + old_count)
        return 1;
    int flavor = (int)state[0];
    word capacity = MAX_STATE;
    int status;
    if (id == STATE) {
        state_fn fn = (state_fn)catcher("catch_exception_raise_state");
        status = fn(in[3], exception, code, count, &flavor, state + 2,
                    old_count, out + 11, &capacity);
    } else {
        identity_fn fn = (identity_fn)catcher("catch_exception_raise_state_identity");
        status = fn(in[3], in[7], in[10], exception, code, count, &flavor,
                    state + 2, old_count, out + 11, &capacity);
    }
    if (!status && capacity > MAX_STATE) status = TOO_LARGE;
    out[8] = status;
    if (!status) {
        out[9] = flavor;
        out[10] = capacity;
        out[1] = 44 + 4 * capacity;
    }
    return 1;
}
