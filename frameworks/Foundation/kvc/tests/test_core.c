/* N06 host tests: KVC, KVO, NSPredicate / NSExpression, NSAttributedString.
 * Prints a transcript (pinned in vectors/core-transcript.txt) and a FAIL line for
 * every failed check. Exit status 0 only when every check passed. Tirol-original. */
#include "stub_rt.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures, checks;
#define CHECK(cond) do { checks++; if (!(cond)) { failures++; printf("FAIL line %d: %s\n", __LINE__, #cond); } } while (0)
static const char *d(id v) { static char b[8][256]; static int k; char *s = tk_describe(v); k = (k + 1) % 8; snprintf(b[k], 256, "%s", s); free(s); return b[k]; }
static void flat(char *s) { for (; *s; s++) if (*s == '\n') *s = ' '; }

/* counting allocator over the core's malloc/free (linked with --wrap) */
void *__real_malloc(size_t n);
void __real_free(void *p);
static long live;
void *__wrap_malloc(size_t n) { void *p = __real_malloc(n); if (p) live++; return p; }
void __wrap_free(void *p) { if (p) live--; __real_free(p); }

static void swallow(const char *name, const char *reason) { (void)name; (void)reason; }

/* ---- model classes */
static Class Person, Locked, Observer;
static int set_age_calls;
static id p_name(id self, SEL c) { (void)c; return *(id *)stub_ivar(self, "_name"); }
static void p_setName(id self, SEL c, id v) { (void)c; *(id *)stub_ivar(self, "_name") = v; }
static int p_age(id self, SEL c) { (void)c; return *(int *)stub_ivar(self, "_age"); }
static void p_setAge(id self, SEL c, int v) { (void)c; set_age_calls++; *(int *)stub_ivar(self, "_age") = v; }
static id p_getColor(id self, SEL c) { (void)self; (void)c; return tk_str("getColor"); }
static id p_color(id self, SEL c) { (void)self; (void)c; return tk_str("color"); }
static id p_first(id self, SEL c) { (void)c; return *(id *)stub_ivar(self, "_first"); }
static void p_setFirst(id self, SEL c, id v) { (void)c; *(id *)stub_ivar(self, "_first") = v; }
static id p_last(id self, SEL c) { (void)c; return *(id *)stub_ivar(self, "_last"); }
static void p_setLast(id self, SEL c, id v) { (void)c; *(id *)stub_ivar(self, "_last") = v; }
static id p_fullName(id self, SEL c) {
    (void)c;
    char b[128];
    snprintf(b, sizeof b, "%s %s", tk_str_utf8(p_first(self, 0)), tk_str_utf8(p_last(self, 0)));
    return tk_str(b);
}
static id affects_fullName(Class c, SEL s) { (void)c; (void)s; id k[] = {tk_str("first"), tk_str("last")}; return tk_arr(2, k); }
static int p_quiet(id self, SEL c) { (void)c; return *(int *)stub_ivar(self, "_quiet"); }
static void p_setQuiet(id self, SEL c, int v) { (void)c; *(int *)stub_ivar(self, "_quiet") = v; }
static _Bool auto_quiet(Class c, SEL s) { (void)c; (void)s; return 0; }
static _Bool no_ivars(Class c, SEL s) { (void)c; (void)s; return 0; }
static void locked_setNil(id self, SEL c, const char *key) { (void)c; if (!strcmp(key, "age")) *(int *)stub_ivar(self, "_age") = -1; }

static char log_[8192];
static int notes;
static void observe(id self, SEL c, const char *keyPath, id obj, const tk_change *ch, void *ctx) {
    (void)c; (void)obj;
    notes++;
    (*(int *)stub_ivar(self, "count"))++;
    char line[512];
    snprintf(line, sizeof line, "  kvo %s ctx=%s%s old=%s new=%s\n", keyPath, (const char *)ctx,
             ch->is_prior ? " prior" : "", ch->old_value ? d(ch->old_value) : "-",
             ch->new_value ? d(ch->new_value) : "-");
    strcat(log_, line);
}
static void flush_log(void) { fputs(log_, stdout); log_[0] = 0; }

