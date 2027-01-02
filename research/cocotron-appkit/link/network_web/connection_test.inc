// SPDX-License-Identifier: Apache-2.0
#include "connection.h"
#include <unistd.h>
#include <errno.h>

static void waitEvent(dispatch_semaphore_t event) {
    assert(!dispatch_semaphore_wait(event, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC)));
}

static void checkForeignHandles(void) {
    // Neither opaque input has an Objective-C isa. Even sending
    // isKindOfClass: to one would fault. No transport fallback is allowed.
    id foreignGroupStream = (id)(uintptr_t)1;
    id foreignQUICParameters = (id)(uintptr_t)2;
    id host = nw_endpoint_create_host_with_numeric_port("127.0.0.1", 443);
    id tcp = nw_parameters_create();
    assert(!nw_connection_create(host, foreignQUICParameters));
    assert(!nw_connection_create(foreignGroupStream, tcp));
    assert(!nw_connection_create(host, host));
    assert(!nw_endpoint_get_port(foreignGroupStream));
    assert(!nw_endpoint_get_hostname(foreignGroupStream));
    assert(!nw_establishment_report_copy_proxy_endpoint(foreignGroupStream));
    assert(!tirol_nw_establishment_report_create(foreignGroupStream));
    nw_connection_set_state_changed_handler(foreignGroupStream, ^(unsigned state, id error) {
        assert(0 && "unowned stream reported a state");
    });
    nw_connection_set_queue(foreignGroupStream, dispatch_get_main_queue());
    nw_connection_start(foreignGroupStream);
    __block unsigned rejected = 0;
    nw_connection_send(foreignGroupStream, NULL, NW_CONNECTION_DEFAULT_MESSAGE_CONTEXT, true,
                       ^(id error) { assert(error); ++rejected; });
    nw_connection_receive(foreignGroupStream, 0, UINT32_MAX,
                          ^(dispatch_data_t data, id context, bool eof, id error) {
        assert(error && !data && !context && !eof);
        ++rejected;
    });
    nw_connection_cancel(foreignGroupStream);
    assert(rejected == 2);
    nw_release(tcp);
    nw_release(host);
}

static void checkReports(void) {
    checkForeignHandles();
    assert(NW_CONNECTION_DEFAULT_MESSAGE_CONTEXT);
    assert(!nw_endpoint_create_host_with_numeric_port(NULL, 1));
    const uint16_t ports[] = {0, 1, 443, 65535};
    for (unsigned i = 0; i < 4; ++i) {
        id endpoint = nw_endpoint_create_host_with_numeric_port("localhost", ports[i]);
        assert(endpoint && nw_endpoint_get_port(endpoint) == ports[i]);
        assert(!strcmp(nw_endpoint_get_hostname(endpoint), "localhost"));
        nw_release(endpoint);
    }
    id host = nw_endpoint_create_host_with_numeric_port("proxy.example.test", 8080);
    id direct = tirol_nw_establishment_report_create(nil);
    id report = tirol_nw_establishment_report_create(host);
    assert(direct && report && !nw_establishment_report_copy_proxy_endpoint(direct));
    assert(!nw_establishment_report_copy_proxy_endpoint(host));
    assert(!tirol_nw_establishment_report_create(report));
    nw_release(host);
    id proxy = nw_establishment_report_copy_proxy_endpoint(report);
    nw_release(report);
    nw_release(direct);
    assert(proxy && !strcmp(nw_endpoint_get_hostname(proxy), "proxy.example.test"));
    assert(nw_endpoint_get_port(proxy) == 8080);
    nw_release(proxy);
}

static id makeConnection(const char *host, uint16_t port, int privacy) {
    id endpoint = nw_endpoint_create_host_with_numeric_port(host, port);
    id parameters = nw_parameters_create();
    id context = nw_context_create("loopback");
    nw_context_set_privacy_level(context, privacy);
    nw_parameters_set_context(parameters, context);
    id connection = nw_connection_create(endpoint, parameters);
    nw_context_set_privacy_level(context, 0); // connection must retain its snapshot
    nw_release(endpoint);
    nw_release(parameters);
    nw_release(context);
    assert(connection);
    return connection;
}

static void rejectConnection(const char *host, uint16_t port, int privacy) {
    id c = makeConnection(host, port, privacy);
    dispatch_queue_t q = dispatch_queue_create("test.failure", NULL);
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    nw_connection_set_queue(c, q);
    __block unsigned count = 0;
    nw_connection_set_state_changed_handler(c, ^(unsigned state, id error) {
        if (++count == 1) { assert(state == 2 && !error); return; }
        assert(count == 2 && state == 4 && error);
        dispatch_semaphore_signal(done);
    });
    nw_connection_start(c);
    nw_release(c);
    waitEvent(done);
    dispatch_release(q);
    dispatch_release(done);
}

