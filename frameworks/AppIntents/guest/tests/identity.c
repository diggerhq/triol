// Exercise the same ABI contract against host Swift and the guest image.
#if defined(__APPLE__)
#define PROTOCOL "_$s10AppIntents24PersistentlyIdentifiable"
#else
#define PROTOCOL "$s10AppIntents24PersistentlyIdentifiable"
#endif
#define GETTER PROTOCOL "P20persistentIdentifierSSvgZT"
#define SWIFT __attribute__((swiftcall))
#define SELF __attribute__((swift_context))
extern const int descriptor[] __asm__(PROTOCOL "Mp");
extern const int requirement[] __asm__(GETTER "q");
typedef struct { unsigned long first, second; } Words;
typedef struct Table Table;
typedef SWIFT Words (*Getter)(void *SELF, void *, const Table *);
struct Table { const void *conformance; Getter getter; };
extern SWIFT Words dispatch(void *SELF, void *, const Table *) __asm__(GETTER "j");

static int token, metadata;
static SWIFT Words identify(void *SELF self, void *type, const Table *table) {
    if (self != &token || type != &metadata || table->getter != identify)
        return (Words){0, 0};
    return (Words){0x12345678, 0xabcdef01};
}

static const void *relative(const int *field) {
    return (const void *)((unsigned long)field + *field);
}

static int matches(const char *s, const char *expected) {
    while (*expected && *expected == *s) { ++expected; ++s; }
    return *s == *expected;
}

int main(void) {
    const int *p = descriptor;
    if (p[0] != 0x30043 || p[3] || p[4] != 1 || p[5]) return 1;
    const int *module = relative(p + 1);
    if (module[0] || module[1] || !matches(relative(module + 2), "AppIntents")) return 2;
    if (!matches(relative(p + 2), "PersistentlyIdentifiable")) return 3;
    if (p + 6 != requirement || requirement[0] != 3 || requirement[1]) return 4;
    Table table = {0, identify};
    Words value = dispatch(&token, &metadata, &table);
    if (value.first != 0x12345678 || value.second != 0xabcdef01) return 5;
    return 37;
}
