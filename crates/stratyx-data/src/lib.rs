//! Multi-resolution bar aggregators (`Time`, `Tick`, `Volume`, `Dollar`, `Imbalance`, `Run`),
//! look-ahead-safe Point-in-Time (`PIT`) fundamental & corporate-action timelines, continuous
//! futures roll stitchers, option-chain snapshots, multi-issue CSV parsers, and `Databento DBN`
//! binary tick codecs (`P2`: `DA01`–`DA03`).
//!
//! Pure Rust and `wasm32-unknown-unknown` compatible with zero OS filesystem or network I/O.

pub mod bars;
pub mod catalog;
pub mod dbn;
pub mod formats;
pub mod fundamental;
pub mod futures;
pub mod options;
#[cfg(feature = "parquet")]
pub mod parquet_io;

pub use bars::{Bar, BarAggregator, BarSpec, TradeTick, resample_trades};
pub use catalog::{CatalogCausalIter, CatalogEvent, CatalogQuery, DataCatalog};
#[cfg(feature = "parquet")]
pub use dbn::compress_dbn_zst;
pub use dbn::{
    DBN_BID_ASK_PAIR_LEN, DBN_HEADER_MAGIC, DBN_MBP1_RECORD_LEN, DBN_MBP10_RECORD_LEN,
    DBN_OHLCV_RECORD_LEN, DBN_TRADE_RECORD_LEN, DbnBidAskPair, DbnDecodedPayload, DbnMbp1Record,
    DbnMbp10Record, DbnMetadataHeader, DbnOhlcvRecord, DbnSchema, DbnTradeRecord, ZSTD_FRAME_MAGIC,
    decode_framed_dbn,
};
pub use formats::{
    DBN_MBO_RECORD_LEN, DbnAction, DbnMboRecord, FillRecordRow, parse_bars_csv, parse_fills_csv,
    parse_fundamentals_csv, parse_l3_events_csv,
};
pub use fundamental::{
    AdjustedBar, CorporateAction, FundamentalPoint, FundamentalTimeline, adjust_bars_backward,
};
pub use futures::{
    ContinuousContractSpec, DatedFuturesBar, RollEvent, RollMethod, StitchedFuturesSeries,
    stitch_continuous_futures,
};
pub use options::{OptionChainSnapshot, OptionChainTimeline, OptionQuote};
#[cfg(feature = "parquet")]
pub use parquet_io::{
    bars_from_record_batch, bars_to_record_batch, read_bars_parquet_bytes, read_bars_parquet_file,
    read_book_events_parquet_bytes, read_fills_parquet_bytes, read_trades_parquet_bytes,
    write_bars_parquet_bytes, write_bars_parquet_file, write_book_events_parquet_bytes,
    write_fills_parquet_bytes, write_trades_parquet_bytes,
};
