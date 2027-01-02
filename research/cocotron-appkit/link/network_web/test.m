// SPDX-License-Identifier: Apache-2.0
#ifdef __APPLE__
#import <objc/NSObject.h>
#else
#import <Foundation/NSObject.h>
#endif
#import <objc/runtime.h>
#include "network.h"
#include <arpa/inet.h>
#include <assert.h>
#include <stdio.h>
#include <string.h>

static id request(const char *name, int level) {
    char host[256];
    assert(strlen(name) < sizeof(host));
    strcpy(host, name);
    id e = nw_endpoint_create_host(host, "4321");
    host[0] = 0;
    assert(e && !nw_endpoint_get_address(e));
    id c = nw_context_create("resolver test");
    nw_context_set_privacy_level(c, level);
    id p = nw_parameters_create();
    nw_parameters_set_source_application(p, (NWToken){{1,2,3}});
    nw_parameters_set_source_application_by_bundle_id(p, "org.tirol.test");
    nw_parameters_set_context(p, c);
    nw_release(c);
    id evaluator = nw_path_create_evaluator_for_endpoint(e, p);
    nw_release(p);
    nw_release(e);
    id path = nw_path_evaluator_copy_path(evaluator);
    nw_release(evaluator);
    id r = nw_resolver_create_with_path(path);
    nw_release(path);
    assert(r);
    return r;
}

static void finished(void *context) {
    dispatch_semaphore_signal(context);
}
static int key;
static void check(const char *host, int level, int family, bool cancel) {
    dispatch_queue_t queue = dispatch_queue_create("tirol.test", NULL);
    dispatch_queue_set_specific(queue, &key, &key, NULL);
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    dispatch_set_context(queue, done);
    dispatch_set_finalizer_f(queue, finished);
    dispatch_suspend(queue);
    id r = request(host, level);
    __block int calls = 0;
    __block id saved = nil;
    NWUpdate update = ^(int status, id array) {
        assert(dispatch_get_specific(&key) == &key);
        assert(status == 2 && !cancel && ++calls == 1);
        assert(!nw_array_get_object_at_index(array, nw_array_get_count(array)));
        if (!family) {
            assert(!array);
        } else {
            assert(nw_array_get_count(array));
            for (size_t i = 0; i < nw_array_get_count(array); i++) {
                id item = nw_array_get_object_at_index(array, i);
                assert(class_conformsToProtocol(object_getClass(item), objc_getProtocol("OS_nw_endpoint")));
                assert(nw_endpoint_get_type(item) == 1);
                assert(!nw_endpoint_get_hostname(item));
                assert(!nw_endpoint_get_known_tracker_name(item));
                const struct sockaddr *a = nw_endpoint_get_address(item);
                if (a->sa_family == AF_INET) {
                    const struct sockaddr_in *v4 = (const void *)a;
                    assert(ntohs(v4->sin_port) == 4321);
                    assert(ntohl(v4->sin_addr.s_addr) == INADDR_LOOPBACK);
                } else {
                    const struct sockaddr_in6 *v6 = (const void *)a;
                    assert(a->sa_family == AF_INET6 && ntohs(v6->sin6_port) == 4321);
                    assert(IN6_IS_ADDR_LOOPBACK(&v6->sin6_addr));
                }
                if (!saved && a->sa_family == family) saved = nw_retain(item);
            }
            assert(saved);
        }
        assert(nw_resolver_cancel(r));
    };
    assert(nw_resolver_set_update_handler(r, queue, update));
    assert(!nw_resolver_set_update_handler(r, queue, update));
    if (cancel) {
        assert(nw_resolver_cancel(r));
        assert(!nw_resolver_cancel(r));
    }
    nw_release(r);
    dispatch_resume(queue);
    dispatch_release(queue);
    // Finalization proves the job has dropped its queue reference, even
    // for the cancellation case where no callback should be delivered.
    assert(!dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 5*NSEC_PER_SEC)));
    assert(calls == !cancel);
    if (saved) {
        assert(nw_endpoint_get_address(saved)->sa_family == family);
        nw_release(saved);
    }
    dispatch_release(done);
}

