//! VMBus connection: initiate-contact, channel offers, GPADLs, open/close, channel I/O.

use crate::abi::*;
use crate::hv::{self, Synic};
use crate::mem::{get_u16, get_u32, put_u16, put_u32, put_u64, Platform, Region};
use crate::ring::{Packet, RecvError, Ring, RingError, SendError};
use crate::{Discovery, Error, POLL_LIMIT};

pub const MAX_OFFERS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Storage,
    Network,
    Ide,
    Heartbeat,
    Shutdown,
    TimeSync,
    Kvp,
    Other,
}

impl Class {
    pub fn of(if_type: &[u8; 16]) -> Class {
        match *if_type {
            GUID_SCSI => Class::Storage,
            GUID_NET => Class::Network,
            GUID_IDE => Class::Ide,
            GUID_HEARTBEAT => Class::Heartbeat,
            GUID_SHUTDOWN => Class::Shutdown,
            GUID_TIMESYNC => Class::TimeSync,
            GUID_KVP => Class::Kvp,
            _ => Class::Other,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Class::Storage => "storage",
            Class::Network => "network",
            Class::Ide => "ide",
            Class::Heartbeat => "heartbeat",
            Class::Shutdown => "shutdown",
            Class::TimeSync => "timesync",
            Class::Kvp => "kvp",
            Class::Other => "other",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    pub if_type: [u8; 16],
    pub if_instance: [u8; 16],
    pub class: Class,
    pub child_relid: u32,
    pub connection_id: u32,
    pub sub_channel_index: u16,
    pub flags: u16,
    pub monitor_id: u8,
    pub monitor_allocated: bool,
    pub dedicated_interrupt: bool,
    pub rescinded: bool,
}

/// A parsed channel message.
#[derive(Clone, Copy, Debug)]
pub enum Msg {
    Offer(Offer),
    Rescind(u32),
    AllOffersDelivered,
    OpenResult {
        relid: u32,
        openid: u32,
        status: u32,
    },
    GpadlCreated {
        relid: u32,
        gpadl: u32,
        status: u32,
    },
    GpadlTorndown {
        gpadl: u32,
    },
    VersionResponse {
        supported: bool,
        state: u8,
        msg_conn_id: u32,
    },
    UnloadResponse,
}

/// Decode a channel message from a SynIC payload. Lengths are checked per type.
pub fn parse(b: &[u8]) -> Result<Msg, Error> {
    if b.len() < 8 {
        return Err(Error::BadMessage("short header"));
    }
    let t = get_u32(b, 0);
    let need = |n: usize| {
        if b.len() < n {
            Err(Error::BadMessage("short body"))
        } else {
            Ok(())
        }
    };
    match t {
        CHMSG_OFFER_CHANNEL => {
            need(OFFER_LEN)?;
            let mut if_type = [0u8; 16];
            let mut if_instance = [0u8; 16];
            if_type.copy_from_slice(&b[OFFER_IF_TYPE..OFFER_IF_TYPE + 16]);
            if_instance.copy_from_slice(&b[OFFER_IF_INSTANCE..OFFER_IF_INSTANCE + 16]);
            Ok(Msg::Offer(Offer {
                class: Class::of(&if_type),
                if_type,
                if_instance,
                child_relid: get_u32(b, OFFER_CHILD_RELID),
                connection_id: get_u32(b, OFFER_CONNECTION_ID),
                sub_channel_index: get_u16(b, OFFER_SUBCHANNEL),
                flags: get_u16(b, OFFER_FLAGS),
                monitor_id: b[OFFER_MONITOR_ID],
                monitor_allocated: b[OFFER_MONITOR_ALLOCATED] & 1 != 0,
                dedicated_interrupt: get_u16(b, OFFER_DEDICATED_INT) & 1 != 0,
                rescinded: false,
            }))
        }
        CHMSG_RESCIND_OFFER => {
            need(RELID_MSG_LEN)?;
            Ok(Msg::Rescind(get_u32(b, RELID_AT)))
        }
        CHMSG_ALL_OFFERS_DELIVERED => Ok(Msg::AllOffersDelivered),
        CHMSG_OPEN_CHANNEL_RESULT => {
            need(OR_LEN)?;
            Ok(Msg::OpenResult {
                relid: get_u32(b, OR_RELID),
                openid: get_u32(b, OR_OPENID),
                status: get_u32(b, OR_STATUS),
            })
        }
        CHMSG_GPADL_CREATED => {
            need(GC_LEN)?;
            Ok(Msg::GpadlCreated {
                relid: get_u32(b, GC_RELID),
                gpadl: get_u32(b, GC_GPADL),
                status: get_u32(b, GC_STATUS),
            })
        }
        CHMSG_GPADL_TORNDOWN => {
            need(GTD_LEN)?;
            Ok(Msg::GpadlTorndown {
                gpadl: get_u32(b, GTD_GPADL),
            })
        }
        CHMSG_VERSION_RESPONSE => {
            need(VR_LEN)?;
            Ok(Msg::VersionResponse {
                supported: b[VR_SUPPORTED] != 0,
                state: b[VR_CONNECTION_STATE],
                msg_conn_id: get_u32(b, VR_MSG_CONN_ID),
            })
        }
        CHMSG_UNLOAD_RESPONSE => Ok(Msg::UnloadResponse),
        // Guest-to-host types arriving at the guest, and host-to-guest types this ticket
        // does not implement (ModifyChannel responses, TL connect results, ...).
        t if t <= CHMSG_MAX_KNOWN && t != 0 => Err(Error::Unsupported("chmsg")),
        t => Err(Error::UnknownChannelMessage(t)),
    }
}

/// Counters a run reports; rejected messages never change any other state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub messages: u32,
    pub rejected: u32,
    pub last_reject: Option<Error>,
}

pub struct Vmbus<P: Platform> {
    pub p: P,
    synic: Synic,
    post: Region,
    monitor: Region,
    pub version: u32,
    pub msg_conn_id: u32,
    offers: [Option<Offer>; MAX_OFFERS],
    offers_done: bool,
    next_gpadl: u32,
    next_openid: u32,
    pub stats: Stats,
}

pub struct Channel {
    pub relid: u32,
    pub connection_id: u32,
    pub gpadl: u32,
    /// Guest to host.
    pub out: Ring,
    /// Host to guest.
    pub inb: Ring,
    pub broken: Option<RingError>,
    region: Region,
    send_pages: u32,
}

impl<P: Platform> Vmbus<P> {
    /// Detect Hyper-V, enable the SynIC and complete initiate-contact with the newest
    /// protocol version the host accepts.
    pub fn connect(mut p: P, disc: &Discovery) -> Result<Self, Error> {
        hv::detect(&mut p).map_err(|(_, e)| e)?;
        let synic = Synic::enable(&mut p, disc.vmbus_intid)?;
        let post = p.alloc(1).ok_or(Error::NoMemory)?;
        let monitor = p.alloc(2).ok_or(Error::NoMemory)?;
        let mut bus = Vmbus {
            p,
            synic,
            post,
            monitor,
            version: 0,
            msg_conn_id: VMBUS_CONNECTION_ID_4,
            offers: [None; MAX_OFFERS],
            offers_done: false,
            next_gpadl: 0xe1e1_0000,
            next_openid: 1,
            stats: Stats::default(),
        };
        for v in VERSIONS {
            let mut m = [0u8; IC_LEN];
            put_u32(&mut m, 0, CHMSG_INITIATE_CONTACT);
            put_u32(&mut m, IC_VERSION, v);
            put_u32(&mut m, IC_TARGET_VCPU, 0);
            m[IC_MSG_SINT] = VMBUS_SINT;
            m[IC_MSG_VTL] = 0;
            put_u64(&mut m, IC_MONITOR1, bus.monitor.gpa());
            put_u64(&mut m, IC_MONITOR2, bus.monitor.gpa() + PAGE as u64);
            bus.post_msg(VMBUS_CONNECTION_ID_4, &m)?;
            let r = bus.wait(|m| matches!(m, Msg::VersionResponse { .. }))?;
            if let Msg::VersionResponse {
                supported: true,
                msg_conn_id,
                ..
            } = r
            {
                bus.version = v;
                bus.msg_conn_id = msg_conn_id;
                return Ok(bus);
            }
        }
        Err(Error::VersionRejected)
    }

