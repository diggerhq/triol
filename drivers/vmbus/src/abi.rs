//! Interface facts: numbers and byte layouts of the Arm64 Hyper-V hypercall interface, the
//! SynIC and the VMBus channel protocol. Sources are recorded in PROVENANCE.json; every value
//! here is an interface fact, not code. Values marked `CONFIRM` are checked first on the
//! Azure capture.

// ---- SMCCC / hypercall entry -------------------------------------------------------------

/// SMCCC 1.1 "Vendor-specific hypervisor service call UID" query (fast, 32-bit, owner 6).
pub const SMCCC_VENDOR_HYP_CALL_UID: u64 = 0x8600_ff01;
/// Hyper-V hypercall function id: SMCCC standard call, 64-bit, owner 6 (vendor hypervisor),
/// function 1. x1 carries the TLFS hypercall control word.
pub const HV_FUNC_ID: u64 = 0x4600_0001;
/// UID words (w0..w3) returned for Hyper-V by the UID query. CONFIRM on Azure.
pub const HYPERV_UID: [u32; 4] = [0x4d32_ba58, 0xcd24_4764, 0x8eef_6c75, 0x1659_7024];
/// SMCCC / PSCI NOT_SUPPORTED, as returned in x0 by a hypervisor without the service.
pub const SMCCC_NOT_SUPPORTED: u64 = u64::MAX; // -1

// Hypercall control word (TLFS "Hypercall Inputs").
pub const HVCALL_GET_VP_REGISTERS: u64 = 0x0050;
pub const HVCALL_SET_VP_REGISTERS: u64 = 0x0051;
pub const HVCALL_POST_MESSAGE: u64 = 0x005c;
pub const HVCALL_SIGNAL_EVENT: u64 = 0x005d;
pub const HV_CONTROL_FAST: u64 = 1 << 16;
pub const HV_CONTROL_REP_COUNT_1: u64 = 1 << 32;

pub const HV_PARTITION_ID_SELF: u64 = u64::MAX;
pub const HV_VP_INDEX_SELF: u64 = 0xffff_fffe;

// Hypercall result (x0): status in bits 15:0.
pub const HV_STATUS_SUCCESS: u16 = 0x0000;
pub const HV_STATUS_INVALID_HYPERCALL_CODE: u16 = 0x0002;
pub const HV_STATUS_INVALID_PARAMETER: u16 = 0x0005;
pub const HV_STATUS_INSUFFICIENT_BUFFERS: u16 = 0x0013;

// ---- Arm64 synthetic registers (TLFS register names, Arm64 numbering) ----------------------

pub const HV_REG_GUEST_OS_ID: u32 = 0x0009_0002;
pub const HV_REG_VP_INDEX: u32 = 0x0009_0003;
pub const HV_REG_SINT0: u32 = 0x000a_0000;
pub const HV_REG_SCONTROL: u32 = 0x000a_0010;
pub const HV_REG_SVERSION: u32 = 0x000a_0011;
pub const HV_REG_SIEFP: u32 = 0x000a_0012;
pub const HV_REG_SIMP: u32 = 0x000a_0013;
pub const HV_REG_EOM: u32 = 0x000a_0014;

/// Guest OS id: bit 63 = open source, bits 62:56 = OS type, 55:48 vendor-specific,
/// 47:16 kernel version, 15:0 build. Tirol uses OS type 0x7f ("other"). CONFIRM on Azure
/// that the value is accepted.
pub const TIROL_GUEST_OS_ID: u64 = (1 << 63) | (0x7f << 56) | (0x0001 << 16);

pub const SIMP_ENABLE: u64 = 1;
pub const SIEFP_ENABLE: u64 = 1;
pub const SCONTROL_ENABLE: u64 = 1;
pub const SINT_MASKED: u64 = 1 << 16;
pub const SINT_AUTO_EOI: u64 = 1 << 17;

// ---- SynIC message page ------------------------------------------------------------------

pub const PAGE: usize = 4096;
pub const SINT_COUNT: usize = 16;
pub const HV_MESSAGE_SIZE: usize = 256;
pub const HV_MESSAGE_PAYLOAD: usize = 240;
/// Offsets inside one 256-byte message slot.
pub const MSG_TYPE: usize = 0;
pub const MSG_PAYLOAD_SIZE: usize = 4;
pub const MSG_FLAGS: usize = 5;
pub const MSG_PAYLOAD: usize = 16;
pub const MSG_FLAG_PENDING: u8 = 1;
pub const HVMSG_NONE: u32 = 0;
/// SynIC message type used for VMBus channel messages (both directions).
pub const HVMSG_VMBUS: u32 = 1;

/// SINT used for VMBus messages.
pub const VMBUS_SINT: u8 = 2;
/// Connection id for InitiateContact with protocol 5.0 and later.
pub const VMBUS_CONNECTION_ID_4: u32 = 4;

