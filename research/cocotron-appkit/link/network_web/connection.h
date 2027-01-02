// SPDX-License-Identifier: Apache-2.0
#pragma once
#include "network.h"
#include <stdint.h>

typedef void (^NWState)(unsigned, id);
typedef void (^NWSent)(id);
typedef void (^NWReceived)(dispatch_data_t, id, bool, id);
extern id NW_CONNECTION_DEFAULT_MESSAGE_CONTEXT;
id nw_endpoint_create_host_with_numeric_port(const char *, uint16_t);
uint16_t nw_endpoint_get_port(id);
id nw_connection_create(id, id);
void nw_connection_set_queue(id, dispatch_queue_t);
void nw_connection_set_state_changed_handler(id, NWState);
void nw_connection_start(id);
void nw_connection_cancel(id);
void nw_connection_send(id, dispatch_data_t, id, bool, NWSent);
void nw_connection_receive(id, uint32_t, uint32_t, NWReceived);
id nw_establishment_report_copy_proxy_endpoint(id);
// Report producers supply the proxy actually used, or nil on a direct path.
id tirol_nw_establishment_report_create(id);
