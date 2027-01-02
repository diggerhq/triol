/* Tirol N08: process and IPC in Foundation.
 *
 * Plain C11 + POSIX threads, original code (Apache-2.0). This is the engine under
 * NSTask (Swift: Process), NSPipe/NSFileHandle (the pipe subset), NSXPCConnection with
 * NSXPCInterface and secure coding, and NSDistributedNotificationCenter over distnoted.
 * The Objective-C surface is a thin later layer over N02/N03, like N03's trl.h: a
 * method that raises on macOS returns a tfi_status here and the ObjC layer raises the
 * named exception with tfi_last_reason().
 *
 * Three lower layers are reached through hook tables so this subtree builds before
 * they land (see README "Stubs"):
 *   - K11 kernel/spawn   -> tfi_spawn_ops   (posix_spawn with file actions, wait, kill)
 *   - L14 runtime/xpc    -> tfi_xpc_ops     (a byte channel per connection, listeners)
 *   - N03 run loop       -> tfi_main_ops    (perform on the main run loop)
 *
 * Thread safety: every function may be called from any thread unless noted.
 */
#ifndef TIROL_TFI_H
#define TIROL_TFI_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <sys/types.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ---- status and exceptions ---------------------------------------------- */

typedef enum tfi_status {
    TFI_OK = 0,
    TFI_EXC_INVALID_ARGUMENT,   /* NSInvalidArgumentException */
    TFI_EXC_FILE_HANDLE_OP,     /* NSFileHandleOperationException */
    TFI_EXC_INCONSISTENT_ARCHIVE, /* NSInvalidUnarchiveOperationException (secure coding) */
    TFI_ERROR,                  /* an NSError, see tfi_last_error() */
} tfi_status;

/* Reason text of the last non-OK status on this thread ("task already launched"). */
const char *tfi_last_reason(void);
/* Exception name for a status ("NSInvalidArgumentException"), NULL for OK/ERROR. */
const char *tfi_exception_name(tfi_status s);

typedef struct tfi_error {
    const char *domain;   /* "NSCocoaErrorDomain" or "NSPOSIXErrorDomain" */
    long code;
} tfi_error;
/* The NSError of the last TFI_ERROR on this thread. */
tfi_error tfi_last_error(void);

#define TFI_COCOA_DOMAIN "NSCocoaErrorDomain"
#define TFI_POSIX_DOMAIN "NSPOSIXErrorDomain"
enum {
    TFI_FILE_NO_SUCH_FILE = 4,             /* NSFileNoSuchFileError */
    TFI_FILE_READ_UNKNOWN = 256,           /* NSFileReadUnknownError */
    TFI_FILE_READ_NO_PERMISSION = 257,     /* NSFileReadNoPermissionError */
    TFI_CODER_READ_CORRUPT = 4864,         /* NSCoderReadCorruptError */
    TFI_XPC_INTERRUPTED = 4097,            /* NSXPCConnectionInterrupted */
    TFI_XPC_INVALID = 4099,                /* NSXPCConnectionInvalid */
    TFI_XPC_REPLY_INVALID = 4101,          /* NSXPCConnectionReplyInvalid */
};

/* Entry points outside this slice: writes `T0 UNSUPPORTED 0 ipc_<what>` on stderr
 * and aborts. 0 stands for the launch number, which only the kernel knows. */
_Noreturn void tfi_unsupported(const char *what);

/* ---- hooks onto lower layers -------------------------------------------- */

/* K11. One call is posix_spawn with file actions: child_fds[i] (i = 0, 1, 2) is
 * dup2'd onto fd i in the child, -1 leaves fd i inherited. Every other descriptor is
 * closed in the child (POSIX_SPAWN_CLOEXEC_DEFAULT, as NSTask uses). cwd NULL keeps
 * the parent's directory. Returns 0 or a positive errno (ENOENT, EACCES, ...). */