static void define(void) {
    Person = stub_class("Person", 0, "_name:@,_age:i,_height:d,_isAdmin:B,manager:@,dept:@,_first:@,_last:@,_quiet:i,tags:@");
    tk_class_addMethod(Person, tk_sel("name"), (IMP)p_name, "@@:");
    tk_class_addMethod(Person, tk_sel("setName:"), (IMP)p_setName, "v@:@");
    tk_class_addMethod(Person, tk_sel("age"), (IMP)p_age, "i@:");
    tk_class_addMethod(Person, tk_sel("setAge:"), (IMP)p_setAge, "v@:i");
    tk_class_addMethod(Person, tk_sel("getColor"), (IMP)p_getColor, "@@:");
    tk_class_addMethod(Person, tk_sel("color"), (IMP)p_color, "@@:");
    tk_class_addMethod(Person, tk_sel("first"), (IMP)p_first, "@@:");
    tk_class_addMethod(Person, tk_sel("setFirst:"), (IMP)p_setFirst, "v@:@");
    tk_class_addMethod(Person, tk_sel("last"), (IMP)p_last, "@@:");
    tk_class_addMethod(Person, tk_sel("setLast:"), (IMP)p_setLast, "v@:@");
    tk_class_addMethod(Person, tk_sel("fullName"), (IMP)p_fullName, "@@:");
    tk_class_addMethod(Person, tk_sel("quiet"), (IMP)p_quiet, "i@:");
    tk_class_addMethod(Person, tk_sel("setQuiet:"), (IMP)p_setQuiet, "v@:i");
    stub_addClassMethod(Person, "keyPathsForValuesAffectingFullName", (IMP)affects_fullName, "@#:");
    stub_addClassMethod(Person, "automaticallyNotifiesObserversOfQuiet", (IMP)auto_quiet, "B#:");
    Locked = stub_class("Locked", Person, 0);
    stub_addClassMethod(Locked, "accessInstanceVariablesDirectly", (IMP)no_ivars, "B#:");
    tk_class_addMethod(Locked, tk_sel("setNilValueForKey:"), (IMP)locked_setNil, "v@:*");
    Observer = stub_class("Observer", 0, "count:i");
    tk_class_addMethod(Observer, tk_sel("observeValueForKeyPath:ofObject:change:context:"), (IMP)observe, "v@:**^v^v");
}

static id person(Class c, const char *name, int age, const char *dept) {
    id p = stub_new(c);
    tk_setValueForKey(p, tk_str(name), "name");
    *(int *)stub_ivar(p, "_age") = age;
    if (dept) *(id *)stub_ivar(p, "dept") = tk_str(dept);
    return p;
}

/* send a setter through the object's real isa, as objc_msgSend would */
static void send_setAge(id o, int v) {
    const char *t;
    SEL s = tk_sel("setAge:");
    ((void (*)(id, SEL, int))tk_class_getMethod(tk_object_getClass(o), s, &t))(o, s, v);
}
static void send_obj(id o, const char *sel, id v) {
    const char *t;
    SEL s = tk_sel(sel);
    ((void (*)(id, SEL, id))tk_class_getMethod(tk_object_getClass(o), s, &t))(o, s, v);
}
static void send_int(id o, const char *sel, int v) {
    const char *t;
    SEL s = tk_sel(sel);
    ((void (*)(id, SEL, int))tk_class_getMethod(tk_object_getClass(o), s, &t))(o, s, v);
}

