// SPDX-License-Identifier: Apache-2.0
// Pure data relocations isolate the nine strong WebKit imports. This
// consumer deliberately has no references to the host test runtime.
#include "connection.h"
const void *const webkit_network_imports[] = {
    &NW_CONNECTION_DEFAULT_MESSAGE_CONTEXT,
    nw_connection_cancel,
    nw_connection_receive,
    nw_connection_send,
    nw_connection_set_queue,
    nw_connection_set_state_changed_handler,
    nw_connection_start,
    nw_endpoint_create_host_with_numeric_port,
    nw_establishment_report_copy_proxy_endpoint,
};