typedef struct tfi_spawn_ops {
    int (*spawn)(pid_t *pid, const char *path, char *const argv[], char *const envp[],
                 const char *cwd, const int child_fds[3]);
    /* Blocks until pid ends. Returns 0 and a wait(2) status, or a positive errno. */
    int (*wait)(pid_t pid, int *status);
    int (*kill)(pid_t pid, int sig);   /* 0 or positive errno */
} tfi_spawn_ops;
void tfi_set_spawn_ops(const tfi_spawn_ops *ops);

/* N03. Run fn(ctx) on the main thread's run loop in the common modes, in order.
 * Distributed notifications are delivered through it. */
typedef struct tfi_main_ops {
    void (*perform_main)(void (*fn)(void *), void *ctx);
} tfi_main_ops;
void tfi_set_main_ops(const tfi_main_ops *ops);

/* L14. A channel carries whole messages both ways, in order, and is what one
 * xpc_connection_t is. recv(ctx, NULL, 0) means the peer is gone (XPC_ERROR_
 * CONNECTION_INVALID or _INTERRUPTED); no recv follows it. recv calls for one channel
 * are serial, never concurrent, like an XPC connection's target queue. */
typedef void (*tfi_recv_fn)(void *ctx, const uint8_t *bytes, size_t len);
typedef void (*tfi_accept_fn)(void *lctx, void *channel);
typedef struct tfi_xpc_ops {
    /* xpc_connection_create_mach_service + resume. NULL with *err set to
     * TFI_XPC_INVALID when the service is not declared or not running. */
    void *(*connect)(const char *service, tfi_recv_fn recv, void *ctx, long *err);
    /* A listener. accept gets a channel with no receiver yet; call bind or close. */
    int (*listen)(const char *service, tfi_accept_fn accept, void *lctx);
    void (*unlisten)(const char *service);
    void (*bind)(void *channel, tfi_recv_fn recv, void *ctx);
    int (*send)(void *channel, const uint8_t *bytes, size_t len);  /* 0 or errno */
    void (*close)(void *channel);   /* xpc_connection_cancel; no recv after it returns */
} tfi_xpc_ops;
void tfi_set_xpc_ops(const tfi_xpc_ops *ops);

/* ---- data ----------------------------------------------------------------- */

typedef struct tfi_data {
    uint8_t *bytes;   /* malloc'd, NUL-terminated for convenience, may be NULL if len 0 */
    size_t len;
} tfi_data;
void tfi_data_free(tfi_data *d);

/* ---- NSFileHandle (the subset pipes and tasks need) ----------------------- */

typedef struct tfi_fh tfi_fh;
/* initWithFileDescriptor:closeOnDealloc: */
tfi_fh *tfi_fh_create(int fd, bool close_on_dealloc);
tfi_fh *tfi_fh_null_device(void);          /* +fileHandleWithNullDevice */
tfi_fh *tfi_fh_retain(tfi_fh *h);
void tfi_fh_release(tfi_fh *h);
int tfi_fh_fd(const tfi_fh *h);            /* -fileDescriptor; -1 once closed */
/* -readDataToEndOfFile */
tfi_status tfi_fh_read_to_end(tfi_fh *h, tfi_data *out);
/* -availableData: blocks until some bytes or EOF (empty data). */
tfi_status tfi_fh_available(tfi_fh *h, tfi_data *out);
/* -writeData: all bytes, EPIPE and EBADF raise NSFileHandleOperationException. */
tfi_status tfi_fh_write(tfi_fh *h, const void *bytes, size_t len);
/* -closeFile. Reading or writing after it raises. */
void tfi_fh_close(tfi_fh *h);

/* ---- NSPipe --------------------------------------------------------------- */

typedef struct tfi_pipe tfi_pipe;
tfi_pipe *tfi_pipe_create(void);          /* +pipe; NULL if out of descriptors */
tfi_pipe *tfi_pipe_retain(tfi_pipe *p);
void tfi_pipe_release(tfi_pipe *p);
tfi_fh *tfi_pipe_reader(tfi_pipe *p);     /* fileHandleForReading, not retained */
tfi_fh *tfi_pipe_writer(tfi_pipe *p);     /* fileHandleForWriting, not retained */