static void test_kvc(void) {
    puts("== kvc");
    id ada = person(Person, "Ada", 36, "eng");
    *(double *)stub_ivar(ada, "_height") = 1.65;
    *(_Bool *)stub_ivar(ada, "_isAdmin") = 1;
    printf("name=%s age=%s height=%s admin=%s color=%s\n", d(tk_valueForKey(ada, "name")),
           d(tk_valueForKey(ada, "age")), d(tk_valueForKey(ada, "height")),
           d(tk_valueForKey(ada, "admin")), d(tk_valueForKey(ada, "color")));
    CHECK(!strcmp(d(tk_valueForKey(ada, "color")), "getColor"));  /* getKey before key */
    CHECK(tk_num_type(tk_valueForKey(ada, "admin")) == 'B');

    set_age_calls = 0;
    tk_setValueForKey(ada, tk_num_ll(37), "age");
    CHECK(set_age_calls == 1 && p_age(ada, 0) == 37);
    tk_setValueForKey(ada, tk_str("42"), "age");
    CHECK(p_age(ada, 0) == 42);
    tk_setValueForKey(ada, tk_num_d(1.8), "height");
    CHECK(*(double *)stub_ivar(ada, "_height") == 1.8);
    tk_setValueForKey(ada, tk_num_b(0), "admin");
    CHECK(*(_Bool *)stub_ivar(ada, "_isAdmin") == 0);

    stub_exceptions = 0;
    tk_setValueForKey(ada, nil, "age");
    printf("setNil: %s\n", stub_last_exception);
    CHECK(stub_exceptions == 1 && p_age(ada, 0) == 42);
    id v = tk_valueForKey(ada, "salary");
    printf("undefined: %s\n", stub_last_exception);
    CHECK(!v && stub_exceptions == 2 && strstr(stub_last_exception, "NSUndefinedKeyException"));
    tk_setValueForKey(ada, tk_num_ll(1), "salary");
    CHECK(stub_exceptions == 3);

    id lock = person(Locked, "Lin", 50, 0);
    tk_valueForKey(lock, "height");   /* ivars not reachable */
    CHECK(stub_exceptions == 4);
    CHECK(!strcmp(d(tk_valueForKey(lock, "name")), "Lin")); /* accessors still are */
    tk_setValueForKey(lock, nil, "age");
    CHECK(p_age(lock, 0) == -1 && stub_exceptions == 4);  /* overridden setNilValueForKey: */

    id boss = person(Person, "Grace", 60, "ops");
    *(id *)stub_ivar(ada, "manager") = boss;
    printf("manager.name=%s\n", d(tk_valueForKeyPath(ada, "manager.name")));
    tk_setValueForKeyPath(ada, tk_str("Grace H."), "manager.name");
    CHECK(!strcmp(d(tk_valueForKeyPath(ada, "manager.name")), "Grace H."));
    CHECK(tk_valueForKeyPath(boss, "manager.name") == nil);

    id team_items[] = {ada, boss, person(Person, "Alan", 41, "eng"), person(Person, "Barbara", 35, "eng")};
    id team = tk_arr(4, team_items);
    char *names = tk_describe(tk_valueForKey(team, "name"));
    flat(names);
    printf("team.name=%s\n", names);
    free(names);
    static const char *const ops[] = {"@count", "@sum.age", "@avg.age", "@max.age", "@min.age", "@min.name",
                                      "@max.name", "@avg.height"};
    for (unsigned i = 0; i < sizeof ops / sizeof *ops; i++) printf("%s=%s\n", ops[i], d(tk_valueForKeyPath(team, ops[i])));
    CHECK(!strcmp(d(tk_valueForKeyPath(team, "@sum.age")), "178"));
    CHECK(!strcmp(d(tk_valueForKeyPath(team, "@avg.age")), "44.5"));
    char *u = tk_describe(tk_valueForKeyPath(team, "@distinctUnionOfObjects.dept"));
    char *w = tk_describe(tk_valueForKeyPath(team, "@unionOfObjects.dept"));
    flat(u); flat(w);
    printf("@distinctUnionOfObjects.dept=%s\n@unionOfObjects.dept=%s\n", u, w);
    CHECK(tk_arr_count(tk_valueForKeyPath(team, "@distinctUnionOfObjects.dept")) == 2);
    free(u); free(w);
    id nested[] = {team, tk_arr(2, team_items)};
    CHECK(tk_arr_count(tk_valueForKeyPath(tk_arr(2, nested), "@distinctUnionOfArrays.name")) == 4);
    CHECK(tk_arr_count(tk_valueForKeyPath(tk_arr(2, nested), "@unionOfArrays.name")) == 6);
}