    fn post_msg(&mut self, conn: u32, m: &[u8]) -> Result<(), Error> {
        let post = self.post;
        hv::post_message(&mut self.p, &post, conn, m)
    }

    /// Take and handle one message, if any. Offers and rescinds update the offer table;
    /// anything else is returned. Rejected messages are counted and reported as errors.
    pub fn poll(&mut self) -> Result<Option<Msg>, Error> {
        let m = match self.synic.take(&mut self.p) {
            Ok(None) => return Ok(None),
            Ok(Some(m)) => m,
            Err(e) => return Err(self.reject(e)),
        };
        self.stats.messages += 1;
        let msg = match parse(&m.payload[..m.len]) {
            Ok(x) => x,
            Err(e) => return Err(self.reject(e)),
        };
        match msg {
            Msg::Offer(o) => {
                if self
                    .offers
                    .iter()
                    .flatten()
                    .any(|x| x.child_relid == o.child_relid)
                {
                    return Err(self.reject(Error::BadMessage("duplicate relid")));
                }
                match self.offers.iter_mut().find(|s| s.is_none()) {
                    Some(slot) => *slot = Some(o),
                    None => return Err(self.reject(Error::TooManyOffers)),
                }
            }
            Msg::Rescind(relid) => {
                if let Some(o) = self
                    .offers
                    .iter_mut()
                    .flatten()
                    .find(|o| o.child_relid == relid)
                {
                    o.rescinded = true;
                }
            }
            Msg::AllOffersDelivered => self.offers_done = true,
            _ => {}
        }
        Ok(Some(msg))
    }