/* ---- NSTask / Process ----------------------------------------------------- */

typedef struct tfi_task tfi_task;
enum { TFI_TERM_EXIT = 1, TFI_TERM_UNCAUGHT_SIGNAL = 2 };  /* NSTaskTerminationReason */

tfi_task *tfi_task_create(void);
tfi_task *tfi_task_retain(tfi_task *t);
void tfi_task_release(tfi_task *t);

/* Setters raise NSInvalidArgumentException "task already launched" after launch. */
tfi_status tfi_task_set_path(tfi_task *t, const char *path);            /* launchPath / executableURL */
tfi_status tfi_task_set_arguments(tfi_task *t, const char *const *argv, size_t n);
/* environment; NULL keeps the parent's. Entries are "KEY=VALUE". */
tfi_status tfi_task_set_environment(tfi_task *t, const char *const *envp, size_t n);
tfi_status tfi_task_set_cwd(tfi_task *t, const char *dir);             /* currentDirectoryPath */
/* standardInput/Output/Error: exactly one of pipe and fh, or both NULL to inherit. */
tfi_status tfi_task_set_stdio(tfi_task *t, int which, tfi_pipe *pipe, tfi_fh *fh);

/* Called once on a private thread when the child has been reaped, before
 * tfi_task_wait returns. terminationHandler. */
typedef void (*tfi_task_handler)(tfi_task *t, void *ctx);
void tfi_task_set_termination_handler(tfi_task *t, tfi_task_handler fn, void *ctx);

/* -launchAndReturnError: (Swift run()). TFI_ERROR with an NSCocoaErrorDomain file
 * error when the executable cannot be spawned; INVALID_ARGUMENT when launched twice
 * or no path was set. -launch is the same but the ObjC layer raises
 * NSInvalidArgumentException "launch path not accessible" on TFI_ERROR. */
tfi_status tfi_task_launch(tfi_task *t);
void tfi_task_wait(tfi_task *t);                 /* -waitUntilExit */
bool tfi_task_is_running(tfi_task *t);
pid_t tfi_task_pid(tfi_task *t);                 /* 0 before launch */
/* -terminationStatus / -terminationReason: INVALID_ARGUMENT "task not launched" or
 * "task still running". For a signal, status is the signal number. */
tfi_status tfi_task_status(tfi_task *t, int *status, int *reason);
tfi_status tfi_task_terminate(tfi_task *t);      /* SIGTERM */
tfi_status tfi_task_interrupt(tfi_task *t);      /* SIGINT */
bool tfi_task_suspend(tfi_task *t);              /* SIGSTOP on the first of nested calls */
bool tfi_task_resume(tfi_task *t);               /* SIGCONT when the count drops to 0 */

/* ---- values carried by NSXPCConnection and distnoted ---------------------- */

typedef enum tfi_kind {
    TFI_V_NIL = 0,
    TFI_V_BOOL, TFI_V_INT, TFI_V_DOUBLE,   /* scalar method arguments, never class-checked */
    TFI_V_STRING,       /* NSString */
    TFI_V_DATA,         /* NSData */
    TFI_V_NUMBER_INT,   /* NSNumber */
    TFI_V_NUMBER_DOUBLE,/* NSNumber */
    TFI_V_DATE,         /* NSDate, seconds since 2001 */
    TFI_V_NULL,         /* NSNull */
    TFI_V_ARRAY,        /* NSArray */
    TFI_V_DICT,         /* NSDictionary */
    TFI_V_OBJECT,       /* any other NSSecureCoding class: class name + keyed fields */
} tfi_kind;

typedef struct tfi_val tfi_val;
struct tfi_val {
    tfi_kind kind;
    union {
        bool b;
        int64_t i;
        double d;
        struct { char *s; size_t n; } str;            /* STRING (UTF-8), DATA */
        struct { tfi_val **items; size_t n; } arr;     /* ARRAY; DICT: key,value,key,value */
        struct { char *cls; char **keys; tfi_val **vals; size_t n; } obj;
    } u;
};