static void test_kvo(void) {
    puts("== kvo");
    id p = person(Person, "Ada", 36, "eng");
    id o1 = stub_new(Observer), o2 = stub_new(Observer);
    long base = live;

    tk_addObserver(p, o1, "age", TK_KVO_NEW | TK_KVO_OLD, "c1");
    printf("isa=%s class=%s\n", tk_class_getName(tk_object_getClass(p)), tk_class_getName(tk_class_message(p)));
    CHECK(!strcmp(tk_class_getName(tk_object_getClass(p)), "NSKVONotifying_Person"));
    CHECK(tk_class_message(p) == Person);
    notes = 0;
    send_setAge(p, 37);
    CHECK(notes == 1 && p_age(p, 0) == 37);
    tk_setValueForKey(p, tk_num_ll(38), "age");
    CHECK(notes == 2);
    flush_log();

    tk_addObserver(p, o1, "height", TK_KVO_NEW | TK_KVO_OLD | TK_KVO_PRIOR, "c2");
    notes = 0;
    tk_setValueForKey(p, tk_num_d(1.7), "height");  /* ivar path, prior + post */
    CHECK(notes == 2);
    flush_log();

    tk_addObserver(p, o2, "name", TK_KVO_NEW | TK_KVO_INITIAL, "c3");
    CHECK(notes == 3);
    flush_log();

    /* chain */
    id m1 = person(Person, "Grace", 60, 0), m2 = person(Person, "Alan", 41, 0);
    *(id *)stub_ivar(p, "manager") = m1;
    tk_addObserver(p, o2, "manager.name", TK_KVO_NEW | TK_KVO_OLD, "c4");
    notes = 0;
    send_obj(m1, "setName:", tk_str("Grace H."));
    CHECK(notes == 1);
    tk_setValueForKey(p, m2, "manager");
    CHECK(notes == 2);
    send_obj(m1, "setName:", tk_str("Grace again"));  /* detached: silent */
    CHECK(notes == 2);
    send_obj(m2, "setName:", tk_str("Alan T."));
    CHECK(notes == 3);
    flush_log();

    /* dependent key with two observers: exactly one notification each */
    tk_setValueForKey(p, tk_str("Ada"), "first");
    tk_setValueForKey(p, tk_str("Lovelace"), "last");
    tk_addObserver(p, o1, "fullName", TK_KVO_NEW | TK_KVO_OLD, "c5");
    tk_addObserver(p, o2, "fullName", TK_KVO_NEW, "c6");
    *(int *)stub_ivar(o1, "count") = *(int *)stub_ivar(o2, "count") = 0;
    send_obj(p, "setFirst:", tk_str("Augusta"));
    printf("fullName notifications: o1=%d o2=%d\n", *(int *)stub_ivar(o1, "count"), *(int *)stub_ivar(o2, "count"));
    CHECK(*(int *)stub_ivar(o1, "count") == 1);  /* the brief's count check */
    CHECK(*(int *)stub_ivar(o2, "count") == 1);
    flush_log();

    /* manual notification */
    tk_addObserver(p, o1, "quiet", TK_KVO_NEW, "c7");
    notes = 0;
    send_int(p, "setQuiet:", 1);
    CHECK(notes == 0);
    tk_willChangeValueForKey(p, "quiet");
    p_setQuiet(p, 0, 2);
    tk_didChangeValueForKey(p, "quiet");
    CHECK(notes == 1);
    flush_log();

    printf("observations=%d\n", tk_observation_count(p));
    CHECK(tk_observation_count(p) == 7);
    stub_exceptions = 0;
    CHECK(!tk_removeObserver(p, o2, "age", 0));
    printf("remove unregistered: %s\n", stub_last_exception);
    CHECK(stub_exceptions == 1);
    tk_removeObserver(p, o1, "age", "c1");
    tk_removeObserver(p, o1, "height", 0);
    tk_removeObserver(p, o2, "name", 0);
    tk_removeObserver(p, o2, "manager.name", 0);
    tk_removeObserver(p, o1, "fullName", 0);
    tk_removeObserver(p, o2, "fullName", 0);
    tk_removeObserver(p, o1, "quiet", 0);
    notes = 0;
    send_setAge(p, 1);
    send_obj(p, "setFirst:", tk_str("A"));
    send_obj(m2, "setName:", tk_str("x"));
    CHECK(notes == 0 && p_age(p, 0) == 1);
    /* a second full cycle on the already-swizzled class allocates nothing that stays */
    long before = live;
    tk_addObserver(p, o1, "age", TK_KVO_NEW | TK_KVO_OLD | TK_KVO_PRIOR, 0);
    tk_addObserver(p, o1, "manager.name", TK_KVO_NEW | TK_KVO_OLD, 0);
    tk_addObserver(p, o1, "fullName", TK_KVO_NEW, 0);
    tk_addObserver(p, o2, "fullName", TK_KVO_NEW, 0);
    send_setAge(p, 2);
    send_obj(p, "setLast:", tk_str("B"));
    tk_setValueForKey(p, m1, "manager");
    CHECK(notes == 5);
    tk_removeObserver(p, o1, "age", 0);
    tk_removeObserver(p, o1, "manager.name", 0);
    tk_removeObserver(p, o1, "fullName", 0);
    tk_removeObserver(p, o2, "fullName", 0);
    log_[0] = 0;
    printf("observations=%d cycle_live_delta=%ld\n", tk_observation_count(p), live - before);
    CHECK(tk_observation_count(p) == 0 && live == before);
    (void)base;
}

