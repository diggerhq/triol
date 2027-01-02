/* SPDX-License-Identifier: Apache-2.0
 * X02 TEST CONFIGURATION: L05 stand-in Darwin header (arm64 macOS 11+).
 * Original; declares only what X02 compiles, with values from public Darwin
 * ABI facts listed in vectors/darwin-facts.json.  Not an Apple SDK header.
 */
#pragma once
#include <sys/types.h>
#include <sys/uio.h>
#define SOCK_STREAM 1
#define AF_UNIX 1
#define AF_LOCAL AF_UNIX
#define PF_UNIX AF_UNIX
#define PF_LOCAL AF_UNIX
#define SOL_SOCKET 0xffff
#define SO_NOSIGPIPE 0x1022
#define SCM_RIGHTS 0x01
#define MSG_DONTWAIT 0x80
/* MSG_NOSIGNAL intentionally absent (older SDKs); see wl-darwin-compat.h */
struct sockaddr { unsigned char sa_len; sa_family_t sa_family; char sa_data[14]; };
struct msghdr {
	void *msg_name; socklen_t msg_namelen;
	struct iovec *msg_iov; int msg_iovlen;
	void *msg_control; socklen_t msg_controllen;
	int msg_flags;
};
struct cmsghdr { socklen_t cmsg_len; int cmsg_level; int cmsg_type; };
#define __X02_ALIGN32(p) (((size_t)(p) + 3) & ~(size_t)3)
#define CMSG_DATA(c) ((unsigned char *)(c) + __X02_ALIGN32(sizeof(struct cmsghdr)))
#define CMSG_SPACE(l) (__X02_ALIGN32(sizeof(struct cmsghdr)) + __X02_ALIGN32(l))
#define CMSG_LEN(l) (__X02_ALIGN32(sizeof(struct cmsghdr)) + (l))
#define CMSG_FIRSTHDR(m) ((m)->msg_controllen >= sizeof(struct cmsghdr) ? (struct cmsghdr *)(m)->msg_control : (struct cmsghdr *)0)
#define CMSG_NXTHDR(m, c) \
	(((unsigned char *)(c) + __X02_ALIGN32((c)->cmsg_len) + __X02_ALIGN32(sizeof(struct cmsghdr)) > \
	  (unsigned char *)(m)->msg_control + (m)->msg_controllen) ? (struct cmsghdr *)0 : \
	 (struct cmsghdr *)((unsigned char *)(c) + __X02_ALIGN32((c)->cmsg_len)))
int socket(int, int, int);
int connect(int, const struct sockaddr *, socklen_t);
int setsockopt(int, int, int, const void *, socklen_t);
ssize_t sendmsg(int, const struct msghdr *, int);
ssize_t recvmsg(int, struct msghdr *, int);
