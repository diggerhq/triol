// Original L01-2 probe. No SDK headers needed for the Linux cross-build.
typedef struct _opaque_pthread_t *thread;
extern int pthread_create(thread *, const void *, void *(*)(void *), void *);
extern int pthread_join(thread, void **);
extern long write(int, const void *, unsigned long);

static __thread volatile unsigned long words[2] = {0x4c30315f544c5631UL, 1000};
struct result {
    unsigned long id, value;
};

static void *run(void *arg) {
    struct result *r = arg;
    if (words[0] != 0x4c30315f544c5631UL) return arg;
    for (unsigned i = 0; i < 20000; ++i) ++words[1];
    words[1] += r->id;
    r->value = words[1];
    return 0;
}

int main(void) {
    thread threads[4];
    struct result results[4] = {0};
    words[1] = 42;
    for (unsigned i = 0; i < 4; ++i) {
        results[i].id = i + 1;
        if (pthread_create(&threads[i], 0, run, &results[i])) return 1;
    }
    for (unsigned i = 0; i < 4; ++i) {
        void *error;
        if (pthread_join(threads[i], &error) || error) return 2;
        unsigned long n = results[i].value;
        char line[] = "0 00000\n";
        line[0] += i + 1;
        for (unsigned p = 6; p >= 2; --p, n /= 10) line[p] += n % 10;
        if (n || write(1, line, 8) != 8) return 3;
    }
    return words[1] == 42 ? 0 : 4;
}
