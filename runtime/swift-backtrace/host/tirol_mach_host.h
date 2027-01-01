/* Tirol L15-3: minimal Darwin Mach declarations so bootstrap_cmds' migcom
 * builds on a Linux host. Original (Apache-2.0). Only what migcom itself
 * reads at run time: it emits Darwin headers as text and never links against
 * Mach. Values are public interface facts from xnu osfmk/mach/{message,port,
 * kern_return,ndr,boolean}.h at xnu-12377.121.6 (see ../PROVENANCE.json);
 * check.sh compares each against that tree. */
#ifndef TIROL_MACH_HOST_H
#define TIROL_MACH_HOST_H
#include <stdint.h>
#include <stddef.h>
#include <sys/types.h>

typedef int boolean_t;
#ifndef TRUE
#define TRUE 1
#endif
#ifndef FALSE
#define FALSE 0
#endif

/* Darwin arm64 widths (natural_t is 32-bit, vm_* are pointer-sized). */
typedef uint32_t natural_t;
typedef int32_t integer_t;
typedef natural_t mach_port_t;
typedef natural_t mach_port_name_t;
typedef natural_t mach_port_seqno_t;
typedef natural_t mach_msg_size_t;
typedef natural_t mach_msg_type_name_t;
typedef natural_t mach_msg_type_number_t;
typedef natural_t mach_msg_bits_t;
typedef integer_t mach_msg_id_t;
typedef unsigned int mach_msg_descriptor_type_t;
typedef int kern_return_t;
typedef uint64_t vm_address_t;
typedef uint64_t vm_offset_t;
typedef uint64_t vm_size_t;
typedef uint64_t mach_vm_address_t;

typedef struct {
  unsigned char mig_vers, if_vers, reserved1, mig_encoding;
  unsigned char int_rep, char_rep, float_rep, reserved2;
} NDR_record_t;

#define MACH_PORT_NULL 0
#define KERN_SUCCESS 0

#define MACH_MSG_TYPE_MOVE_RECEIVE 16
#define MACH_MSG_TYPE_MOVE_SEND 17
#define MACH_MSG_TYPE_MOVE_SEND_ONCE 18
#define MACH_MSG_TYPE_COPY_SEND 19
#define MACH_MSG_TYPE_MAKE_SEND 20
#define MACH_MSG_TYPE_MAKE_SEND_ONCE 21
#define MACH_MSG_TYPE_COPY_RECEIVE 22
#define MACH_MSG_TYPE_DISPOSE_RECEIVE 24
#define MACH_MSG_TYPE_DISPOSE_SEND 25
#define MACH_MSG_TYPE_DISPOSE_SEND_ONCE 26
#define MACH_MSG_TYPE_PORT_NAME 15
#define MACH_MSG_TYPE_PORT_RECEIVE MACH_MSG_TYPE_MOVE_RECEIVE
#define MACH_MSG_TYPE_PORT_SEND MACH_MSG_TYPE_MOVE_SEND
#define MACH_MSG_TYPE_PORT_SEND_ONCE MACH_MSG_TYPE_MOVE_SEND_ONCE
#define MACH_MSG_TYPE_POLYMORPHIC ((mach_msg_type_name_t)-1)

#define MACH_MSG_PORT_DESCRIPTOR 0
#define MACH_MSG_OOL_DESCRIPTOR 1
#define MACH_MSG_OOL_PORTS_DESCRIPTOR 2
#define MACH_MSG_OOL_VOLATILE_DESCRIPTOR 3
#define MACH_MSG_GUARDED_PORT_DESCRIPTOR 4

#define MACH_MSG_PHYSICAL_COPY 0
#define MACH_MSG_VIRTUAL_COPY 1
#define MACH_MSG_ALLOCATE 2
#define MACH_MSG_OVERWRITE 3

#define MACH_MSGH_BITS_COMPLEX 0x80000000U
#define MACH_MSG_TYPE_PORT_ANY(x) \
  (((x) >= MACH_MSG_TYPE_MOVE_RECEIVE) && ((x) <= MACH_MSG_TYPE_MAKE_SEND_ONCE))

/* migcom sizes message layouts with these two: 24 and 4 bytes on Darwin. */
typedef struct {
  mach_msg_bits_t msgh_bits;
  mach_msg_size_t msgh_size;
  mach_port_t msgh_remote_port;
  mach_port_t msgh_local_port;
  mach_port_name_t msgh_voucher_port;
  mach_msg_id_t msgh_id;
} mach_msg_header_t;
typedef struct {
  mach_msg_size_t msgh_descriptor_count;
} mach_msg_body_t;
_Static_assert(sizeof(mach_msg_header_t) == 24, "mach_msg_header_t");
_Static_assert(sizeof(mach_msg_body_t) == 4, "mach_msg_body_t");
_Static_assert(sizeof(NDR_record_t) == 8, "NDR_record_t");
#endif
