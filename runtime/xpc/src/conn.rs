//! Connections: clients of launchd-registered services, clients of anonymous listeners
//! (through an endpoint), listeners (named or anonymous) and the server-side peers they
//! accept. Single-threaded and poll-driven: Tirol has no libdispatch yet, so the caller
//! runs the event loop (`poll`, `accept`, `poll_reply`). The protocol follows Darling's
//! `connection.m`:
//!
//! - a client looks the service up (bootstrap `look_up2`) or takes the endpoint's send
//!   right as its *check-in port*;
//! - it makes two ports and sends a check-in message (id `w00t`, no XPC header) carrying
//!   the receive right of the first (`MOVE_RECEIVE`, it keeps a send right) and a send
//!   right to the second (`MAKE_SEND`, it keeps the receive right);
//! - the listener turns each check-in into a peer connection on those two ports;
//! - messages are id `0x10000000` with an `@XPC` body; a request expecting a reply
//!   carries a `MAKE_SEND_ONCE` reply right, answered with id `0x20000000`.
use crate::codec::{decode, encode, EncodeErr, Encoder};
use crate::msg::{self, is_dead, port_with_send, release, Received};
use crate::object::Dict;
use crate::wire::*;
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use tirol_mig::bootstrap;
use tirol_mig::port::Mach;
use tirol_mig::wire::*;

/// The error objects an event handler sees (`XPC_ERROR_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XpcError {
    /// `XPC_ERROR_CONNECTION_INVALID`: the connection cannot be used, ever (no such
    /// service, listener gone, cancelled).
    ConnectionInvalid,
    /// `XPC_ERROR_CONNECTION_INTERRUPTED`: the named service went away; a new message
    /// reconnects.
    ConnectionInterrupted,
    /// A Tirol gap reported as `T0 UNSUPPORTED <what>`, never as success.
    Unsupported(&'static str),
}

impl XpcError {
    /// The `XPCErrorDescription` string of the error dictionary.
    pub fn description(&self) -> &'static str {
        match self {
            XpcError::ConnectionInvalid => "Connection invalid",
            XpcError::ConnectionInterrupted => "Connection interrupted",
            XpcError::Unsupported(_) => "Unsupported",
        }
    }
}

impl From<EncodeErr> for XpcError {
    fn from(e: EncodeErr) -> Self {
        match e {
            EncodeErr::Unsupported(w) => XpcError::Unsupported(w),
            // xpc_dictionary_set_* refuses such keys before a message exists; treat as
            // a caller error that invalidates nothing.
            EncodeErr::Nul => XpcError::Unsupported("xpc_nul_in_key"),
        }
    }
}

/// A received message. If `reply` is held, the sender waits for an answer.
#[derive(Debug)]
pub struct Message {
    pub dict: Dict,
    /// The send-once reply right, or `PORT_NULL`.
    pub reply: u32,
    /// Rights the decoder did not hand to objects (already released).
    pub dropped_rights: usize,
}

#[derive(Debug)]
pub enum Event {
    Message(Message),
    Error(XpcError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// `xpc_connection_create_mach_service(name, _, 0)`.
    Named,
    /// `xpc_connection_create_from_endpoint`.
    FromEndpoint,
    /// A server-side peer accepted by a listener.
    Peer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Inactive,
    Active,
    Interrupted,
    Invalid,
}

#[derive(Debug)]
pub struct Connection {
    kind: Kind,
    state: State,
    name: Vec<u8>,
    checkin: u32,
    /// Send right to the peer's receive port.
    send: u32,
    /// Our receive right.
    recv: u32,
    events: VecDeque<Event>,
}

/// An outstanding request (`xpc_connection_send_message_with_reply`).
#[derive(Debug)]
pub struct Pending {
    port: u32,
}

impl Connection {
    /// `xpc_connection_create_mach_service(name, NULL, 0)`, not yet activated.
    pub fn mach_service(name: &[u8]) -> Connection {
        Connection::new(Kind::Named, name, PORT_NULL)
    }

    /// `xpc_connection_create_from_endpoint`: `endpoint` is a send right this task owns
    /// (from a received `Object::Endpoint`); the connection takes it.
    pub fn from_endpoint(endpoint: u32) -> Connection {
        Connection::new(Kind::FromEndpoint, b"", endpoint)
    }

    fn new(kind: Kind, name: &[u8], checkin: u32) -> Connection {
        Connection {
            kind,
            state: State::Inactive,
            name: name.to_vec(),
            checkin,
            send: PORT_NULL,
            recv: PORT_NULL,
            events: VecDeque::new(),
        }
    }