static void test_predicates(void) {
    puts("== predicate");
    id ada = person(Person, "Ada", 36, "eng");
    id tags[] = {tk_str("math"), tk_str("poetry")};
    *(id *)stub_ivar(ada, "tags") = tk_arr(2, tags);
    *(double *)stub_ivar(ada, "_height") = 1.65;
    static const struct { const char *f; int expect; } cases[] = {
        {"name == 'Ada'", 1},
        {"name = \"Ada\" AND age > 30", 1},
        {"age >= 40 OR name BEGINSWITH[c] 'a'", 1},
        {"NOT (age < 18 OR age > 65)", 1},
        {"NOT name == 'Bob'", 1},
        {"age <> 36", 0},
        {"age =< 36 && age => 36", 1},
        {"name ENDSWITH 'da'", 1},
        {"name CONTAINS[cd] 'D'", 1},
        {"name LIKE 'A?a'", 1},
        {"name LIKE[c] 'a*'", 1},
        {"age IN {18, 36, 50}", 1},
        {"age BETWEEN {30, 40}", 1},
        {"ANY tags == 'poetry'", 1},
        {"ALL tags CONTAINS 't'", 1},
        {"NONE tags BEGINSWITH 'z'", 1},
        {"tags CONTAINS 'math'", 1},
        {"manager == nil", 1},
        {"manager != NULL", 0},
        {"height > 1.5 AND height < 1.7", 1},
        {"age + 4 == 40", 1},
        {"age * 2 - 2 == 70", 1},
        {"(age + 4) * 2 == 80", 1},
        {"TRUEPREDICATE", 1},
        {"FALSEPREDICATE OR age == 36", 1},
        {"a == 1 OR (b == 2 AND c == 3)", -1},
        {"(a == 1 OR b == 2) AND (c == 3 OR name == 'Ada')", -1},
        {"name ==[cd] 'ÁDA'", 1},
        {"'dev' IN 'developer'", 1},
        {"name IN {'Ada', 'Grace'} AND NOT age BETWEEN {40, 50}", 1},
        {"age == -36 OR age == 0x24", 1},
        {"admin == YES OR admin == FALSE", 1},
        {"@count == 1 OR name ==", -2},
    };
    for (unsigned i = 0; i < sizeof cases / sizeof *cases; i++) {
        tk_pred *p = tk_predicate_parse(cases[i].f, 0, 0);
        if (!p) { printf("%s => parse error\n", cases[i].f); CHECK(cases[i].expect == -2); continue; }
        char *c = tk_predicate_format(p);
        int r = tk_predicate_evaluate(p, ada, 0, 0, 0);
        printf("%s => %s = %s\n", cases[i].f, c, r ? "YES" : "NO");
        if (cases[i].expect >= 0) CHECK(r == cases[i].expect);  /* -1: keys absent, format only */
        /* round trip: the canonical form parses back to itself */
        tk_pred *q = tk_predicate_parse(c, 0, 0);
        char *c2 = q ? tk_predicate_format(q) : 0;
        CHECK(c2 && !strcmp(c, c2));
        free(c); free(c2);
        tk_predicate_free(p); tk_predicate_free(q);
    }
    /* format arguments */
    id args[] = {tk_str("name"), tk_str("Ada"), tk_num_ll(30), tk_str("x\"y")};
    tk_pred *p = tk_predicate_parse("%K == %@ AND age > %d AND dept != %@", args, 4);
    char *c = tk_predicate_format(p);
    printf("args => %s = %s\n", c, tk_predicate_evaluate(p, ada, 0, 0, 0) ? "YES" : "NO");
    CHECK(!strcmp(c, "name == \"Ada\" AND age > 30 AND dept != \"x\\\"y\""));
    free(c); tk_predicate_free(p);
    /* variables */
    p = tk_predicate_parse("age > $min", 0, 0);
    const char *names[] = {"min"};
    id vals[] = {tk_num_ll(40)};
    CHECK(!tk_predicate_evaluate(p, ada, names, vals, 1));
    vals[0] = tk_num_ll(20);
    CHECK(tk_predicate_evaluate(p, ada, names, vals, 1));
    tk_predicate_free(p);
    /* filtering */
    id team_items[] = {ada, person(Person, "Alan", 41, "eng"), person(Person, "alice", 29, "ops"), person(Person, "Bob", 50, "ops")};
    p = tk_predicate_parse("age > 30 AND name BEGINSWITH[c] 'a'", 0, 0);
    char *f = tk_describe(tk_valueForKey(tk_array_filtered(tk_arr(4, team_items), p), "name"));
    flat(f);
    printf("filtered=%s\n", f);
    CHECK(!strcmp(f, "(     Ada,     Alan )"));
    free(f); tk_predicate_free(p);
    /* errors and unsupported */
    stub_exceptions = 0;
    CHECK(!tk_predicate_parse("name ==", 0, 0));
    CHECK(!tk_predicate_parse("name == 'x' AND", 0, 0));
    CHECK(!tk_predicate_parse("%@ == 1", 0, 0));  /* missing argument */
    printf("parse error: %s\n", stub_last_exception);
    CHECK(stub_exceptions == 3);
    stub_unsupported = 0;
    p = tk_predicate_parse("name MATCHES 'A.*'", 0, 0);
    CHECK(p && !tk_predicate_evaluate(p, ada, 0, 0, 0) && stub_unsupported == 1);
    printf("unsupported: %s\n", stub_last_unsupported);
    tk_predicate_free(p);
    /* expressions */
    static const char *const ex[] = {"2 + 3 * 4", "(2 + 3) * 4", "2 ** 10", "10 / 4", "age - 1", "-(age + 1)", "8 - (2 - 1)", "{1, 'a', SELF}"};
    for (unsigned i = 0; i < sizeof ex / sizeof *ex; i++) {
        tk_expr *e = tk_expression_parse(ex[i], 0, 0);
        char *s = tk_expression_format(e);
        char *val = tk_describe(tk_expression_value(e, ada));
        flat(val);
        printf("expr %s => %s = %s\n", ex[i], s, val);
        free(s); free(val);
        tk_expression_free(e);
    }
}

