/* SPDX-License-Identifier: Apache-2.0
 * X02: Darwin implementation of libwayland's wayland-os.h, replacing
 * upstream wayland-os.c (which needs SOCK_CLOEXEC, MSG_CMSG_CLOEXEC, epoll
 * and mremap).  Client-side entry points only; the server-side ones trap
 * with a T0 UNSUPPORTED line because X02 ships only libwayland-client.
 */
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <sys/types.h>
#include <sys/socket.h>

#include "wayland-os.h"

#ifndef SO_NOSIGPIPE
#define X02_NO_SO_NOSIGPIPE 1
#endif

static int
set_cloexec_or_close(int fd)
{
	int flags;

	if (fd == -1)
		return -1;
	flags = fcntl(fd, F_GETFD);
	if (flags == -1 || fcntl(fd, F_SETFD, flags | FD_CLOEXEC) == -1) {
		int e = errno;
		close(fd);
		errno = e;
		return -1;
	}
	return fd;
}

int
wl_os_socket_cloexec(int domain, int type, int protocol)
{
	int fd = set_cloexec_or_close(socket(domain, type, protocol));
#ifndef X02_NO_SO_NOSIGPIPE
	if (fd >= 0) {
		int one = 1;
		if (setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof one) < 0) {
			int e = errno;
			close(fd);
			errno = e;
			return -1;
		}
	}
#endif
	return fd;
}

int
wl_os_dupfd_cloexec(int fd, int minfd)
{
	return fcntl(fd, F_DUPFD_CLOEXEC, minfd);
}

/* Darwin has no MSG_CMSG_CLOEXEC: receive, then mark every passed fd
 * close-on-exec.  There is a window in which a concurrent fork+exec in
 * another thread could inherit them; upstream has the same fallback. */
ssize_t
wl_os_recvmsg_cloexec(int sockfd, struct msghdr *msg, int flags)
{
	struct cmsghdr *cmsg;
	ssize_t len = recvmsg(sockfd, msg, flags);

	if (len == -1)
		return -1;
	if (!msg->msg_control || msg->msg_controllen == 0)
		return len;
	for (cmsg = CMSG_FIRSTHDR(msg); cmsg; cmsg = CMSG_NXTHDR(msg, cmsg)) {
		unsigned char *data, *end;

		if (cmsg->cmsg_level != SOL_SOCKET || cmsg->cmsg_type != SCM_RIGHTS)
			continue;
		data = CMSG_DATA(cmsg);
		end = (unsigned char *)cmsg + cmsg->cmsg_len;
		for (; data + sizeof(int) <= end; data += sizeof(int)) {
			int fd;
			memcpy(&fd, data, sizeof fd);
			if (set_cloexec_or_close(fd) == -1) {
				/* fd is closed; the caller closes the rest */
				memset(data, 0xff, sizeof fd);
				errno = EBADF;
				return -1;
			}
		}
	}
	return len;
}

/* T0 record grammar (qa/runner/t0.py): launch is [1-9][0-9]{0,8}. */
static const char *
launch_id(void)
{
	const char *l = getenv("TIROL_LAUNCH_ID");
	size_t n;

	if (!l || l[0] < '1' || l[0] > '9')
		return "1";
	n = strspn(l, "0123456789");
	return (n == strlen(l) && n <= 9) ? l : "1";
}

static void
unsupported(const char *what)
{
	fprintf(stderr, "T0 UNSUPPORTED %s %s\n", launch_id(), what);
	abort();
}

int
wl_os_socket_peercred(int sockfd, uid_t *uid, gid_t *gid, pid_t *pid)
{
	(void)sockfd; (void)uid; (void)gid; (void)pid;
	unsupported("x02_os_socket_peercred");
	return -1;
}

int
wl_os_epoll_create_cloexec(void)
{
	unsupported("x02_os_epoll_create");
	return -1;
}

int
wl_os_accept_cloexec(int sockfd, struct sockaddr *addr, socklen_t *addrlen)
{
	(void)sockfd; (void)addr; (void)addrlen;
	unsupported("x02_os_accept");
	return -1;
}

void *
wl_os_mremap_maymove(int fd, void *old_data, ssize_t *old_size,
		     ssize_t new_size, int prot, int flags)
{
	(void)fd; (void)old_data; (void)old_size; (void)new_size; (void)prot; (void)flags;
	unsupported("x02_os_mremap");
	return NULL;
}