    pub fn is_invalid(&self) -> bool {
        self.state == State::Invalid
    }

    fn fail(&mut self, e: XpcError) {
        self.state = if e == XpcError::ConnectionInterrupted {
            State::Interrupted
        } else {
            State::Invalid
        };
        self.events.push_back(Event::Error(e));
    }

    /// `xpc_connection_activate` / first `resume`. `bootstrap` is the task's bootstrap
    /// send right, `mig_reply` its MIG reply port.
    pub fn activate<M: Mach>(&mut self, m: &mut M, bootstrap_port: u32, mig_reply: u32) {
        if self.state != State::Inactive && self.state != State::Interrupted {
            return;
        }
        if self.kind == Kind::Named {
            match bootstrap::look_up(m, bootstrap_port, mig_reply, &self.name) {
                Ok(p) => self.checkin = p,
                // Darling's set_lookup_invalidation: an unknown or refused name is a
                // connection that can never work.
                Err(_) => return self.fail(XpcError::ConnectionInvalid),
            }
        }
        if self.checkin == PORT_NULL || self.checkin == PORT_DEAD {
            return self.fail(XpcError::ConnectionInvalid);
        }
        self.checkin_now(m);
    }

    fn checkin_now<M: Mach>(&mut self, m: &mut M) {
        let Some(send) = port_with_send(m) else {
            return self.fail(XpcError::Unsupported("xpc_no_ports"));
        };
        let recv = m.reply_port();
        if recv == PORT_NULL {
            release(m, &[(send, PORT_RECEIVE), (send, PORT_SEND)]);
            return self.fail(XpcError::Unsupported("xpc_no_ports"));
        }
        let mut e = Encoder::bare();
        e.port(send, MOVE_RECEIVE);
        e.port(recv, MAKE_SEND);
        let ports = e.ports().expect("two dispositions, one port each");
        let kr = msg::send(
            m,
            self.checkin,
            COPY_SEND,
            PORT_NULL,
            0,
            ID_CHECKIN,
            &[],
            &ports,
        );
        if kr != MSG_SUCCESS {
            // The send was rolled back: we still hold both rights.
            release(
                m,
                &[
                    (send, PORT_RECEIVE),
                    (send, PORT_SEND),
                    (recv, PORT_RECEIVE),
                ],
            );
            let e = if self.kind == Kind::Named && kr != SEND_INVALID_DEST {
                XpcError::ConnectionInterrupted
            } else {
                XpcError::ConnectionInvalid
            };
            return self.fail(e);
        }
        self.send = send;
        self.recv = recv;
        self.state = State::Active;
    }

    /// Lost peer: a named service may come back (interrupted), anything else is over.
    fn lost(&mut self) -> XpcError {
        if self.kind == Kind::Named {
            XpcError::ConnectionInterrupted
        } else {
            XpcError::ConnectionInvalid
        }
    }

    fn drop_ports<M: Mach>(&mut self, m: &mut M) {
        release(m, &[(self.send, PORT_SEND), (self.recv, PORT_RECEIVE)]);
        self.send = PORT_NULL;
        self.recv = PORT_NULL;
    }

    fn ready<M: Mach>(
        &mut self,
        m: &mut M,
        bootstrap_port: u32,
        mig_reply: u32,
    ) -> Result<(), XpcError> {
        if self.state == State::Interrupted && self.kind == Kind::Named {
            // Darling reconnects with the next message.
            self.activate(m, bootstrap_port, mig_reply);
        }
        match self.state {
            State::Active => Ok(()),
            State::Inactive => Err(XpcError::ConnectionInvalid),
            State::Interrupted => Err(XpcError::ConnectionInterrupted),
            State::Invalid => Err(XpcError::ConnectionInvalid),
        }
    }

    fn send_raw<M: Mach>(&mut self, m: &mut M, d: &Dict, reply: u32) -> Result<(), XpcError> {
        let (payload, ports) = encode(d)?;
        let (local, ld) = if reply != PORT_NULL {
            (reply, MAKE_SEND_ONCE)
        } else {
            (PORT_NULL, 0)
        };
        let kr = msg::send(
            m, self.send, COPY_SEND, local, ld, ID_MESSAGE, &payload, &ports,
        );
        if kr == MSG_SUCCESS {
            return Ok(());
        }
        if kr == SEND_INVALID_DEST || is_dead(m, self.send) {
            let e = self.lost();
            self.drop_ports(m);
            self.fail(e);
            return Err(e);
        }
        Err(XpcError::Unsupported("xpc_send_failed"))
    }