static void visit(void *ctx, id v, tk_range r, int *stop) {
    (void)stop;
    char line[128];
    snprintf(line, sizeof line, " [%zu,%zu)=%s", (size_t)r.location, (size_t)(r.location + r.length), v ? d(v) : "nil");
    strcat(ctx, line);
}
static void dump(const char *what, const tk_astr *s) {
    char *str = tk_astr_string(s);
    printf("%s \"%s\" len=%zu runs=%zu:", what, str, (size_t)tk_astr_length(s), (size_t)tk_astr_run_count(s));
    free(str);
    for (tk_size i = 0; i < tk_astr_length(s);) {
        tk_range r;
        const tk_attrs *a = tk_astr_attributes_at(s, i, &r);
        printf(" [%zu,%zu){", (size_t)r.location, (size_t)(r.location + r.length));
        for (tk_size k = 0; k < tk_attrs_count(a); k++) printf("%s%s=%s", k ? " " : "", tk_attrs_name(a, k), d(tk_attrs_get(a, tk_attrs_name(a, k))));
        printf("}");
        i = r.location + r.length;
    }
    printf("\n");
}

static void test_attributed(void) {
    puts("== attributed");
    long base = live;
    const char *n[] = {"NSFont"};
    id v[] = {tk_str("Helvetica 12")};
    tk_attrs *font = tk_attrs_make(1, n, v);
    tk_astr *s = tk_astr_make("Hello, world", font);
    dump("init", s);
    CHECK(tk_astr_run_count(s) == 1);
    tk_astr_add_attribute(s, "NSBold", tk_num_b(1), (tk_range){0, 5});
    dump("bold", s);
    CHECK(tk_astr_run_count(s) == 2);
    tk_astr_add_attribute(s, "NSBold", tk_num_b(1), (tk_range){5, 7});
    dump("bold all", s);
    CHECK(tk_astr_run_count(s) == 1);  /* coalesced */
    tk_astr_add_attribute(s, "NSColor", tk_str("red"), (tk_range){7, 5});
    tk_astr_remove_attribute(s, "NSBold", (tk_range){3, 6});
    dump("edit", s);
    tk_range lg;
    id b = tk_astr_attribute_longest(s, "NSFont", 4, &lg, (tk_range){0, 12});
    printf("longest NSFont at 4: %s [%zu,%zu)\n", d(b), (size_t)lg.location, (size_t)(lg.location + lg.length));
    CHECK(lg.location == 0 && lg.length == 12);
    char en[512] = "";
    tk_astr_enumerate_attribute(s, "NSBold", (tk_range){0, 12}, visit, en);
    printf("enumerate NSBold:%s\n", en);
    tk_astr_replace(s, (tk_range){7, 5}, "Tirol 👋");
    dump("replace", s);
    CHECK(tk_astr_length(s) == 15);  /* the emoji is two UTF-16 units */
    tk_astr_replace(s, (tk_range){0, 0}, "¡");
    dump("insert", s);
    tk_astr_set_attributes(s, 0, (tk_range){0, tk_astr_length(s)});
    dump("clear", s);
    CHECK(tk_astr_run_count(s) == 1);
    stub_exceptions = 0;
    CHECK(!tk_astr_attributes_at(s, 99, 0));
    CHECK(!tk_astr_add_attribute(s, "x", tk_num_b(1), (tk_range){10, 10}));
    printf("range: %s\n", stub_last_exception);
    CHECK(stub_exceptions == 2);
    tk_astr_free(s);
    tk_attrs_release(font);
    printf("live_delta=%ld\n", live - base);
    CHECK(live == base);
}

int main(void) {
    tk_set_exception_handler(swallow);
    define();
    test_kvc();
    test_kvo();
    test_predicates();
    test_attributed();
    printf("checks=%d failures=%d\n", checks, failures);
    return failures != 0;
}
