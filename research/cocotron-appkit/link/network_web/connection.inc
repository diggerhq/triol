// SPDX-License-Identifier: Apache-2.0
// Included in network.m for private endpoint, parameter and path storage.
#include "connection.h"
#include <arpa/inet.h>
#include <errno.h>
#include <pthread.h>
#include <unistd.h>

id nw_endpoint_create_host_with_numeric_port(const char *name, uint16_t port) {
    char decimal[6], *p = decimal + sizeof(decimal);
    *--p = 0;
    do { *--p = '0' + port % 10; port /= 10; } while (port);
    return nw_endpoint_create_host(name, p);
}

uint16_t nw_endpoint_get_port(id object) {
    if (!ownsHandle(object, [TirolEndpoint class])) return 0;
    TirolEndpoint *e = object;
    if (!e->service) {
        const struct sockaddr *a = nw_endpoint_get_address(e);
        if (a->sa_family == AF_INET) return ntohs(((const struct sockaddr_in *)a)->sin_port);
        if (a->sa_family == AF_INET6) return ntohs(((const struct sockaddr_in6 *)a)->sin6_port);
        return 0;
    }
    unsigned value = 0;
    for (const char *p = e->service; *p; ++p) {
        if (*p < '0' || *p > '9') return 0;
        value = value * 10 + (*p - '0');
        if (value > UINT16_MAX) return 0;
    }
    return value;
}

@interface TirolReport : TirolProviderObject {
@public
    TirolEndpoint *proxy;
}
@end
@implementation TirolReport
- (void)dealloc { [proxy release]; [super dealloc]; }
@end

id tirol_nw_establishment_report_create(id proxy) {
    if (proxy && !ownsHandle(proxy, [TirolEndpoint class])) return nil;
    TirolReport *report = [TirolReport new];
    if (report) report->proxy = [proxy retain];
    return report;
}

id nw_establishment_report_copy_proxy_endpoint(id report) {
    if (!ownsHandle(report, [TirolReport class])) return nil;
    return [((TirolReport *)report)->proxy retain];
}

id NW_CONNECTION_DEFAULT_MESSAGE_CONTEXT;
@interface TirolMessageContext : NSObject
@end
@implementation TirolMessageContext
+ (void)load { NW_CONNECTION_DEFAULT_MESSAGE_CONTEXT = [self new]; }
@end

@interface TirolSocketError : NSObject {
@public
    int code;
}
@end
@implementation TirolSocketError
@end
static id socketError(int code) {
    if (!code) return nil;
    TirolSocketError *error = [TirolSocketError new];
    if (error) error->code = code;
    return error;
}

// Each direction is FIFO and independent of the other. Blocking socket
// calls run off the callback queue. Cancellation shuts down both lanes.
// Delay close until all active syscalls have returned to prevent fd reuse.
enum { Preparing = 2, Ready, Failed, Cancelled };
@interface TirolConnection : TirolProviderObject {
@public
    TirolPath *path;
    dispatch_queue_t queue, writer, reader;
    NWState handler;
    pthread_mutex_t lock;
    unsigned state, active;
    bool initialized;
    int fd;
}
@end
@implementation TirolConnection
- (void)dealloc {
    if (fd >= 0) close(fd);
    if (handler) Block_release(handler);
    if (writer) dispatch_release(writer);
    if (reader) dispatch_release(reader);
    if (queue) dispatch_release(queue);
    if (initialized) pthread_mutex_destroy(&lock);
    [path release];
    [super dealloc];
}
@end

id nw_connection_create(id endpoint, id parameters) {
    if (!ownsHandle(endpoint, [TirolEndpoint class]) ||
        !ownsHandle(parameters, [TirolParameters class])) return nil;
    TirolConnection *c = [TirolConnection new];
    if (!c) return nil;
    c->fd = -1;
    if (pthread_mutex_init(&c->lock, NULL)) { [c release]; return nil; }
    c->initialized = true;
    c->path = nw_path_create_evaluator_for_endpoint(endpoint, parameters);
    c->reader = dispatch_queue_create("tirol.tcp.read", NULL);
    c->writer = dispatch_queue_create("tirol.tcp.write", NULL);
    if (c->path && c->reader && c->writer) return c;
    [c release];
    return nil;
}

// Configure before start. The selected callback queue must be serial.
void nw_connection_set_queue(id connection, dispatch_queue_t queue) {
    if (!ownsHandle(connection, [TirolConnection class]) || !queue) return;
    TirolConnection *c = connection;
    if (c->state) return;
    dispatch_retain(queue);
    if (c->queue) dispatch_release(c->queue);
    c->queue = queue;
}