    /// `xpc_connection_send_message`. Errors also arrive as events.
    pub fn send<M: Mach>(
        &mut self,
        m: &mut M,
        bs: u32,
        mig_reply: u32,
        d: &Dict,
    ) -> Result<(), XpcError> {
        self.ready(m, bs, mig_reply)?;
        self.send_raw(m, d, PORT_NULL)
    }

    /// `xpc_connection_send_message_with_reply`: a new reply port per request.
    pub fn send_with_reply<M: Mach>(
        &mut self,
        m: &mut M,
        bs: u32,
        mig_reply: u32,
        d: &Dict,
    ) -> Result<Pending, XpcError> {
        self.ready(m, bs, mig_reply)?;
        let port = m.reply_port();
        if port == PORT_NULL {
            return Err(XpcError::Unsupported("xpc_no_ports"));
        }
        match self.send_raw(m, d, port) {
            Ok(()) => Ok(Pending { port }),
            Err(e) => {
                m.mod_refs(port, RIGHT_RECEIVE, -1);
                Err(e)
            }
        }
    }

    /// Poll for the reply. `None`: not yet. A dead peer ends the wait with the
    /// connection's error (F04 has no send-once notifications, so this is found by asking).
    pub fn poll_reply<M: Mach>(
        &mut self,
        m: &mut M,
        p: &Pending,
    ) -> Option<Result<Dict, XpcError>> {
        match msg::recv(m, p.port) {
            Ok(r) => {
                let out = if r.id == ID_ASYNC_REPLY && r.ok {
                    take_dict(m, r).map(|x| x.dict)
                } else {
                    release(m, &r.rights());
                    Err(XpcError::ConnectionInvalid)
                };
                m.mod_refs(p.port, RIGHT_RECEIVE, -1);
                Some(out)
            }
            Err(_) if self.send == PORT_NULL || is_dead(m, self.send) => {
                m.mod_refs(p.port, RIGHT_RECEIVE, -1);
                let e = self.lost();
                if self.state == State::Active {
                    self.drop_ports(m);
                    self.fail(e);
                }
                Some(Err(e))
            }
            Err(_) => None,
        }
    }

    /// Run the event handler loop once: the next message or error, if any.
    pub fn poll<M: Mach>(&mut self, m: &mut M) -> Option<Event> {
        if let Some(e) = self.events.pop_front() {
            return Some(e);
        }
        if self.state != State::Active {
            return None;
        }
        match msg::recv(m, self.recv) {
            Ok(r) if r.id == ID_MESSAGE && r.ok => Some(match take_dict(m, r) {
                Ok(msg) => Event::Message(msg),
                Err(e) => Event::Error(e),
            }),
            Ok(r) => {
                // Darling logs a fault and destroys a non-message here.
                release(m, &r.rights());
                None
            }
            Err(_) => {
                if is_dead(m, self.send) {
                    let e = self.lost();
                    self.drop_ports(m);
                    self.fail(e);
                    return self.events.pop_front();
                }
                None
            }
        }
    }

    /// `xpc_dictionary_create_reply` + send: answer `msg` over its send-once right.
    pub fn reply<M: Mach>(
        &mut self,
        m: &mut M,
        msg: &mut Message,
        d: &Dict,
    ) -> Result<(), XpcError> {
        if msg.reply == PORT_NULL {
            return Err(XpcError::ConnectionInvalid);
        }
        let (payload, ports) = encode(d)?;
        let kr = msg::send(
            m,
            msg.reply,
            MOVE_SEND_ONCE,
            PORT_NULL,
            0,
            ID_ASYNC_REPLY,
            &payload,
            &ports,
        );
        if kr != MSG_SUCCESS {
            m.deallocate(msg.reply);
        }
        msg.reply = PORT_NULL;
        if kr == MSG_SUCCESS {
            Ok(())
        } else {
            Err(XpcError::ConnectionInvalid)
        }
    }