static void loopback(bool ipv6) {
    struct sockaddr_storage storage = {0};
    struct sockaddr_in *v4 = (void *)&storage;
    struct sockaddr_in6 *v6 = (void *)&storage;
    socklen_t length = ipv6 ? sizeof(*v6) : sizeof(*v4);
    const char *host = ipv6 ? "::1" : "127.0.0.1";
    storage.ss_family = ipv6 ? AF_INET6 : AF_INET;
#ifdef __APPLE__
    storage.ss_len = length;
#endif
    assert(inet_pton(storage.ss_family, host, ipv6 ? (void *)&v6->sin6_addr : (void *)&v4->sin_addr) == 1);
    int listener = socket(storage.ss_family, SOCK_STREAM, 0);
    assert(listener >= 0 && !bind(listener, (struct sockaddr *)&storage, length));
    assert(!getsockname(listener, (struct sockaddr *)&storage, &length));
    uint16_t port = ntohs(ipv6 ? v6->sin6_port : v4->sin_port);
    assert(port);
    rejectConnection(host, port, 0); // bound but not listening
    assert(!listen(listener, 2));
    rejectConnection(host, port, 4);
    rejectConnection("192.0.2.1", port, 0);
    for (unsigned pass = 0; pass < 2; ++pass) {
        id c = makeConnection(host, port, 0);
        dispatch_queue_t q = dispatch_queue_create("test.loopback", NULL);
        dispatch_queue_set_specific(q, &key, &key, NULL);
        dispatch_semaphore_t changed = dispatch_semaphore_create(0);
        dispatch_semaphore_t sent = dispatch_semaphore_create(0);
        dispatch_semaphore_t received = dispatch_semaphore_create(0);
        __block unsigned count = 0;
        nw_connection_set_queue(c, q);
        nw_connection_set_state_changed_handler(c, ^(unsigned state, id error) {
            assert(dispatch_get_specific(&key) == &key && !error);
            unsigned states[] = {2, 3, 5};
            assert(count < 3 && state == states[count]);
            if (++count > 1) dispatch_semaphore_signal(changed);
        });
        nw_connection_start(c);
        nw_connection_start(c);
        waitEvent(changed);
        int peer = accept(listener, NULL, NULL);
        assert(peer >= 0);
        nw_connection_receive(c, 5, 4, ^(dispatch_data_t data, id context, bool eof, id error) {
            assert(error && !data && !eof);
            dispatch_semaphore_signal(received);
        });
        waitEvent(received);
        nw_connection_receive(c, 4, UINT32_MAX, ^(dispatch_data_t data, id context, bool eof, id error) {
            assert(dispatch_get_specific(&key) == &key && !error && !eof);
            assert(context == NW_CONNECTION_DEFAULT_MESSAGE_CONTEXT && data);
            const void *bytes;
            size_t size;
            dispatch_data_t mapped = dispatch_data_create_map(data, &bytes, &size);
            assert(size == 4 && !memcmp(bytes, "pong", 4));
            dispatch_release(mapped);
            dispatch_semaphore_signal(received);
        });
        dispatch_data_t data = dispatch_data_create("ping", 4, NULL, DISPATCH_DATA_DESTRUCTOR_DEFAULT);
        nw_connection_send(c, data, nil, false, ^(id error) {
            assert(error);
            dispatch_semaphore_signal(sent);
        });
        waitEvent(sent);
        nw_connection_send(c, data, NW_CONNECTION_DEFAULT_MESSAGE_CONTEXT, true, ^(id error) {
            assert(dispatch_get_specific(&key) == &key && !error);
            dispatch_semaphore_signal(sent);
        });
        dispatch_release(data);
        waitEvent(sent);
        char bytes[4];
        assert(recv(peer, bytes, 4, MSG_WAITALL) == 4 && !memcmp(bytes, "ping", 4));
        assert(send(peer, "p", 1, 0) == 1 && send(peer, "ong", 3, 0) == 3);
        waitEvent(received);
        nw_connection_receive(c, 0, UINT32_MAX, ^(dispatch_data_t content, id context, bool eof, id error) {
            assert(!content && (pass ? (error && !eof) : (!error && eof)));
            dispatch_semaphore_signal(received);
        });
        if (!pass) {
            assert(!shutdown(peer, SHUT_WR));
            waitEvent(received);
        }
        nw_connection_cancel(c);
        nw_connection_cancel(c);
        nw_release(c);
        if (pass) waitEvent(received);
        waitEvent(changed);
        assert(count == 3);
        assert(recv(peer, bytes, 1, 0) == 0);
        close(peer);
        dispatch_release(sent);
        dispatch_release(received);
        dispatch_release(changed);
        dispatch_release(q);
    }
    close(listener);
}