void nw_connection_set_state_changed_handler(id connection, NWState handler) {
    if (!ownsHandle(connection, [TirolConnection class])) return;
    TirolConnection *c = connection;
    if (c->state) return;
    NWState old = c->handler;
    c->handler = handler ? Block_copy(handler) : NULL;
    if (old) Block_release(old);
}

struct Transition {
    TirolConnection *connection;
    NWState handler;
    unsigned state;
    int error;
};

static void notifyState(void *opaque) {
    struct Transition *t = opaque;
    id error = socketError(t->error);
    t->handler(t->state, error);
    [error release];
    Block_release(t->handler);
    [t->connection release];
    free(t);
}

// Serialize notification submission with state changes. Terminal
// transitions transfer ownership of the block to the final notification.
static void transition(TirolConnection *c, unsigned state, int error) {
    c->state = state;
    if (!c->handler || !c->queue) return;
    struct Transition *t = malloc(sizeof(*t));
    if (!t) return;
    *t = (struct Transition){ [c retain], c->handler, state, error };
    if (state == Failed || state == Cancelled) c->handler = NULL;
    else t->handler = Block_copy(c->handler);
    dispatch_async_f(c->queue, t, notifyState);
}

// This provider supports explicit numeric loopback TCP only. Do not
// resolve other destinations, flatten protected routes or infer QUIC.
static int connectLoopback(TirolPath *path, int *out) {
    if (path->privacy != 0) return EACCES;
    const char *host = nw_endpoint_get_hostname(path->endpoint);
    uint16_t port = nw_endpoint_get_port(path->endpoint);
    if (!port || !host) return EINVAL;
    struct sockaddr_storage storage = {0};
    struct sockaddr_in *v4 = (void *)&storage;
    struct sockaddr_in6 *v6 = (void *)&storage;
    socklen_t length;
    if (inet_pton(AF_INET, host, &v4->sin_addr) == 1 && ntohl(v4->sin_addr.s_addr) == INADDR_LOOPBACK) {
        v4->sin_family = AF_INET;
        v4->sin_port = htons(port);
        length = sizeof(*v4);
    } else if (inet_pton(AF_INET6, host, &v6->sin6_addr) == 1 && IN6_IS_ADDR_LOOPBACK(&v6->sin6_addr)) {
        v6->sin6_family = AF_INET6;
        v6->sin6_port = htons(port);
        length = sizeof(*v6);
    } else return EACCES;
#ifdef __APPLE__
    storage.ss_len = length;
#endif
    int fd = socket(storage.ss_family, SOCK_STREAM, 0);
    if (fd < 0) return errno;
    *out = fd;
#ifdef SO_NOSIGPIPE
    int yes = 1;
    if (setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &yes, sizeof yes)) return errno;
#endif
    return connect(fd, (struct sockaddr *)&storage, length) ? errno : 0;
}

static void beginConnection(void *opaque) {
    TirolConnection *c = opaque;
    int fd = -1;
    pthread_mutex_lock(&c->lock);
    bool preparing = c->state == Preparing;
    pthread_mutex_unlock(&c->lock);
    int error = preparing ? connectLoopback(c->path, &fd) : ECANCELED;
    pthread_mutex_lock(&c->lock);
    if (c->state == Preparing) {
        if (!error) { c->fd = fd; fd = -1; }
        transition(c, error ? Failed : Ready, error);
    }
    pthread_mutex_unlock(&c->lock);
    if (fd >= 0) close(fd);
    [c release];
}

void nw_connection_start(id connection) {
    if (!ownsHandle(connection, [TirolConnection class])) return;
    TirolConnection *c = connection;
    pthread_mutex_lock(&c->lock);
    if (c->queue && !c->state) {
        transition(c, Preparing, 0);
        dispatch_async_f(dispatch_get_global_queue(DISPATCH_QUEUE_PRIORITY_DEFAULT, 0),
                         [c retain], beginConnection);
    }
    pthread_mutex_unlock(&c->lock);
}

// Called with lock held after shutdown or a completed socket operation.
static void closeIfIdle(TirolConnection *c) {
    if (c->state == Cancelled && !c->active && c->fd >= 0) {
        close(c->fd);
        c->fd = -1;
    }
}

void nw_connection_cancel(id connection) {
    if (!ownsHandle(connection, [TirolConnection class])) return;
    TirolConnection *c = connection;
    pthread_mutex_lock(&c->lock);
    if (c->state != Cancelled && c->state != Failed) {
        if (c->fd >= 0) shutdown(c->fd, SHUT_RDWR);
        transition(c, Cancelled, 0);
        closeIfIdle(c);
    }
    pthread_mutex_unlock(&c->lock);
}

