//! Trinix Ultra shared core.
//!
//! * [`identity`]: device certificate + trusted device store
//! * [`node`]: encrypted peer connections, pairing, discovery, desk sync
//! * [`proto`]: wire protocol shared with the Android app
//! * [`desk`]: shared desk layout and edge geometry
pub mod desk;
pub mod identity;
pub mod node;
pub mod outbox;
pub mod proto;
pub mod tls;

pub use desk::{Card, Crossing, Desk, Role};
pub use identity::{short_id, Consent, Permissions};
pub use node::{Event, LocalInfo, NearbyDevice, Node, NodeConfig, PeerStatus, RemoteInfo};
pub use proto::*;
