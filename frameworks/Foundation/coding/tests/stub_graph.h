/* STUB: a minimal Foundation-like object graph standing in for N02
 * (frameworks/Foundation/core), which is not on main yet. Test-only; listed
 * under "## Stubs" in the PR. Objects are arena-allocated and freed together
 * by stub_reset(); retain/release only keep counts so tests can check balance. */
#ifndef STUB_GRAPH_H
#define STUB_GRAPH_H

#include "../include/tcoding.h"

typedef struct sobj sobj;
struct sobj {
    const tc_class *cls;
    long refs;
    tc_value *pv;            /* NSString/NSNumber/NSData value, NSMutableString text */
    double time;             /* NSDate */
    sobj **items;            /* NSArray objects, NSDictionary values */
    sobj **keys;             /* NSDictionary keys */
    size_t n;
    /* Person / Gadget / Legacy fields */
    sobj *name, *friend_, *tags, *gadget;
    int64_t age;
    double score;
    float ratio;
    int flag;
    uint8_t blob[8];
    size_t blob_n;
    int initialised;         /* set when initWithCoder: finished */
};

extern const tc_class SObject, SString, SMutableString, SNumber, SData, SArray,
    SMutableArray, SDictionary, SDate, SNull, SPerson, SGadget, SLegacy;

extern const tc_runtime stub_runtime;

sobj *s_str(const char *utf8);
sobj *s_mstr(const char *utf8);
sobj *s_num_int(int64_t v);
sobj *s_num_real(double v);
sobj *s_num_bool(int b);
sobj *s_data(const void *p, size_t n);
sobj *s_date(double t);
sobj *s_null(void);
sobj *s_array(const tc_class *cls, size_t n, sobj **items);
sobj *s_dict(size_t n, sobj **keys, sobj **vals);
sobj *s_person(const char *name, int64_t age);
sobj *s_gadget(void);
sobj *s_legacy(void);

/* Deep description for comparisons ("Person{name=..."); cycles print "^". */
char *s_describe(sobj *o);
void stub_reset(void);
long stub_live_refs(void);   /* sum of refs over the arena */

#endif
