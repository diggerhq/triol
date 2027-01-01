#include "probe.h"
#include <arpa/inet.h>
#include <string.h>
#include <sys/socket.h>

static void exchange(int type) {
    int server = socket(AF_INET, type, 0);
    int client = socket(AF_INET, type, 0);
    CHECK(server >= 0 && client >= 0);
    struct sockaddr_in addr = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
    socklen_t len = sizeof addr;
    CHECK(bind(server, (struct sockaddr *)&addr, len) == 0);
    CHECK(getsockname(server, (struct sockaddr *)&addr, &len) == 0);
    if (type == SOCK_STREAM)
        CHECK(listen(server, 1) == 0);
    CHECK(connect(client, (struct sockaddr *)&addr, len) == 0);
    int peer = type == SOCK_STREAM ? accept(server, NULL, NULL) : server;
    CHECK(peer >= 0);
    char c;
    CHECK(send(client, "q", 1, 0) == 1);
    if (type == SOCK_DGRAM) {
        CHECK(recvfrom(peer, &c, 1, 0, (struct sockaddr *)&addr, &len) == 1 && c == 'q');
        CHECK(sendto(peer, "a", 1, 0, (struct sockaddr *)&addr, len) == 1);
    } else {
        CHECK(recv(peer, &c, 1, 0) == 1 && c == 'q');
        CHECK(send(peer, "a", 1, 0) == 1);
        close(peer);
    }
    CHECK(recv(client, &c, 1, 0) == 1 && c == 'a');
    close(client);
    close(server);
}

int main(void) {
    exchange(SOCK_STREAM);
    exchange(SOCK_DGRAM);
    int pair[2], p[2];
    CHECK(socketpair(AF_UNIX, SOCK_STREAM, 0, pair) == 0 && pipe(p) == 0);
    union { struct cmsghdr align; char bytes[CMSG_SPACE(sizeof(int))]; } control = {0};
    char data = 'q';
    struct iovec io = {&data, 1};
    struct msghdr msg = {.msg_iov = &io, .msg_iovlen = 1,
                         .msg_control = control.bytes, .msg_controllen = sizeof control.bytes};
    struct cmsghdr *h = CMSG_FIRSTHDR(&msg);
    CHECK(h);
    h->cmsg_level = SOL_SOCKET;
    h->cmsg_type = SCM_RIGHTS;
    h->cmsg_len = CMSG_LEN(sizeof(int));
    memcpy(CMSG_DATA(h), &p[1], sizeof(int));
    CHECK(sendmsg(pair[0], &msg, 0) == 1);
    close(p[1]);
    memset(&control, 0, sizeof control);
    data = 0;
    CHECK(recvmsg(pair[1], &msg, 0) == 1 && data == 'q' && !(msg.msg_flags & MSG_CTRUNC));
    h = CMSG_FIRSTHDR(&msg);
    CHECK(h && h->cmsg_level == SOL_SOCKET && h->cmsg_type == SCM_RIGHTS &&
          h->cmsg_len == CMSG_LEN(sizeof(int)));
    int fd;
    memcpy(&fd, CMSG_DATA(h), sizeof fd);
    CHECK(write(fd, "a", 1) == 1 && read(p[0], &data, 1) == 1 && data == 'a');
    puts("tcp=qa udp=qa unix=q passed_fd=a");
}
