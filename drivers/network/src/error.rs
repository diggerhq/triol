//! Errors. One enum for the loopback sockets, the segment endpoint and the resolver.

/// A network failure. [`NetError::darwin_errno`] gives the BSD errno a syscall layer (K06)
/// would return; resolver failures have none (they are `EAI_*` codes in libc).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetError {
    /// Networking is disabled by policy (the default).
    NetDown,
    /// The destination is outside what the policy allows. No frame was sent.
    Denied,
    /// The local address is already bound.
    AddrInUse,
    /// The local address is not one this stack owns.
    AddrNotAvail,
    /// No listener at the destination.
    ConnRefused,
    /// The peer closed with unread data, or the listener went away.
    ConnReset,
    /// The socket is not connected.
    NotConn,
    /// The socket is already connected or listening.
    IsConn,
    /// Write after this side shut down writing, or after the peer stopped reading.
    Pipe,
    /// Nothing can be done now and no timeout is set (or the socket is non-blocking).
    WouldBlock,
    /// The timeout expired.
    TimedOut,
    /// A bad argument or a call in the wrong state.
    Invalid,
    /// Not a live socket handle.
    BadSocket,
    /// No free socket slot.
    TooMany,
    /// Datagram larger than the stack carries.
    MsgSize,
    /// The route exists but this stack does not carry it (for example streams on the segment;
    /// that is K06).
    Unsupported,
    /// DNS: the name does not exist (NXDOMAIN).
    NameNotFound,
    /// DNS: the server failed (SERVFAIL or another error code).
    ServerFailure,
    /// DNS: the answer is malformed or does not match the question.
    BadResponse,
    /// The NIC failed and needs a reset.
    NicFault,
}

impl NetError {
    /// BSD errno values as in Darwin's public `<sys/errno.h>`. `None` for resolver errors.
    pub fn darwin_errno(self) -> Option<i32> {
        Some(match self {
            NetError::NetDown => 50,      // ENETDOWN
            NetError::Denied => 51,       // ENETUNREACH: no route outside the fixtures
            NetError::AddrInUse => 48,    // EADDRINUSE
            NetError::AddrNotAvail => 49, // EADDRNOTAVAIL
            NetError::ConnRefused => 61,  // ECONNREFUSED
            NetError::ConnReset => 54,    // ECONNRESET
            NetError::NotConn => 57,      // ENOTCONN
            NetError::IsConn => 56,       // EISCONN
            NetError::Pipe => 32,         // EPIPE
            NetError::WouldBlock => 35,   // EAGAIN
            NetError::TimedOut => 60,     // ETIMEDOUT
            NetError::Invalid => 22,      // EINVAL
            NetError::BadSocket => 9,     // EBADF
            NetError::TooMany => 24,      // EMFILE
            NetError::MsgSize => 40,      // EMSGSIZE
            NetError::Unsupported => 102, // EOPNOTSUPP
            NetError::NicFault => 5,      // EIO
            NetError::NameNotFound | NetError::ServerFailure | NetError::BadResponse => {
                return None
            }
        })
    }
}