tfi_val *tfi_nil(void);
tfi_val *tfi_bool(bool b);
tfi_val *tfi_int(int64_t i);
tfi_val *tfi_double(double d);
tfi_val *tfi_string(const char *s);
tfi_val *tfi_data_val(const void *bytes, size_t n);
tfi_val *tfi_number_int(int64_t i);
tfi_val *tfi_number_double(double d);
tfi_val *tfi_date(double since_2001);
tfi_val *tfi_null(void);
tfi_val *tfi_array(size_t n, tfi_val *const *items);          /* takes ownership */
tfi_val *tfi_dict(size_t n, tfi_val *const *keys, tfi_val *const *vals); /* takes ownership */
tfi_val *tfi_object(const char *cls, size_t n, const char *const *keys, tfi_val *const *vals);
tfi_val *tfi_val_copy(const tfi_val *v);
void tfi_val_free(tfi_val *v);
bool tfi_val_equal(const tfi_val *a, const tfi_val *b);
/* The class a value decodes as ("NSString", "NSArray", a custom name), NULL for nil
 * and scalars. */
const char *tfi_val_class(const tfi_val *v);
/* Stable text form for logs and tests: "@\"hi\"", "[1, 2]", "<Widget name=@\"a\">". */
char *tfi_val_describe(const tfi_val *v);
/* A property list: string, data, number, date, and arrays/dicts of them with string keys. */
bool tfi_val_is_plist(const tfi_val *v);

/* Wire v0 (see README): encode appends to a growing buffer; decode is bounded by
 * len, depth TFI_MAX_DEPTH and returns NULL on malformed input. */
#define TFI_MAX_DEPTH 32
#define TFI_MAX_MESSAGE (1u << 20)
bool tfi_val_encode(const tfi_val *v, tfi_data *buf);
tfi_val *tfi_val_decode(const uint8_t *bytes, size_t len, size_t *used);

/* ---- secure coding -------------------------------------------------------- */

/* A set of class names (decodeObjectOfClasses:forKey:). */
#define TFI_MAX_CLASSES 16
typedef struct tfi_classes {
    size_t n;
    const char *names[TFI_MAX_CLASSES];
} tfi_classes;
tfi_classes tfi_classes_of(const char *first, ...);   /* NULL-terminated */
bool tfi_classes_has(const tfi_classes *c, const char *name);

/* A custom class for TFI_V_OBJECT values, the runtime's view of +supportsSecureCoding
 * and of the keys its -initWithCoder: decodes with decodeObjectOfClass(es):forKey:. */
#define TFI_MAX_FIELDS 8
typedef struct tfi_class_desc {
    const char *name;
    const char *superclass;          /* NULL for a root; a set naming it admits this class */
    bool supports_secure_coding;
    size_t nfields;
    const char *field_keys[TFI_MAX_FIELDS];
    tfi_classes field_classes[TFI_MAX_FIELDS];
} tfi_class_desc;
/* Registers (or replaces) a class by name. The descriptor is copied. */
bool tfi_class_register(const tfi_class_desc *d);
void tfi_class_reset(void);

/* Check a decoded value against an allowed set as NSXPCDecoder does: the value's class
 * (or a registered superclass of it) must be in the set, a container's elements (and dictionary keys) are checked
 * against the same set, and a custom class must support secure coding and its
 * decoded fields must match the class's own field sets. On refusal returns false and
 * writes a reason like "value of class 'Secret' is not in the allowed set {NSString}". */
bool tfi_secure_check(const tfi_val *v, const tfi_classes *allowed, char *why, size_t whylen);

/* ---- NSXPCInterface ------------------------------------------------------- */

/* One argument slot in a method or a reply block: a scalar type or an object with
 * its declared class (the extended type encoding @"NSString"). */
typedef struct tfi_arg_decl {
    char type;             /* 'B' bool, 'q' int64, 'd' double, '@' object */
    const char *cls;       /* declared class for '@' */
} tfi_arg_decl;