static id directPath(id endpoint, id parameters) {
    id evaluator = nw_path_create_evaluator_for_endpoint(endpoint, parameters);
    id path = nw_path_evaluator_copy_path(evaluator);
    nw_release(evaluator);
    assert(path);
    return path;
}

// Install from a different stack frame to exercise Block_copy.
static void configure(id context, const char *domain, const char *classification) {
    nw_context_set_tracker_lookup_callback(context,
        ^(id endpoint, const char **name, const char **owner, bool *canBlock) {
            if (nw_endpoint_get_type(endpoint) != 2) return;
            if (strcmp(nw_endpoint_get_hostname(endpoint), domain)) return;
            *name = classification;
            *owner = "Example";
            *canBlock = true;
        });
}

static void checkPrivacy(void) {
    assert(!nw_path_copy_effective_remote_endpoint(nil));
    assert(!nw_endpoint_get_known_tracker_name(nil));
    id context = nw_context_create("session");
    nw_context_set_privacy_level(context, 4);
    id p = nw_parameters_create();
    nw_parameters_set_context(p, context);
    const char *domain = "metrics.example.test";
    id host = nw_endpoint_create_host(domain, "443");
    assert(!nw_path_copy_effective_remote_endpoint(host));
    char name[] = "canonical.example.test";
    configure(context, domain, name);
    id classified = directPath(host, p);
    name[0] = 'X';
    assert(!nw_endpoint_get_known_tracker_name(host));

    // An installed lookup that misses and a removed lookup must both
    // leave a usable effective endpoint with no tracker metadata.
    id other = nw_endpoint_create_host("other.example.test", "443");
    id miss = directPath(other, p);
    nw_release(other);
    nw_context_set_tracker_lookup_callback(context, NULL);
    id ordinary = directPath(host, p);
    nw_release(host);
    nw_release(p);
    nw_release(context);
    id unknown = nw_path_copy_effective_remote_endpoint(miss);
    id plain = nw_path_copy_effective_remote_endpoint(ordinary);
    nw_release(miss);
    nw_release(ordinary);
    assert(unknown && plain);
    assert(!nw_endpoint_get_known_tracker_name(unknown));
    assert(!nw_endpoint_get_known_tracker_name(plain));
    assert(!strcmp(nw_endpoint_get_hostname(plain), domain));
    nw_release(unknown);
    nw_release(plain);

    id remote = nw_path_copy_effective_remote_endpoint(classified);
    nw_release(classified);
    assert(remote && !strcmp(nw_endpoint_get_hostname(remote), domain));
    const char *tracker = nw_endpoint_get_known_tracker_name(remote);
    assert(tracker && !strcmp(tracker, "canonical.example.test"));
    nw_release(remote);
}

#ifdef TIROL_NETWORK_CONNECTIONS
#include "connection_test.inc"
#endif

int main(void) {
    checkPrivacy();
#ifdef TIROL_NETWORK_CONNECTIONS
    checkReports();
    loopback(false);
    loopback(true);
    puts("PASS TCP v4/v6 loopback, queue, lifetime, EOF, cancellation, refusal, privacy and proxy report");
#endif
    assert(!nw_endpoint_create_host("", "0"));
    assert(!nw_resolver_create_with_path(nil));
    check("localhost", 4, AF_INET, false);
    check("127.0.0.1", 4, AF_INET, false);
    check("::1", 4, AF_INET6, false);
    check("invalid host name", 4, 0, false);
    check("127.0.0.1", 5, 0, false);
    check("localhost", 4, AF_INET, true);
    puts("PASS localhost IPv4 IPv6 failure privacy queue lifetime cancel");
}
