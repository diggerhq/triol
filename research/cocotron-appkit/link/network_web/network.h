// SPDX-License-Identifier: Apache-2.0
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <sys/socket.h>
#include <dispatch/dispatch.h>

typedef struct { unsigned int words[8]; } NWToken;
typedef void (^NWUpdate)(int, id);
typedef void (^NWTrackerLookup)(id, const char **, const char **, bool *);
void nw_context_set_tracker_lookup_callback(id, NWTrackerLookup);
int nw_endpoint_get_type(id);
const char *nw_endpoint_get_hostname(id);
const char *nw_endpoint_get_known_tracker_name(id);
id nw_path_copy_effective_remote_endpoint(id);
id nw_endpoint_create_host(const char *, const char *);
const struct sockaddr *nw_endpoint_get_address(id);
id nw_context_create(const char *);
void nw_context_set_privacy_level(id, int);
id nw_parameters_create(void);
void nw_parameters_set_source_application(id, NWToken);
void nw_parameters_set_source_application_by_bundle_id(id, const char *);
void nw_parameters_set_context(id, id);
id nw_path_create_evaluator_for_endpoint(id, id);
id nw_path_evaluator_copy_path(id);
id nw_resolver_create_with_path(id);
bool nw_resolver_set_update_handler(id, dispatch_queue_t, NWUpdate);
bool nw_resolver_cancel(id);
size_t nw_array_get_count(id);
id nw_array_get_object_at_index(id, size_t);
id nw_retain(id);
void nw_release(id);
