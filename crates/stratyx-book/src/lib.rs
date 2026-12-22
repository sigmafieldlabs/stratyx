//! Microstructure limit order books (`L2Book`, zero-allocation flat `L2PriceBook`, multi-venue
//! `ConsolidatedBook`, and $O(1)$ slab-allocated `L3SlabBook`), `FIFO` & `CME Pro-Rata + Top`
//! matching engines, Walrasian Call Auctions, Stoikov microprice, and `Uniswap v2/v3/v4`
//! Automated Market Maker curves with Loss-Versus-Rebalancing (`LVR`).
//!
//! Pure Rust and `wasm32-unknown-unknown` compatible with zero OS or async dependencies.

pub mod amm;
pub mod events;
pub mod l2;
pub mod l3;
pub mod matching;
pub mod trigger;

pub use amm::{
    AmmSwapOutcome, ConcentratedAmmPool, ConcentratedRange, ConstantProductPool, LvrTracker,
    instantaneous_lvr_rate, price_to_tick, tick_to_price, tick_to_sqrt_price,
};
pub use events::{BookEvent, OrderFlags, SelfTradePrevention, TimeInForce};
pub use l2::{
    BookLevel, ConsolidatedBook, L2Book, L2PriceBook, NetConsolidatedNbbo, TopOfBook, VenueTopQuote,
};
pub use l3::{
    Bitmap65536, L3BookCapacity, L3OrderNode, L3SlabBook, NULL_SLAB_INDEX, PRICE_RING_SLOTS,
};
pub use matching::{
    AuctionOrder, CallAuctionResult, IncomingOrder, MatchFill, MatchOutcome, MatchRejectReason,
    MatchingAlgorithm, MatchingEngine, PegMode, solve_call_auction,
};
pub use trigger::{ContingentOrder, ContingentOrderBook, TriggerActivation, TriggerCondition};