    fn reject(&mut self, e: Error) -> Error {
        self.stats.rejected += 1;
        self.stats.last_reject = Some(e);
        e
    }

    /// Poll until a message matching `want` arrives. Rejected messages are skipped: they are
    /// counted in `stats` and cannot change connection or channel state.
    fn wait(&mut self, want: impl Fn(&Msg) -> bool) -> Result<Msg, Error> {
        for _ in 0..POLL_LIMIT {
            match self.poll() {
                Ok(Some(m)) if want(&m) => return Ok(m),
                Ok(Some(_)) | Err(_) => {}
                Ok(None) => self.p.relax(),
            }
        }
        Err(Error::Timeout("vmbus message"))
    }

    /// RequestOffers, then collect offers until AllOffersDelivered.
    pub fn request_offers(&mut self) -> Result<&[Option<Offer>], Error> {
        let mut m = [0u8; 8];
        put_u32(&mut m, 0, CHMSG_REQUEST_OFFERS);
        self.post_msg(self.msg_conn_id, &m)?;
        self.wait(|m| matches!(m, Msg::AllOffersDelivered))?;
        Ok(&self.offers)
    }

    pub fn offers(&self) -> impl Iterator<Item = &Offer> {
        self.offers.iter().flatten()
    }
    pub fn offers_complete(&self) -> bool {
        self.offers_done
    }
    pub fn find(&self, class: Class) -> Option<Offer> {
        self.offers()
            .find(|o| o.class == class && !o.rescinded && o.sub_channel_index == 0)
            .copied()
    }