struct Operation {
    TirolConnection *connection;
    NWSent sent;
    NWReceived received;
    dispatch_data_t data;
    uint32_t minimum, maximum;
    bool eof;
    int error;
};

static int writeContent(int fd, dispatch_data_t data) {
    if (!data) return 0;
    const void *bytes;
    size_t size;
    dispatch_data_t mapping = dispatch_data_create_map(data, &bytes, &size);
    if (!mapping) return ENOMEM;
    int error = 0;
    while (size) {
#ifdef MSG_NOSIGNAL
        int flags = MSG_NOSIGNAL;
#else
        int flags = 0;
#endif
        ssize_t n = send(fd, bytes, size, flags);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) { error = n ? errno : EPIPE; break; }
        size -= n;
        bytes = (const char *)bytes + n;
    }
    dispatch_release(mapping);
    return error;
}

static int readContent(int fd, struct Operation *op) {
    if (!op->maximum || op->minimum > op->maximum) return EINVAL;
    if (op->minimum > 1024 * 1024) return EMSGSIZE;
    size_t size = op->minimum > 65536 ? op->minimum : 65536;
    if (size > op->maximum) size = op->maximum;
    char *bytes = malloc(size);
    if (!bytes) return ENOMEM;
    size_t used = 0;
    int error = 0;
    do {
        ssize_t n = recv(fd, bytes + used, size - used, 0);
        if (n < 0 && errno == EINTR) continue;
        if (n < 0) { error = errno; break; }
        if (!n) { op->eof = true; break; }
        used += n;
    } while (!used || used < op->minimum);
    if (used) {
        op->data = dispatch_data_create(bytes, used, NULL, DISPATCH_DATA_DESTRUCTOR_DEFAULT);
        if (!op->data) error = ENOMEM;
    }
    free(bytes);
    return error;
}

static void complete(void *opaque) {
    struct Operation *op = opaque;
    id error = socketError(op->error);
    if (op->sent) op->sent(error);
    else op->received(op->data, NW_CONNECTION_DEFAULT_MESSAGE_CONTEXT, op->eof, error);
    [error release];
    if (op->sent) Block_release(op->sent);
    if (op->received) Block_release(op->received);
    if (op->data) dispatch_release(op->data);
    [op->connection release];
    free(op);
}

static void perform(void *opaque) {
    struct Operation *op = opaque;
    TirolConnection *c = op->connection;
    pthread_mutex_lock(&c->lock);
    int fd = c->fd;
    if (c->state != Ready) op->error = c->state == Cancelled ? ECANCELED : ENOTCONN;
    if (!op->error) {
        ++c->active;
        pthread_mutex_unlock(&c->lock);
        op->error = op->sent ? writeContent(fd, op->data) : readContent(fd, op);
        pthread_mutex_lock(&c->lock);
        --c->active;
        closeIfIdle(c);
    }
    if (c->state == Cancelled) { op->error = ECANCELED; op->eof = false; }
    pthread_mutex_unlock(&c->lock);
    // The callback may immediately release the last reference.
    dispatch_async_f(c->queue, op, complete);
}

void nw_connection_send(id connection, dispatch_data_t data, id context, bool completeMessage, NWSent sent) {
    if (!sent) return;
    if (!ownsHandle(connection, [TirolConnection class])) {
        id error = socketError(ENOTSUP);
        sent(error);
        [error release];
        return;
    }
    TirolConnection *c = connection;
    if (!c->queue) return;
    struct Operation *op = calloc(1, sizeof(*op));
    if (!op) return;
    op->connection = [c retain];
    op->sent = Block_copy(sent);
    if (context != NW_CONNECTION_DEFAULT_MESSAGE_CONTEXT) op->error = ENOTSUP;
    // A complete default message does not half-close a TCP stream.
    if (!data && !completeMessage) op->error = EINVAL;
    if (data) dispatch_retain(data);
    op->data = data;
    dispatch_async_f(c->writer, op, perform);
}

void nw_connection_receive(id connection, uint32_t minimum, uint32_t maximum, NWReceived received) {
    if (!received) return;
    if (!ownsHandle(connection, [TirolConnection class])) {
        id error = socketError(ENOTSUP);
        received(NULL, nil, false, error);
        [error release];
        return;
    }
    TirolConnection *c = connection;
    if (!c->queue) return;
    struct Operation *op = calloc(1, sizeof(*op));
    if (!op) return;
    op->connection = [c retain];
    op->received = Block_copy(received);
    op->minimum = minimum;
    op->maximum = maximum;
    dispatch_async_f(c->reader, op, perform);
}
