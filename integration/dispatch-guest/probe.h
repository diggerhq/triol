// Original declarations for object/link diagnostics only. Never run these objects.
// Public Darwin LP64 interfaces used by the four pinned test translation units.
#include <dispatch/dispatch.h>
typedef int dispatch_fd_t;
typedef int pid_t;
typedef long ssize_t;
typedef long long off_t;
typedef int mach_error_t;
typedef long CFIndex;
typedef const void *CFErrorRef;
char *strrchr(const char *, int);
unsigned sleep(unsigned);
int usleep(unsigned);
int *__error(void);
#define errno (*__error())
void __assert_rtn(const char *, const char *, int, const char *) __attribute__((noreturn));
#define assert(e) ((e) ? (void)0 : __assert_rtn(__func__, __FILE__, __LINE__, #e))
extern void *__stderrp;
#define stderr __stderrp
int fprintf(void *, const char *, ...);
int printf(const char *, ...);
void perror(const char *);
void exit(int) __attribute__((noreturn));
void free(void *);
int fcntl(int, int, ...);
#define EXIT_FAILURE 1
#define SEEK_SET 0
#define SEEK_END 2
#define F_SETFL 4
#define O_RDONLY 0
#define O_NONBLOCK 4

void dispatch_source_set_event_handler(dispatch_source_t, dispatch_block_t);
void dispatch_source_set_cancel_handler(dispatch_source_t, dispatch_block_t);
void dispatch_source_cancel(dispatch_source_t);
uintptr_t dispatch_source_get_handle(dispatch_source_t);
unsigned long dispatch_source_get_data(dispatch_source_t);
extern const struct dispatch_source_type_s _dispatch_source_type_read;
extern const struct dispatch_source_type_s _dispatch_source_type_mach_send;
extern const struct dispatch_source_type_s _dispatch_source_type_mach_recv;
#define DISPATCH_SOURCE_TYPE_READ (&_dispatch_source_type_read)
#define DISPATCH_SOURCE_TYPE_MACH_RECV (&_dispatch_source_type_mach_recv)
#define DISPATCH_SOURCE_TYPE_MACH_SEND (&_dispatch_source_type_mach_send)
#define DISPATCH_MACH_SEND_DEAD 1

typedef unsigned mach_port_t;
typedef int kern_return_t, mach_msg_return_t, boolean_t;
typedef struct {
    unsigned msgh_bits, msgh_size;
    mach_port_t msgh_remote_port, msgh_local_port, msgh_voucher_port;
    int msgh_id;
} mach_msg_header_t;
typedef struct { mach_msg_header_t header; } mach_msg_empty_send_t;
typedef struct { mach_msg_header_t header; unsigned trailer[2]; } mach_msg_empty_rcv_t;
#define MACH_MSGH_BITS_REMOTE(bits) (bits)
#define MACH_MSG_TYPE_COPY_SEND 19
#define MACH_MSG_TYPE_MAKE_SEND 20
#define MACH_PORT_RIGHT_SEND 0
#define MACH_PORT_RIGHT_RECEIVE 1
#define KERN_SUCCESS 0
#define MACH_RCV_TOO_LARGE 0x10004004
extern mach_port_t mach_task_self_;
#define mach_task_self() mach_task_self_
mach_port_t pthread_mach_thread_np(void *);
void *pthread_self(void);
int mach_port_mod_refs(mach_port_t, mach_port_t, int, int);
int mach_port_deallocate(mach_port_t, mach_port_t);
int mach_port_allocate(mach_port_t, int, mach_port_t *);
int mach_port_insert_right(mach_port_t, mach_port_t, mach_port_t, unsigned);
int mach_msg_receive(mach_msg_header_t *);
int mach_msg_send(mach_msg_header_t *);
int dispatch_mig_server(dispatch_source_t, size_t,
                        boolean_t (*)(mach_msg_header_t *, mach_msg_header_t *));