    /// Describe `region` to the host as a GPADL for channel `relid`.
    pub fn create_gpadl(&mut self, relid: u32, region: &Region) -> Result<u32, Error> {
        let gpadl = self.next_gpadl;
        self.next_gpadl += 1;
        let pages = region.pages();
        let pfn0 = region.gpa() / PAGE as u64;
        let mut m = [0u8; HV_MESSAGE_PAYLOAD];
        put_u32(&mut m, 0, CHMSG_GPADL_HEADER);
        put_u32(&mut m, GH_RELID, relid);
        put_u32(&mut m, GH_GPADL, gpadl);
        put_u16(&mut m, GH_RANGE_BUFLEN, (8 + 8 * pages) as u16);
        put_u16(&mut m, GH_RANGE_COUNT, 1);
        put_u32(&mut m, GH_BYTE_COUNT, region.len() as u32);
        put_u32(&mut m, GH_BYTE_OFFSET, 0);
        let first = pages.min(GH_MAX_PFNS);
        for i in 0..first {
            put_u64(&mut m, GH_PFN + 8 * i, pfn0 + i as u64);
        }
        self.post_msg(self.msg_conn_id, &m[..GH_PFN + 8 * first])?;
        let mut done = first;
        let mut msgnum = 0;
        while done < pages {
            let n = (pages - done).min(GB_MAX_PFNS);
            let mut b = [0u8; HV_MESSAGE_PAYLOAD];
            put_u32(&mut b, 0, CHMSG_GPADL_BODY);
            put_u32(&mut b, GB_MSGNUM, msgnum);
            put_u32(&mut b, GB_GPADL, gpadl);
            for i in 0..n {
                put_u64(&mut b, GB_PFN + 8 * i, pfn0 + (done + i) as u64);
            }
            self.post_msg(self.msg_conn_id, &b[..GB_PFN + 8 * n])?;
            done += n;
            msgnum += 1;
        }
        let r = self.wait(|m| matches!(m, Msg::GpadlCreated { gpadl: g, .. } if *g == gpadl))?;
        match r {
            Msg::GpadlCreated { status: 0, .. } => Ok(gpadl),
            Msg::GpadlCreated { status, .. } => Err(Error::GpadlFailed(status)),
            _ => unreachable!(),
        }
    }

    pub fn teardown_gpadl(&mut self, relid: u32, gpadl: u32) -> Result<(), Error> {
        let mut m = [0u8; GT_LEN];
        put_u32(&mut m, 0, CHMSG_GPADL_TEARDOWN);
        put_u32(&mut m, GC_RELID, relid);
        put_u32(&mut m, GC_GPADL, gpadl);
        self.post_msg(self.msg_conn_id, &m)?;
        self.wait(|m| matches!(m, Msg::GpadlTorndown { gpadl: g } if *g == gpadl))?;
        Ok(())
    }

    /// Open `offer` with `send_pages`/`recv_pages` data pages per direction.
    pub fn open(
        &mut self,
        offer: &Offer,
        send_pages: usize,
        recv_pages: usize,
    ) -> Result<Channel, Error> {
        if offer.rescinded {
            return Err(Error::OfferNotFound);
        }
        let sp = send_pages + 1;
        let rp = recv_pages + 1;
        let region = self.p.alloc(sp + rp).ok_or(Error::NoMemory)?;
        let gpadl = self.create_gpadl(offer.child_relid, &region)?;
        let openid = self.next_openid;
        self.next_openid += 1;
        let mut m = [0u8; OC_LEN];
        put_u32(&mut m, 0, CHMSG_OPEN_CHANNEL);
        put_u32(&mut m, OC_RELID, offer.child_relid);
        put_u32(&mut m, OC_OPENID, openid);
        put_u32(&mut m, OC_GPADL, gpadl);
        put_u32(&mut m, OC_TARGET_VP, 0);
        put_u32(&mut m, OC_DOWNSTREAM_OFFSET, sp as u32);
        self.post_msg(self.msg_conn_id, &m)?;
        let relid = offer.child_relid;
        let r = self.wait(
            |m| matches!(m, Msg::OpenResult { relid: r, openid: o, .. } if *r == relid && *o == openid),
        )?;
        if let Msg::OpenResult { status, .. } = r {
            if status != 0 {
                return Err(Error::OpenFailed(status));
            }
        }
        Ok(Channel {
            relid,
            connection_id: offer.connection_id,
            gpadl,
            out: Ring::new(region.slice(0, sp * PAGE)),
            inb: Ring::new(region.slice(sp * PAGE, rp * PAGE)),
            broken: None,
            region,
            send_pages: sp as u32,
        })
    }

    /// CloseChannel, then tear down the ring GPADL.
    pub fn close(&mut self, ch: Channel) -> Result<(), Error> {
        let mut m = [0u8; RELID_MSG_LEN];
        put_u32(&mut m, 0, CHMSG_CLOSE_CHANNEL);
        put_u32(&mut m, RELID_AT, ch.relid);
        self.post_msg(self.msg_conn_id, &m)?;
        self.teardown_gpadl(ch.relid, ch.gpadl)
    }

