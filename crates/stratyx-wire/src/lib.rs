//! Zero-heap wire-protocol codecs (`NASDAQ MoldUDP64 / TotalView-ITCH 5.0`, `CME SBE`,
//! `FIX 4.2/4.4` tag scanners & stack outbound order encoders), checksummed `STRX` binary
//! event-journal streams, and $O(1)$ log-linear High-Dynamic-Range (`HDR`) latency histograms.
//!
//! Operates strictly on borrowed byte slices (`&[u8]` / `&mut [u8]`) with zero OS socket calls,
//! making the entire crate `wasm32-unknown-unknown` compatible for browser packet replay as well as
//! native low-latency gateways.

pub mod fix;
pub mod histogram;
pub mod itch;
pub mod journal;
pub mod sbe;

pub use fix::{
    FIX_SOH, FixCancelRequest, FixField, FixNewOrderSingle, FixSessionHeader, FixTagCursor,
    encode_fix_cancel_request, encode_fix_heartbeat, encode_fix_new_order_single, fix_checksum,
    parse_fix_decimal_scaled, parse_fix_i64, parse_fix_u64,
};
pub use histogram::HdrLatencyHistogram;
pub use itch::{
    ItchAddOrder, ItchHeader, ItchMessage, ItchMessageType, ItchOrderCancel, ItchOrderDelete,
    ItchOrderExecuted, ItchOrderReplace, MoldUdp64Cursor, MoldUdp64Header, decode_itch_header,
};
pub use journal::{
    JOURNAL_MAGIC, JournalFrameHeader, JournalFrameView, JournalReader, append_journal_frame,
    fnv1a_32,
};
pub use sbe::{
    SBE_PRICE_NULL_9, SbeBookLevelEntry, SbeGroupCursor, SbeGroupHeader, SbeMdUpdateAction,
    SbeMessageHeader, SbePriceNull9,
};
