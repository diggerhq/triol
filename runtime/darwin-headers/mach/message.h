#pragma once
#include <sys/cdefs.h>
#include <mach/kern_return.h>
#include <mach/port.h>
typedef unsigned int mach_msg_bits_t, mach_msg_size_t, mach_msg_timeout_t;
typedef unsigned int mach_msg_type_name_t;
typedef int mach_msg_id_t, mach_msg_option_t;
typedef kern_return_t mach_msg_return_t;
typedef struct {
    mach_msg_bits_t msgh_bits;
    mach_msg_size_t msgh_size;
    mach_port_t msgh_remote_port, msgh_local_port, msgh_voucher_port;
    mach_msg_id_t msgh_id;
} mach_msg_header_t;
typedef struct { mach_msg_size_t msgh_descriptor_count; } mach_msg_body_t;
typedef struct {
    mach_port_t name;
    unsigned int pad1;
    unsigned short pad2;
    unsigned char disposition, type;
} mach_msg_port_descriptor_t;
typedef struct { unsigned int msgh_trailer_type, msgh_trailer_size; } mach_msg_trailer_t;
#define MACH_MSGH_BITS_COMPLEX 0x80000000U
#define MACH_MSGH_BITS(r,l) (((r)&31U) | (((l)&31U)<<8))
#define MACH_MSGH_BITS_REMOTE(b) ((b)&31U)
#define MACH_MSGH_BITS_LOCAL(b) (((b)>>8)&31U)
#define MACH_MSG_SUCCESS 0
#define MACH_MSG_OPTION_NONE 0
#define MACH_MSG_TIMEOUT_NONE 0
#define MACH_MSG_PORT_DESCRIPTOR 0
#define MACH_MSG_TYPE_MOVE_RECEIVE 16
#define MACH_MSG_TYPE_MOVE_SEND 17
#define MACH_MSG_TYPE_MOVE_SEND_ONCE 18
#define MACH_MSG_TYPE_COPY_SEND 19
#define MACH_MSG_TYPE_MAKE_SEND 20
#define MACH_MSG_TYPE_MAKE_SEND_ONCE 21
#define MACH_SEND_MSG 1
#define MACH_RCV_MSG 2
#define MACH_SEND_TIMEOUT 16
#define MACH_RCV_TIMEOUT 256
__BEGIN_DECLS
mach_msg_return_t mach_msg(mach_msg_header_t *, mach_msg_option_t, mach_msg_size_t,
                           mach_msg_size_t, mach_port_name_t, mach_msg_timeout_t, mach_port_name_t);
__END_DECLS