    /// Send one in-band packet on `ch` and signal the host.
    pub fn send(
        &mut self,
        ch: &mut Channel,
        trans_id: u64,
        payload: &[u8],
        want_completion: bool,
    ) -> Result<(), Error> {
        if let Some(e) = ch.broken {
            return Err(Error::ChannelBroken(e));
        }
        let flags = if want_completion {
            PKT_FLAG_COMPLETION_REQUESTED
        } else {
            0
        };
        self.push(ch, PKT_DATA_INBAND, flags, trans_id, &[], payload)
    }

    /// Send one GPA_DIRECT packet (type 9) on `ch`: a single range of `byte_count` bytes
    /// starting `byte_offset` into page `pfns[0]`, then the in-band `payload`. A completion is
    /// always requested. The page count must be exactly what the range spans, or the call is
    /// refused before the ring is touched.
    pub fn send_gpa_direct(
        &mut self,
        ch: &mut Channel,
        trans_id: u64,
        byte_offset: u32,
        byte_count: u32,
        pfns: &[u64],
        payload: &[u8],
    ) -> Result<(), Error> {
        if let Some(e) = ch.broken {
            return Err(Error::ChannelBroken(e));
        }
        if byte_count == 0 || byte_offset as usize >= PAGE {
            return Err(Error::BadArgument("gpa range"));
        }
        let spans = (byte_offset as usize + byte_count as usize).div_ceil(PAGE);
        if pfns.is_empty() || pfns.len() > GPA_MAX_PFNS {
            return Err(Error::BadArgument("pfn count"));
        }
        if cfg!(not(feature = "no-pfn-check")) && pfns.len() != spans {
            return Err(Error::BadArgument("pfn count"));
        }
        let mut head = [0u8; GPA_RANGE_HEAD_LEN + 8 * GPA_MAX_PFNS];
        put_u32(&mut head, 4, 1);
        put_u32(&mut head, 8, byte_count);
        put_u32(&mut head, 12, byte_offset);
        for (i, pfn) in pfns.iter().enumerate() {
            put_u64(&mut head, GPA_RANGE_HEAD_LEN + 8 * i, *pfn);
        }
        let head = &head[..GPA_RANGE_HEAD_LEN + 8 * pfns.len()];
        self.push(
            ch,
            PKT_DATA_GPA_DIRECT,
            PKT_FLAG_COMPLETION_REQUESTED,
            trans_id,
            head,
            payload,
        )
    }

    fn push(
        &mut self,
        ch: &mut Channel,
        kind: u16,
        flags: u16,
        trans_id: u64,
        head: &[u8],
        payload: &[u8],
    ) -> Result<(), Error> {
        match ch
            .out
            .send_with_header(kind, flags, trans_id, head, payload)
        {
            Ok(()) => {}
            Err(SendError::Ring(e)) => {
                ch.broken = Some(e);
                return Err(Error::Ring(e));
            }
            Err(SendError::Full) => return Err(Error::RingFull),
            Err(SendError::TooLarge) => return Err(Error::BadMessage("packet too large")),
        }
        if !ch.out.interrupt_masked() {
            hv::signal_event(&mut self.p, ch.connection_id)?;
        }
        Ok(())
    }

    /// Receive one packet from `ch`. A corrupted ring marks only `ch` broken.
    pub fn recv(&mut self, ch: &mut Channel, buf: &mut [u8]) -> Result<Option<Packet>, Error> {
        if let Some(e) = ch.broken {
            return Err(Error::ChannelBroken(e));
        }
        match ch.inb.recv(buf) {
            Ok(p) => Ok(p),
            Err(RecvError::BufferTooSmall(n)) => Err(Error::BufferTooSmall(n)),
            Err(RecvError::Ring(e)) => {
                ch.broken = Some(e);
                Err(self.reject(Error::Ring(e)))
            }
        }
    }
}

impl Channel {
    pub fn region(&self) -> &Region {
        &self.region
    }
    pub fn send_pages(&self) -> u32 {
        self.send_pages
    }
}
