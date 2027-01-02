#pragma once
typedef unsigned int mach_port_name_t;
typedef mach_port_name_t mach_port_t;
typedef mach_port_t *mach_port_array_t;
typedef unsigned int mach_port_right_t;
typedef unsigned int mach_port_type_t;
typedef unsigned int mach_port_urefs_t;
typedef int mach_port_delta_t;
#define MACH_PORT_NULL 0U
#define MACH_PORT_DEAD (~0U)
#define MACH_PORT_VALID(p) ((unsigned)(p)-1U < MACH_PORT_DEAD-1U)
#define MACH_PORT_RIGHT_SEND 0
#define MACH_PORT_RIGHT_RECEIVE 1
#define MACH_PORT_RIGHT_SEND_ONCE 2
#define MACH_PORT_RIGHT_PORT_SET 3
#define MACH_PORT_RIGHT_DEAD_NAME 4