    /// `xpc_connection_cancel`: give up both ports; the peer sees its send right die.
    pub fn cancel<M: Mach>(&mut self, m: &mut M) {
        self.drop_ports(m);
        if self.checkin != PORT_NULL {
            m.deallocate(self.checkin);
            self.checkin = PORT_NULL;
        }
        if self.state != State::Invalid {
            self.state = State::Invalid;
            self.events
                .push_back(Event::Error(XpcError::ConnectionInvalid));
        }
    }
}

/// Decode a message body, releasing whatever rights no object took (all of them on error).
fn take_dict<M: Mach>(m: &mut M, r: Received) -> Result<Message, XpcError> {
    let (res, ports) = decode(&r.payload, r.ports);
    match res {
        Ok(dict) => {
            let left = ports.untaken();
            release(m, &left);
            let reply = if r.reply.held() && r.reply.ty == PORT_SEND_ONCE {
                r.reply.name
            } else {
                release(m, &[(r.reply.name, r.reply.ty)]);
                PORT_NULL
            };
            Ok(Message {
                dict,
                reply,
                dropped_rights: left.len(),
            })
        }
        Err(e) => {
            release(m, &ports.all());
            release(m, &[(r.reply.name, r.reply.ty)]);
            Err(match e {
                crate::codec::DecodeErr::Unsupported(w) => XpcError::Unsupported(w),
                _ => XpcError::ConnectionInvalid,
            })
        }
    }
}

/// A listener: named (`xpc_connection_create_mach_service(.., LISTENER)`, or `xpc_main`)
/// or anonymous (`xpc_connection_create(NULL, NULL)`).
#[derive(Debug)]
pub struct Listener {
    port: u32,
    anonymous: bool,
    /// Check-ins refused as malformed (Darling logs and drops them).
    pub refused: usize,
}

impl Listener {
    /// Check in with the bootstrap server for `name` and listen on its receive right.
    pub fn mach_service<M: Mach>(
        m: &mut M,
        bootstrap_port: u32,
        mig_reply: u32,
        name: &[u8],
    ) -> Result<Listener, i32> {
        let port = bootstrap::check_in(m, bootstrap_port, mig_reply, name)?;
        Ok(Listener {
            port,
            anonymous: false,
            refused: 0,
        })
    }

    /// An anonymous listener: a fresh port with a send right to hand out as endpoints.
    pub fn anonymous<M: Mach>(m: &mut M) -> Option<Listener> {
        Some(Listener {
            port: port_with_send(m)?,
            anonymous: true,
            refused: 0,
        })
    }

    /// `xpc_endpoint_create`: the send right to put in a message (copied on send).
    pub fn endpoint(&self) -> Option<crate::Object> {
        self.anonymous.then_some(crate::Object::Endpoint(self.port))
    }

    /// Take the next check-in, if any, as a new peer connection.
    pub fn accept<M: Mach>(&mut self, m: &mut M) -> Option<Connection> {
        loop {
            let r = msg::recv(m, self.port).ok()?;
            let mut ports = r.ports.clone();
            let send = ports.take(PORT_SEND);
            let recv = ports.take(PORT_RECEIVE);
            let extra = ports.untaken();
            match (
                r.id == ID_CHECKIN && r.ok && extra.is_empty() && !r.reply.held(),
                send,
                recv,
            ) {
                (true, Some(send), Some(recv)) => {
                    return Some(Connection {
                        kind: Kind::Peer,
                        state: State::Active,
                        name: Vec::new(),
                        checkin: PORT_NULL,
                        send,
                        recv,
                        events: VecDeque::new(),
                    })
                }
                _ => {
                    release(m, &r.rights());
                    self.refused += 1;
                }
            }
        }
    }

    /// `xpc_connection_cancel` on the listener: drop the port (and, for an anonymous
    /// listener, its send right). Clients of its endpoints then fail with INVALID.
    pub fn cancel<M: Mach>(self, m: &mut M) {
        if self.anonymous {
            m.deallocate(self.port);
        }
        m.mod_refs(self.port, RIGHT_RECEIVE, -1);
    }
}

/// `xpc_connection_send_message_with_reply_sync`, for callers that can run the peer in
/// between (tests, or a future blocking receive once the scheduler exists).
pub fn wait_reply<M: Mach>(
    c: &mut Connection,
    m: &mut M,
    p: &Pending,
    mut step: impl FnMut(),
) -> Result<Dict, XpcError> {
    for _ in 0..64 {
        if let Some(r) = c.poll_reply(m, p) {
            return r;
        }
        step();
    }
    Err(XpcError::Unsupported("xpc_reply_timeout"))
}

/// The rights a connection holds, for leak audits in tests.
impl Connection {
    pub fn ports(&self) -> (u32, u32) {
        (self.send, self.recv)
    }
}
