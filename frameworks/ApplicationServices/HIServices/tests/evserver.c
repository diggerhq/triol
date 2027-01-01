/* Stub event router (test configuration only): stands in for X04 input
 * injection plus the window server's tap chain and focus delivery. It is
 * not the real X04; it takes X04-style key records (t= k= f=) from
 * CGEventPost and from tests/inject, runs them through the registered taps
 * in location then placement order, and delivers the result to the app
 * that claimed focus. A tap that does not answer in 1 s is disabled and
 * told with kCGEventTapDisabledByTimeout, and the event passes unchanged.
 * Tap registration is refused for untrusted peers. Logs to stdout. */
#define _GNU_SOURCE
#include "HIServices.h"
#include "Internal.h"
#include "hostports.h"
#include <stdio.h>
#include <string.h>
#include <time.h>

enum { MaxConns = 16, MaxRTaps = 16, MaxQueue = 32 };

typedef struct { WireConn w; int pid; } Conn;
typedef struct {
    int conn; /* -1 unused */
    long long id;
    int loc, place, opts, enabled;
    unsigned long long mask;
} RTap;
typedef struct { int loc; uint32_t type, key; uint64_t flags; } Ev;

static Conn conns[MaxConns];
static RTap chain[MaxRTaps]; /* kept in delivery order */
static int chainLen;
static Ev queue[MaxQueue];
static int qLen, focus = -1;
static struct { int busy, waiting, next; long long seq; long deadline; } fly;
static long long seqNo;

static long nowMs(void)
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static void logEv(const char *what, const Ev *e)
{
    printf("router: %s t=%u k=%02x f=%llx\n", what, e->type, e->key,
           (unsigned long long)e->flags);
    fflush(stdout);
}

static void send(int c, WireLine *l)
{
    if (!WireSend(&conns[c].w, l))
        WireClose(&conns[c].w);
}

static void addTap(int c, long long id, int loc, int place, int opts,
                   unsigned long long mask)
{
    WireLine l;
    int ok = HostTrusted(conns[c].pid) && chainLen < MaxRTaps;
    LineStart(&l, "K");
    LineDec(&l, id);
    LineDec(&l, ok ? 0 : 1);
    send(c, &l);
    char who[64] = "?";
    HostIdentity(conns[c].pid, who, sizeof who);
    printf("router: tap %lld %s for %s\n", id, ok ? "accepted" : "refused",
           who);
    fflush(stdout);
    if (!ok)
        return;
    /* insert at the head or tail of its location group */
    int at = 0;
    while (at < chainLen && (chain[at].loc < loc ||
                             (chain[at].loc == loc && place == 1)))
        at++;
    memmove(&chain[at + 1], &chain[at], sizeof chain[0] * (size_t)(chainLen - at));
    chain[at] = (RTap){ c, id, loc, place, opts, 1, mask };
    chainLen++;
    if (fly.busy && at < fly.next)
        fly.next++;
}

static void removeTap(int i)
{
    memmove(&chain[i], &chain[i + 1], sizeof chain[0] * (size_t)(chainLen - i - 1));
    chainLen--;
    if (fly.busy && i < fly.next)
        fly.next--;
}

static void pop(void)
{
    memmove(&queue[0], &queue[1], sizeof queue[0] * (size_t)(qLen - 1));
    qLen--;
    fly.busy = 0;
}

static void advance(void)
{
    while (qLen) {
        Ev *e = &queue[0];
        if (!fly.busy) {
            fly.busy = 1;
            fly.next = 0;
            fly.waiting = 0;
            logEv("in", e);
        }
        if (fly.waiting)
            return;
        while (fly.next < chainLen) {
            RTap *t = &chain[fly.next];
            if (t->loc >= e->loc && t->enabled &&
                conns[t->conn].w.handle >= 0 &&
                e->type < 64 && (t->mask >> e->type & 1))
                break;
            fly.next++;
        }
        if (fly.next < chainLen) {
            RTap *t = &chain[fly.next];
            WireLine l;
            fly.seq = ++seqNo;
            LineStart(&l, "V");
            LineDec(&l, fly.seq);
            LineDec(&l, t->id);
            LineEvent(&l, e->type, e->key, e->flags);
            send(t->conn, &l);
            fly.waiting = 1;
            fly.deadline = nowMs() + 1000;
            return;
        }
        if (focus >= 0 && conns[focus].w.handle >= 0) {
            WireLine l;
            LineStart(&l, "k");
            LineEvent(&l, e->type, e->key, e->flags);
            send(focus, &l);
            logEv("deliver", e);
        } else {
            logEv("no focus, dropped", e);
        }
        pop();
    }
}

