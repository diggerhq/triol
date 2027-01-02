//! The Tirol IORegistry: a fixed device tree in the IOService plane. No Apple kexts and
//! no Apple class implementations: every node is a Tirol object. Nodes carry the IOKit
//! base classes (`IOService`, `IORegistryEntry`, `OSObject`) so generic matching works,
//! and the platform expert carries `IOPlatformExpertDevice`, the class clients look up.
//! No Tirol node claims an IOKit *family* class (IOFramebuffer, IOHIDDevice, ...): that
//! would promise the family's user-client protocol, which Tirol does not implement.
use crate::osser::Value;

pub type NodeId = u8;
pub const NONE: NodeId = u8::MAX;

pub struct Node {
    pub name: &'static str,
    /// Most derived class first, `OSObject` last.
    pub classes: &'static [&'static str],
    pub parent: NodeId,
    /// `IORegistryEntryID`, fixed per boot here.
    pub entry_id: u64,
    pub props: &'static [(&'static str, Value)],
    /// The user-client type this node opens, if any (see `userclient`).
    pub user_client: Option<u32>,
}

impl Node {
    pub fn class(&self) -> &'static str {
        self.classes[0]
    }
    pub fn conforms_to(&self, class: &[u8]) -> bool {
        self.classes.iter().any(|c| c.as_bytes() == class)
    }
    pub fn is_service(&self) -> bool {
        self.conforms_to(b"IOService")
    }
    pub fn prop(&self, key: &[u8]) -> Option<&'static Value> {
        self.props
            .iter()
            .find(|(k, _)| k.as_bytes() == key)
            .map(|(_, v)| v)
    }
}

pub const ROOT: NodeId = 0;
pub const PLATFORM: NodeId = 1;
pub const DISPLAY: NodeId = 2;
pub const HID: NodeId = 3;
pub const GPU: NodeId = 4;
pub const AUDIO: NodeId = 5;

/// The model string as data with its NUL, the Mac convention for `model`.
pub const MODEL: &[u8] = b"Tirol1,1\0";
pub const SERIAL: &str = "TIROL0000001";
pub const UUID: &str = "7E1A0C2B-5D3F-4B6A-9C1E-000000000001";

/// Display geometry reported by the display node and its user client. Static until a
/// display driver publishes live values (V01 ramfb draws at this size).
pub const DISPLAY_WIDTH: u64 = 1024;
pub const DISPLAY_HEIGHT: u64 = 768;
pub const DISPLAY_FOURCC: u64 = 0x3432_5258; // "XR24", XRGB8888 little-endian

const fn n32(v: u64) -> Value {
    Value::Num { bits: 32, v }
}

pub static NODES: [Node; 6] = [
    Node {
        name: "Root",
        classes: &["IORegistryEntry", "OSObject"],
        parent: NONE,
        entry_id: 0x100,
        props: &[("IOKitBuildVersion", Value::Str("Tirol K07 registry v0"))],
        user_client: None,
    },
    Node {
        name: "tirol-virt",
        classes: &[
            "IOPlatformExpertDevice",
            "IOService",
            "IORegistryEntry",
            "OSObject",
        ],
        parent: ROOT,
        entry_id: 0x101,
        props: &[
            ("model", Value::Data(MODEL)),
            ("compatible", Value::Data(b"Tirol1,1\0tirol,virt\0")),
            ("manufacturer", Value::Data(b"Tirol\0")),
            ("IOPlatformSerialNumber", Value::Str(SERIAL)),
            ("IOPlatformUUID", Value::Str(UUID)),
            ("serial-number", Value::Data(b"TIROL0000001\0")),
        ],
        user_client: None,
    },
    Node {
        name: "display0",
        classes: &["TirolDisplay", "IOService", "IORegistryEntry", "OSObject"],
        parent: PLATFORM,
        entry_id: 0x102,
        props: &[
            ("IOClass", Value::Str("TirolDisplay")),
            ("IOProviderClass", Value::Str("IOPlatformExpertDevice")),
            ("IOUserClientClass", Value::Str("TirolDisplayUserClient")),
            ("tirol,device", Value::Str("ramfb")),
            ("width", n32(DISPLAY_WIDTH)),
            ("height", n32(DISPLAY_HEIGHT)),
            ("builtin", Value::Bool(true)),
        ],
        user_client: Some(0),
    },
    Node {
        name: "keyboard0",
        classes: &[
            "TirolHIDKeyboard",
            "IOService",
            "IORegistryEntry",
            "OSObject",
        ],
        parent: PLATFORM,
        entry_id: 0x103,
        props: &[
            ("IOClass", Value::Str("TirolHIDKeyboard")),
            ("IOProviderClass", Value::Str("IOPlatformExpertDevice")),
            ("tirol,device", Value::Str("virtio-input")),
            ("Transport", Value::Str("Virtual")),
            ("PrimaryUsagePage", n32(1)),
            ("PrimaryUsage", n32(6)),
        ],
        user_client: None,
    },
    Node {
        name: "gpu0",
        classes: &["TirolGPU", "IOService", "IORegistryEntry", "OSObject"],
        parent: PLATFORM,
        entry_id: 0x104,
        props: &[
            ("IOClass", Value::Str("TirolGPU")),
            ("IOProviderClass", Value::Str("IOPlatformExpertDevice")),
            ("tirol,device", Value::Str("virtio-gpu")),
        ],
        user_client: None,
    },
    Node {
        name: "audio0",
        classes: &[
            "TirolAudioDevice",
            "IOService",
            "IORegistryEntry",
            "OSObject",
        ],
        parent: PLATFORM,
        entry_id: 0x105,
        props: &[
            ("IOClass", Value::Str("TirolAudioDevice")),
            ("IOProviderClass", Value::Str("IOPlatformExpertDevice")),
            ("tirol,device", Value::Str("none")),
        ],
        user_client: None,
    },
];

pub fn node(id: NodeId) -> Option<&'static Node> {
    NODES.get(id as usize)
}

/// Children of `id` in registry order.
pub fn children(id: NodeId) -> impl Iterator<Item = NodeId> {
    (0..NODES.len() as NodeId).filter(move |&c| NODES[c as usize].parent == id)
}