#define TFI_MAX_ARGS 8
typedef struct tfi_interface tfi_interface;
/* +interfaceWithProtocol:. The protocol is declared method by method. */
tfi_interface *tfi_interface_create(const char *protocol);
void tfi_interface_free(tfi_interface *i);
/* One method: selector, its arguments (without the reply block) and, if it has a reply
 * block, the block's arguments (has_reply true, nreply may be 0). */
bool tfi_interface_add_method(tfi_interface *i, const char *sel, size_t nargs,
                              const tfi_arg_decl *args, bool has_reply, size_t nreply,
                              const tfi_arg_decl *reply);
/* -setClasses:forSelector:argumentIndex:ofReply:. INVALID_ARGUMENT for an unknown
 * selector, a bad index or a non-object slot. */
tfi_status tfi_interface_set_classes(tfi_interface *i, const char *sel, size_t index,
                                     bool of_reply, const tfi_classes *classes);
/* -classesForSelector:argumentIndex:ofReply: */
tfi_status tfi_interface_classes(const tfi_interface *i, const char *sel, size_t index,
                                 bool of_reply, tfi_classes *out);
const char *tfi_interface_protocol(const tfi_interface *i);

/* ---- NSXPCConnection ------------------------------------------------------ */

typedef struct tfi_conn tfi_conn;
typedef struct tfi_listener tfi_listener;

/* The exported object: one function per selector. args holds nargs values in
 * declaration order (scalars as TFI_V_BOOL/INT/DOUBLE); the callee must call reply
 * exactly once if the method has a reply block, with the reply arguments. The values
 * belong to the caller of impl. */
typedef struct tfi_reply tfi_reply;
typedef void (*tfi_method_impl)(void *self, const char *sel, tfi_val *const *args,
                                size_t nargs, tfi_reply *reply);
/* Send the reply block's arguments back; ownership of vals passes in. Returns false
 * if it was already called. */
bool tfi_reply_send(tfi_reply *r, size_t n, tfi_val *const *vals);

/* -initWithMachServiceName:options: / -initWithServiceName: */
tfi_conn *tfi_conn_create(const char *service);
tfi_conn *tfi_conn_retain(tfi_conn *c);
void tfi_conn_release(tfi_conn *c);
void tfi_conn_set_remote_interface(tfi_conn *c, tfi_interface *i);      /* not owned */
void tfi_conn_set_exported(tfi_conn *c, tfi_interface *i, void *self, tfi_method_impl impl);
/* interruptionHandler / invalidationHandler, called on the connection's queue. */
void tfi_conn_set_handlers(tfi_conn *c, void (*interrupted)(void *), void (*invalidated)(void *), void *ctx);
void tfi_conn_resume(tfi_conn *c);
void tfi_conn_invalidate(tfi_conn *c);
bool tfi_conn_is_valid(tfi_conn *c);

/* A reply block and an error handler from remoteObjectProxyWithErrorHandler:. Exactly
 * one of them runs for a call that has a reply block, on the connection's queue:
 * reply with the decoded values (owned by the caller of the block), or err with
 * NSCocoaErrorDomain 4101 when the reply fails secure decoding, 4099/4097 when the
 * connection goes away. For a method with no reply block only err can run. */
typedef void (*tfi_reply_fn)(void *ctx, tfi_val *const *vals, size_t n);
typedef void (*tfi_err_fn)(void *ctx, tfi_error e);
/* Send a message through the proxy. INVALID_ARGUMENT when there is no remote interface,
 * the selector is not in it, or the argument count or scalar types do not match. The
 * sender does not class-check object arguments: the receiver does, and drops a
 * message that fails (see tfi_xpc_dropped); its reply then never comes and the call
 * ends with the error handler when the connection is interrupted or invalidated.
 * Values are copied. sync = synchronousRemoteObjectProxy...: the block or the error
 * handler has run when this returns (never call it from this connection's own
 * handlers). On an invalidated connection err runs at once with 4099. */
tfi_status tfi_conn_call(tfi_conn *c, const char *sel, size_t nargs, tfi_val *const *args,
                         tfi_reply_fn reply, tfi_err_fn err, void *ctx, bool sync);