// PostMessage input page layout.
pub const POST_CONNECTION_ID: usize = 0;
pub const POST_MESSAGE_TYPE: usize = 8;
pub const POST_PAYLOAD_SIZE: usize = 12;
pub const POST_PAYLOAD: usize = 16;

// ---- VMBus channel messages --------------------------------------------------------------

pub const CHMSG_OFFER_CHANNEL: u32 = 1;
pub const CHMSG_RESCIND_OFFER: u32 = 2;
pub const CHMSG_REQUEST_OFFERS: u32 = 3;
pub const CHMSG_ALL_OFFERS_DELIVERED: u32 = 4;
pub const CHMSG_OPEN_CHANNEL: u32 = 5;
pub const CHMSG_OPEN_CHANNEL_RESULT: u32 = 6;
pub const CHMSG_CLOSE_CHANNEL: u32 = 7;
pub const CHMSG_GPADL_HEADER: u32 = 8;
pub const CHMSG_GPADL_BODY: u32 = 9;
pub const CHMSG_GPADL_CREATED: u32 = 10;
pub const CHMSG_GPADL_TEARDOWN: u32 = 11;
pub const CHMSG_GPADL_TORNDOWN: u32 = 12;
pub const CHMSG_RELID_RELEASED: u32 = 13;
pub const CHMSG_INITIATE_CONTACT: u32 = 14;
pub const CHMSG_VERSION_RESPONSE: u32 = 15;
pub const CHMSG_UNLOAD: u32 = 16;
pub const CHMSG_UNLOAD_RESPONSE: u32 = 17;
/// Highest channel message type this driver recognises (ModifyChannel and later are
/// recognised only to be reported as unsupported).
pub const CHMSG_MAX_KNOWN: u32 = 24;

pub const fn version(major: u32, minor: u32) -> u32 {
    (major << 16) | minor
}
/// Protocol versions tried, newest first. Arm64 guests need 5.0 or later.
pub const VERSIONS: [u32; 4] = [version(5, 3), version(5, 2), version(5, 1), version(5, 0)];

// InitiateContact (40 bytes).
pub const IC_VERSION: usize = 8;
pub const IC_TARGET_VCPU: usize = 12;
pub const IC_MSG_SINT: usize = 16;
pub const IC_MSG_VTL: usize = 17;
pub const IC_MONITOR1: usize = 24;
pub const IC_MONITOR2: usize = 32;
pub const IC_LEN: usize = 40;

// VersionResponse.
pub const VR_SUPPORTED: usize = 8;
pub const VR_CONNECTION_STATE: usize = 9;
pub const VR_MSG_CONN_ID: usize = 12;
pub const VR_LEN: usize = 16;

// OfferChannel (196 bytes).
pub const OFFER_IF_TYPE: usize = 8;
pub const OFFER_IF_INSTANCE: usize = 24;
pub const OFFER_FLAGS: usize = 56;
pub const OFFER_MMIO_MB: usize = 58;
pub const OFFER_SUBCHANNEL: usize = 180;
pub const OFFER_CHILD_RELID: usize = 184;
pub const OFFER_MONITOR_ID: usize = 188;
pub const OFFER_MONITOR_ALLOCATED: usize = 189;
pub const OFFER_DEDICATED_INT: usize = 190;
pub const OFFER_CONNECTION_ID: usize = 192;
pub const OFFER_LEN: usize = 196;

// RescindOffer / RelidReleased / CloseChannel: relid at 8.
pub const RELID_AT: usize = 8;
pub const RELID_MSG_LEN: usize = 12;

// GPADL header: relid, gpadl, range_buflen (u16), rangecount (u16), then one range
// { byte_count u32, byte_offset u32, pfn[] u64 }.
pub const GH_RELID: usize = 8;
pub const GH_GPADL: usize = 12;
pub const GH_RANGE_BUFLEN: usize = 16;
pub const GH_RANGE_COUNT: usize = 18;
pub const GH_BYTE_COUNT: usize = 20;
pub const GH_BYTE_OFFSET: usize = 24;
pub const GH_PFN: usize = 28;
pub const GH_MAX_PFNS: usize = (HV_MESSAGE_PAYLOAD - GH_PFN) / 8; // 26
                                                                  // GPADL body: msgnumber, gpadl, pfn[].
pub const GB_MSGNUM: usize = 8;
pub const GB_GPADL: usize = 12;
pub const GB_PFN: usize = 16;
pub const GB_MAX_PFNS: usize = (HV_MESSAGE_PAYLOAD - GB_PFN) / 8; // 28
                                                                  // GPADL created: relid, gpadl, status. Teardown: relid, gpadl. Torndown: gpadl.
pub const GC_RELID: usize = 8;
pub const GC_GPADL: usize = 12;
pub const GC_STATUS: usize = 16;
pub const GC_LEN: usize = 20;
pub const GT_LEN: usize = 16;
pub const GTD_GPADL: usize = 8;
pub const GTD_LEN: usize = 12;