static void handle(int c, char *line)
{
    char *f[WireMaxFields];
    int n = Split(line, f);
    long long a, b, d, g;
    unsigned long long mask;
    if (n < 2)
        return;
    if (n == 2 && !strcmp(f[1], "F")) {
        focus = c;
    } else if (n == 7 && !strcmp(f[1], "T") && ParseDec(f[2], &a) &&
               ParseDec(f[3], &b) && ParseDec(f[4], &d) &&
               ParseDec(f[5], &g) && ParseHexNum(f[6], &mask)) {
        addTap(c, a, (int)b, (int)d, (int)g, mask);
    } else if (n == 4 && !strcmp(f[1], "X") && ParseDec(f[2], &a) &&
               ParseDec(f[3], &b)) {
        for (int i = 0; i < chainLen; i++)
            if (chain[i].conn == c && chain[i].id == a)
                chain[i].enabled = b != 0;
    } else if (n == 3 && !strcmp(f[1], "U") && ParseDec(f[2], &a)) {
        for (int i = 0; i < chainLen; i++)
            if (chain[i].conn == c && chain[i].id == a)
                removeTap(i--);
    } else if (n == 6 && !strcmp(f[1], "I") && ParseDec(f[2], &a) &&
               a >= 0 && a <= 2 && qLen < MaxQueue) {
        Ev e = { (int)a, 0, 0, 0 };
        if (ParseEvent(f + 3, &e.type, &e.key, &e.flags))
            queue[qLen++] = e;
    } else if ((n == 4 || n == 7) && !strcmp(f[1], "W") &&
               ParseDec(f[2], &a) && fly.busy && fly.waiting &&
               a == fly.seq && chain[fly.next].conn == c) {
        fly.waiting = 0;
        if (n == 4 && !strcmp(f[3], "drop")) {
            printf("router: tap %lld dropped event\n", chain[fly.next].id);
            logEv("dropped", &queue[0]);
            pop();
            return;
        }
        Ev *e = &queue[0];
        if (n == 7 && !strcmp(f[3], "pass") &&
            ParseEvent(f + 4, &e->type, &e->key, &e->flags)) {
            printf("router: tap %lld passed t=%u k=%02x\n",
                   chain[fly.next].id, e->type, e->key);
            fflush(stdout);
        }
        fly.next++;
    }
}

int main(void)
{
    int l = HostListen("events");
    if (l < 0) {
        perror("listen");
        return 1;
    }
    for (int i = 0; i < MaxConns; i++)
        conns[i].w.handle = -1;
    printf("router: ready\n");
    fflush(stdout);
    for (;;) {
        int hs[MaxConns + 1], idx[MaxConns + 1], n = 0;
        hs[n] = l;
        idx[n++] = -1;
        for (int i = 0; i < MaxConns; i++)
            if (conns[i].w.handle >= 0) {
                hs[n] = conns[i].w.handle;
                idx[n++] = i;
            }
        int wait = 200;
        if (fly.waiting) {
            long left = fly.deadline - nowMs();
            wait = left < 0 ? 0 : (int)left;
        }
        int r = HIPortWait(hs, n, wait);
        if (r == 0) {
            int peer, c = HostAccept(l, &peer);
            for (int i = 0; c >= 0 && i < MaxConns; i++)
                if (conns[i].w.handle < 0) {
                    WireOpen(&conns[i].w, c);
                    conns[i].pid = peer;
                    c = -1;
                }
            if (c >= 0)
                HIPortClose(c);
        } else if (r > 0) {
            int c = idx[r];
            char line[WireMaxLine];
            if (!WireFill(&conns[c].w)) {
                WireClose(&conns[c].w);
                for (int i = 0; i < chainLen; i++)
                    if (chain[i].conn == c && !(fly.waiting && i == fly.next))
                        removeTap(i--);
                if (focus == c)
                    focus = -1;
            }
            while (conns[c].w.handle >= 0 && WireTake(&conns[c].w, line) > 0)
                handle(c, line);
        }
        if (fly.waiting && (nowMs() >= fly.deadline ||
                            conns[chain[fly.next].conn].w.handle < 0)) {
            RTap *t = &chain[fly.next];
            t->enabled = 0;
            WireLine z;
            LineStart(&z, "Z");
            LineDec(&z, t->id);
            LineDec(&z, kCGEventTapDisabledByTimeout);
            send(t->conn, &z);
            printf("router: tap %lld timed out, disabled\n", t->id);
            fly.waiting = 0;
            fly.next++;
        }
        advance();
    }
}