/* NSXPCListener for a named service. accept is -listener:shouldAcceptNewConnection:;
 * it configures the new connection (exported interface and object) and returns true
 * to resume it, false to invalidate it. */
typedef bool (*tfi_accept_conn_fn)(void *ctx, tfi_conn *newc);
tfi_listener *tfi_listener_create(const char *service, tfi_accept_conn_fn accept, void *ctx);
void tfi_listener_resume(tfi_listener *l);
void tfi_listener_invalidate(tfi_listener *l);   /* frees l */

/* Diagnostics: messages dropped by this process because they failed decoding (the
 * "Exception caught during decoding of received selector" console line on macOS). */
unsigned long tfi_xpc_dropped(void);
/* The last such reason, copied into buf. */
void tfi_xpc_last_drop(char *buf, size_t len);

/* ---- NSDistributedNotificationCenter ------------------------------------- */

/* NSNotificationSuspensionBehavior */
enum {
    TFI_SUSPEND_DROP = 1,
    TFI_SUSPEND_COALESCE = 2,
    TFI_SUSPEND_HOLD = 3,
    TFI_SUSPEND_DELIVER_IMMEDIATELY = 4,
};
#define TFI_DISTNOTED_SERVICE "com.apple.distributed_notifications@1v3"

typedef struct tfi_dnc tfi_dnc;
typedef struct tfi_dnote {
    const char *name;
    const char *object;        /* NSString or NULL */
    const tfi_val *user_info;  /* NSDictionary or NULL */
} tfi_dnote;
typedef void (*tfi_dnote_fn)(void *ctx, const tfi_dnote *n);

/* +defaultCenter: connects to distnoted on first use. NULL if it cannot. */
tfi_dnc *tfi_dnc_default(void);
/* Closes the default center (tests). */
void tfi_dnc_reset(void);
/* A center on its own distnoted connection, as another process would have (tests and
 * the guest probe's second process). Close with tfi_dnc_close. */
tfi_dnc *tfi_dnc_open(void);
void tfi_dnc_close(tfi_dnc *c);
/* -addObserver:selector:name:object:suspensionBehavior:. name/object NULL match any.
 * Returns a token for remove, 0 on failure. Delivered on the main run loop. */
unsigned long tfi_dnc_add_observer(tfi_dnc *c, const char *name, const char *object,
                                   int suspension, tfi_dnote_fn fn, void *ctx);
void tfi_dnc_remove_observer(tfi_dnc *c, unsigned long token);
/* -postNotificationName:object:userInfo:deliverImmediately:. INVALID_ARGUMENT when
 * name is NULL or user_info is not a property-list dictionary. Copies user_info. */
tfi_status tfi_dnc_post(tfi_dnc *c, const char *name, const char *object,
                        const tfi_val *user_info, bool deliver_immediately);
/* -setSuspended: . Resuming delivers held and coalesced notifications in order. */
void tfi_dnc_set_suspended(tfi_dnc *c, bool suspended);
/* Blocks until distnoted has answered every request sent so far (tests and the
 * ObjC layer's synchronous post path). */
void tfi_dnc_sync(tfi_dnc *c);

/* distnoted itself (the daemon side): routes posts to registered clients. Runs on
 * the xpc_ops listener for TFI_DISTNOTED_SERVICE. */
bool tfi_distnoted_start(void);
void tfi_distnoted_stop(void);

/* ---- outside this slice (each traps) ------------------------------------- */
void tfi_task_set_qos(tfi_task *t, int qos);                  /* qualityOfService */
void tfi_task_set_pty(tfi_task *t);                           /* pseudo-terminal stdio */
void tfi_fh_read_in_background(tfi_fh *h);                    /* readInBackgroundAndNotify */
void tfi_conn_set_endpoint(tfi_conn *c, void *endpoint);      /* NSXPCListenerEndpoint */
void tfi_conn_set_code_signing_requirement(tfi_conn *c, const char *req);
void tfi_dnc_post_to_sandboxed(tfi_dnc *c);                   /* sandbox-limited delivery */

#ifdef __cplusplus
}
#endif
#endif