// OpenChannel (148 bytes) and its result (20 bytes).
pub const OC_RELID: usize = 8;
pub const OC_OPENID: usize = 12;
pub const OC_GPADL: usize = 16;
pub const OC_TARGET_VP: usize = 20;
pub const OC_DOWNSTREAM_OFFSET: usize = 24;
pub const OC_USERDATA: usize = 28;
pub const OC_LEN: usize = 148;
pub const OR_RELID: usize = 8;
pub const OR_OPENID: usize = 12;
pub const OR_STATUS: usize = 16;
pub const OR_LEN: usize = 20;

// ---- Ring buffers ------------------------------------------------------------------------

/// Control page offsets (the first page of each ring).
pub const RING_WRITE_INDEX: usize = 0;
pub const RING_READ_INDEX: usize = 4;
pub const RING_INTERRUPT_MASK: usize = 8;
pub const RING_PENDING_SEND: usize = 12;
pub const RING_FEATURES: usize = 64;
/// Packet descriptor: type u16, offset8 u16, len8 u16, flags u16, transaction id u64.
pub const PKT_DESC_LEN: usize = 16;
/// Trailer after each packet: the writer's previous write index in bits 63:32.
pub const PKT_TRAILER_LEN: usize = 8;
pub const PKT_DATA_INBAND: u16 = 6;
pub const PKT_DATA_XFER_PAGES: u16 = 7;
pub const PKT_DATA_GPA_DIRECT: u16 = 9;
pub const PKT_COMP: u16 = 11;
pub const PKT_FLAG_COMPLETION_REQUESTED: u16 = 1;
/// GPA_DIRECT header after the descriptor: reserved u32, range count u32, then one range:
/// byte count u32, byte offset u32 (into the first page), page frame numbers u64 each.
pub const GPA_RANGE_HEAD_LEN: usize = 16;
/// Most pages one GPA_DIRECT packet carries (one range).
pub const GPA_MAX_PFNS: usize = 32;

// ---- Device class GUIDs (wire byte order: first three fields little-endian) ----------------

pub const fn guid(a: u32, b: u16, c: u16, d: [u8; 8]) -> [u8; 16] {
    let a = a.to_le_bytes();
    let b = b.to_le_bytes();
    let c = c.to_le_bytes();
    [
        a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d[0], d[1], d[2], d[3], d[4], d[5], d[6],
        d[7],
    ]
}

/// Synthetic SCSI (storvsc) ba6163d9-04a1-4d29-b605-72e2ffb1dc7f.
pub const GUID_SCSI: [u8; 16] = guid(
    0xba61_63d9,
    0x04a1,
    0x4d29,
    [0xb6, 0x05, 0x72, 0xe2, 0xff, 0xb1, 0xdc, 0x7f],
);
/// Synthetic network (netvsc) f8615163-df3e-46c5-913f-f2d2f965ed0e.
pub const GUID_NET: [u8; 16] = guid(
    0xf861_5163,
    0xdf3e,
    0x46c5,
    [0x91, 0x3f, 0xf2, 0xd2, 0xf9, 0x65, 0xed, 0x0e],
);
/// Synthetic IDE 32412632-86cb-44a2-9b5c-50d1417354f5.
pub const GUID_IDE: [u8; 16] = guid(
    0x3241_2632,
    0x86cb,
    0x44a2,
    [0x9b, 0x5c, 0x50, 0xd1, 0x41, 0x73, 0x54, 0xf5],
);
/// Heartbeat 57164f39-9115-4e78-ab55-382f3bd5422d.
pub const GUID_HEARTBEAT: [u8; 16] = guid(
    0x5716_4f39,
    0x9115,
    0x4e78,
    [0xab, 0x55, 0x38, 0x2f, 0x3b, 0xd5, 0x42, 0x2d],
);
/// Shutdown 0e0b6031-5213-4934-818b-38d90ced39db.
pub const GUID_SHUTDOWN: [u8; 16] = guid(
    0x0e0b_6031,
    0x5213,
    0x4934,
    [0x81, 0x8b, 0x38, 0xd9, 0x0c, 0xed, 0x39, 0xdb],
);
/// Time sync 9527e630-d0ae-497b-adce-e80ab0175caf.
pub const GUID_TIMESYNC: [u8; 16] = guid(
    0x9527_e630,
    0xd0ae,
    0x497b,
    [0xad, 0xce, 0xe8, 0x0a, 0xb0, 0x17, 0x5c, 0xaf],
);
/// Key-value pair exchange a9a0f4e7-5a45-4d96-b827-8a841e8c03e6.
pub const GUID_KVP: [u8; 16] = guid(
    0xa9a0_f4e7,
    0x5a45,
    0x4d96,
    [0xb8, 0x27, 0x8a, 0x84, 0x1e, 0x8c, 0x03, 0xe6],
);
