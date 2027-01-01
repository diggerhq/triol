/* SPDX-License-Identifier: Apache-2.0
 * X02 Darwin port layer, force-included (-include) into the unmodified
 * upstream libwayland client sources.  Darwin has no ppoll() and, in the
 * SDKs libwayland targets, no MSG_NOSIGNAL; SIGPIPE is suppressed per
 * socket with SO_NOSIGPIPE in wayland-os-darwin.c instead.
 */
#ifndef X02_WL_DARWIN_COMPAT_H
#define X02_WL_DARWIN_COMPAT_H

#include <poll.h>
#include <time.h>
#include <sys/socket.h>

#ifdef X02_COMPAT_NO_MSG_NOSIGNAL
#undef MSG_NOSIGNAL
#endif
#ifndef MSG_NOSIGNAL
#define MSG_NOSIGNAL 0
#endif

/* ppoll() with a NULL sigmask, built on poll(); the timeout is rounded up
 * to whole milliseconds so a wait never returns before it expires. */
static inline int
x02_ppoll(struct pollfd *fds, nfds_t nfds, const struct timespec *ts,
	  const void *sigmask)
{
	int ms = -1;

	(void)sigmask;
	if (ts) {
		long long t = (long long)ts->tv_sec * 1000 +
			      (ts->tv_nsec + 999999) / 1000000;
		ms = t > 0x7fffffff ? 0x7fffffff : (int)t;
	}
	return poll(fds, nfds, ms);
}
#define ppoll x02_ppoll

#endif
