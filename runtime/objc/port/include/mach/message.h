/* Tirol R01 (original) */
#ifndef _TIROL_MACH_MESSAGE_H
#define _TIROL_MACH_MESSAGE_H
#include <stdint.h>
typedef unsigned int mach_msg_bits_t, mach_msg_size_t, mach_msg_id_t, mach_msg_option_t, mach_msg_timeout_t;
typedef int mach_msg_return_t;
typedef unsigned int mach_port_name_t_;
typedef struct { mach_msg_bits_t msgh_bits; mach_msg_size_t msgh_size; unsigned int msgh_remote_port, msgh_local_port, msgh_voucher_port; mach_msg_id_t msgh_id; } mach_msg_header_t;
typedef struct { mach_msg_size_t msgh_descriptor_count; } mach_msg_body_t;
typedef struct { unsigned int msgh_trailer_type, msgh_trailer_size; } mach_msg_trailer_t;
typedef struct { void *address; unsigned int deallocate: 8, copy: 8, disposition : 8, type : 8; mach_msg_size_t count; } mach_msg_ool_ports_descriptor_t;
#endif
