//! Native Apache Arrow `RecordBatch` and Zstd/Snappy `Parquet` columnar readers and writers
//! (`feature = "parquet"` on `stratyx-data`, `U3`).

use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use arrow_array::{
    Array, Float64Array, Int8Array, Int64Array, RecordBatch, StringArray, UInt32Array, UInt64Array,
};
use arrow_schema::{DataType, Field, Schema};
use parquet::arrow::ArrowWriter;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::basic::Compression;
use parquet::file::properties::WriterProperties;
use stratyx_book::BookEvent;
use stratyx_core::{
    Error, EventTimestamps, LotQty, PriceTicks, Result, Side, SymbolId, UnixNanos, VenueOrderId,
};

use crate::bars::{Bar, TradeTick};
use crate::formats::FillRecordRow;

fn default_parquet_props() -> WriterProperties {
    WriterProperties::builder()
        .set_compression(Compression::SNAPPY)
        .build()
}

fn pq_err(err: impl core::fmt::Display) -> Error {
    Error::ProtocolDecode {
        protocol: "PARQUET",
        reason: err.to_string(),
    }
}

/// Converts a slice of [`Bar`]s into an Apache Arrow [`RecordBatch`] preserving exact integer
/// nanosecond timestamps, ticks, and lot volumes.
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] if Arrow batch construction fails.
pub fn bars_to_record_batch(bars: &[Bar]) -> Result<RecordBatch> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("symbol", DataType::Utf8, false),
        Field::new("open_ns", DataType::UInt64, false),
        Field::new("close_ns", DataType::UInt64, false),
        Field::new("open_ticks", DataType::Int64, false),
        Field::new("high_ticks", DataType::Int64, false),
        Field::new("low_ticks", DataType::Int64, false),
        Field::new("close_ticks", DataType::Int64, false),
        Field::new("volume_lots", DataType::Int64, false),
        Field::new("signed_volume_lots", DataType::Int64, false),
        Field::new("vwap_ticks", DataType::Float64, false),
        Field::new("trade_count", DataType::UInt32, false),
    ]));

    let symbols: Vec<String> = bars.iter().map(|b| b.symbol.to_string()).collect();
    let open_ns: Vec<u64> = bars.iter().map(|b| b.open_ns.0).collect();
    let close_ns: Vec<u64> = bars.iter().map(|b| b.close_ns.0).collect();
    let open_px: Vec<i64> = bars.iter().map(|b| b.open.0).collect();
    let high_px: Vec<i64> = bars.iter().map(|b| b.high.0).collect();
    let low_px: Vec<i64> = bars.iter().map(|b| b.low.0).collect();
    let close_px: Vec<i64> = bars.iter().map(|b| b.close.0).collect();
    let vol: Vec<i64> = bars.iter().map(|b| b.volume.0).collect();
    let signed_vol: Vec<i64> = bars.iter().map(|b| b.signed_volume.0).collect();
    let vwap: Vec<f64> = bars.iter().map(Bar::vwap_ticks).collect();
    let count: Vec<u32> = bars.iter().map(|b| b.trade_count).collect();

    RecordBatch::try_new(
        schema,
        vec![
            Arc::new(StringArray::from(symbols)),
            Arc::new(UInt64Array::from(open_ns)),
            Arc::new(UInt64Array::from(close_ns)),
            Arc::new(Int64Array::from(open_px)),
            Arc::new(Int64Array::from(high_px)),
            Arc::new(Int64Array::from(low_px)),
            Arc::new(Int64Array::from(close_px)),
            Arc::new(Int64Array::from(vol)),
            Arc::new(Int64Array::from(signed_vol)),
            Arc::new(Float64Array::from(vwap)),
            Arc::new(UInt32Array::from(count)),
        ],
    )
    .map_err(pq_err)
}

/// Decodes [`Bar`] rows from an Apache Arrow [`RecordBatch`].
///
/// # Errors
///
/// Returns [`Error::Validation`] if required columns or types mismatch.
pub fn bars_from_record_batch(batch: &RecordBatch) -> Result<Vec<Bar>> {
    let n = batch.num_rows();
    let sym_col = col_as::<StringArray>(batch, "symbol")?;
    let open_ns = col_as::<UInt64Array>(batch, "open_ns")?;
    let close_ns = col_as::<UInt64Array>(batch, "close_ns")?;
    let open_px = col_as::<Int64Array>(batch, "open_ticks")?;
    let high_px = col_as::<Int64Array>(batch, "high_ticks")?;
    let low_px = col_as::<Int64Array>(batch, "low_ticks")?;
    let close_px = col_as::<Int64Array>(batch, "close_ticks")?;
    let vol = col_as::<Int64Array>(batch, "volume_lots")?;
    let signed_vol = col_as::<Int64Array>(batch, "signed_volume_lots")?;
    let vwap = col_as::<Float64Array>(batch, "vwap_ticks")?;
    let count = col_as::<UInt32Array>(batch, "trade_count")?;

    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let symbol = SymbolId::new(sym_col.value(i))?;
        let v = vol.value(i);
        let notional = libm::round(vwap.value(i) * (v as f64)) as i128;
        out.push(Bar {
            symbol,
            open_ns: UnixNanos(open_ns.value(i)),
            close_ns: UnixNanos(close_ns.value(i)),
            open: PriceTicks(open_px.value(i)),
            high: PriceTicks(high_px.value(i)),
            low: PriceTicks(low_px.value(i)),
            close: PriceTicks(close_px.value(i)),
            volume: LotQty(v),
            signed_volume: LotQty(signed_vol.value(i)),
            tick_lot_notional: notional,
            trade_count: count.value(i),
        });
    }
    Ok(out)
}

/// Serializes [`Bar`]s into an in-memory Snappy-compressed Apache Parquet byte vector.
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] if Parquet encoding fails.
pub fn write_bars_parquet_bytes(bars: &[Bar]) -> Result<Vec<u8>> {
    let batch = bars_to_record_batch(bars)?;
    let mut buf = Vec::new();
    let mut writer = ArrowWriter::try_new(&mut buf, batch.schema(), Some(default_parquet_props()))
        .map_err(pq_err)?;
    writer.write(&batch).map_err(pq_err)?;
    writer.close().map_err(pq_err)?;
    Ok(buf)
}

/// Reads [`Bar`]s from an in-memory Apache Parquet byte slice.
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] or [`Error::Validation`] if Parquet decoding fails.
pub fn read_bars_parquet_bytes(parquet_bytes: &[u8]) -> Result<Vec<Bar>> {
    let reader = ParquetRecordBatchReaderBuilder::try_new(arrow_buffer_bytes(parquet_bytes))
        .map_err(pq_err)?
        .build()
        .map_err(pq_err)?;
    let mut out = Vec::new();
    for batch_res in reader {
        let batch = batch_res.map_err(pq_err)?;
        out.extend(bars_from_record_batch(&batch)?);
    }
    Ok(out)
}

/// Writes [`Bar`]s to a filesystem Parquet file at `path`.
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] if file creation or Parquet writing fails.
pub fn write_bars_parquet_file(path: &Path, bars: &[Bar]) -> Result<()> {
    let batch = bars_to_record_batch(bars)?;
    let file = File::create(path).map_err(pq_err)?;
    let mut writer = ArrowWriter::try_new(file, batch.schema(), Some(default_parquet_props()))
        .map_err(pq_err)?;
    writer.write(&batch).map_err(pq_err)?;
    writer.close().map_err(pq_err)?;
    Ok(())
}

/// Reads [`Bar`]s from a filesystem Parquet file at `path`.
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] or [`Error::Validation`] if file opening or Parquet decoding fails.
pub fn read_bars_parquet_file(path: &Path) -> Result<Vec<Bar>> {
    let file = File::open(path).map_err(pq_err)?;
    let reader = ParquetRecordBatchReaderBuilder::try_new(file)
        .map_err(pq_err)?
        .build()
        .map_err(pq_err)?;
    let mut out = Vec::new();
    for batch_res in reader {
        let batch = batch_res.map_err(pq_err)?;
        out.extend(bars_from_record_batch(&batch)?);
    }
    Ok(out)
}

/// Serializes [`TradeTick`] prints into an in-memory Parquet byte vector.
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] if Arrow/Parquet encoding fails.
pub fn write_trades_parquet_bytes(trades: &[TradeTick]) -> Result<Vec<u8>> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("timestamp_ns", DataType::UInt64, false),
        Field::new("price_ticks", DataType::Int64, false),
        Field::new("qty_lots", DataType::Int64, false),
        Field::new("aggressor_sign", DataType::Int8, false),
    ]));
    let ts: Vec<u64> = trades.iter().map(|t| t.timestamp_ns.0).collect();
    let px: Vec<i64> = trades.iter().map(|t| t.price.0).collect();
    let qty: Vec<i64> = trades.iter().map(|t| t.qty.0).collect();
    let sign: Vec<i8> = trades
        .iter()
        .map(|t| t.aggressor_side.sign() as i8)
        .collect();

    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(UInt64Array::from(ts)),
            Arc::new(Int64Array::from(px)),
            Arc::new(Int64Array::from(qty)),
            Arc::new(Int8Array::from(sign)),
        ],
    )
    .map_err(pq_err)?;

    let mut buf = Vec::new();
    let mut writer =
        ArrowWriter::try_new(&mut buf, schema, Some(default_parquet_props())).map_err(pq_err)?;
    writer.write(&batch).map_err(pq_err)?;
    writer.close().map_err(pq_err)?;
    Ok(buf)
}

/// Reads [`TradeTick`] prints from an in-memory Parquet byte slice.
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] if Parquet decoding fails.
pub fn read_trades_parquet_bytes(parquet_bytes: &[u8]) -> Result<Vec<TradeTick>> {
    let reader = ParquetRecordBatchReaderBuilder::try_new(arrow_buffer_bytes(parquet_bytes))
        .map_err(pq_err)?
        .build()
        .map_err(pq_err)?;
    let mut out = Vec::new();
    for batch_res in reader {
        let batch = batch_res.map_err(pq_err)?;
        let ts = col_as::<UInt64Array>(&batch, "timestamp_ns")?;
        let px = col_as::<Int64Array>(&batch, "price_ticks")?;
        let qty = col_as::<Int64Array>(&batch, "qty_lots")?;
        let sign = col_as::<Int8Array>(&batch, "aggressor_sign")?;
        for i in 0..batch.num_rows() {
            out.push(TradeTick {
                timestamp_ns: UnixNanos(ts.value(i)),
                price: PriceTicks(px.value(i)),
                qty: LotQty(qty.value(i)),
                aggressor_side: if sign.value(i) >= 0 {
                    Side::Buy
                } else {
                    Side::Sell
                },
            });
        }
    }
    Ok(out)
}

/// Serializes normalized L2/L3 [`BookEvent`] streams into an in-memory Parquet byte vector.
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] if Arrow/Parquet encoding fails.
pub fn write_book_events_parquet_bytes(events: &[BookEvent]) -> Result<Vec<u8>> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("kind", DataType::Int8, false),
        Field::new("symbol", DataType::Utf8, false),
        Field::new("order_id", DataType::UInt64, false),
        Field::new("side_sign", DataType::Int8, false),
        Field::new("price_ticks", DataType::Int64, false),
        Field::new("qty_lots", DataType::Int64, false),
        Field::new("order_count", DataType::UInt32, false),
        Field::new("ts_event", DataType::UInt64, false),
        Field::new("ts_wire", DataType::UInt64, false),
    ]));

    let n = events.len();
    let mut kinds = Vec::with_capacity(n);
    let mut syms = Vec::with_capacity(n);
    let mut oids = Vec::with_capacity(n);
    let mut sides = Vec::with_capacity(n);
    let mut prices = Vec::with_capacity(n);
    let mut qtys = Vec::with_capacity(n);
    let mut counts = Vec::with_capacity(n);
    let mut ts_evs = Vec::with_capacity(n);
    let mut ts_wires = Vec::with_capacity(n);

    for ev in events {
        match *ev {
            BookEvent::AddOrder {
                symbol,
                order_id,
                side,
                price,
                qty,
                timestamps,
            } => {
                kinds.push(1_i8);
                syms.push(symbol.to_string());
                oids.push(order_id.0);
                sides.push(side.sign() as i8);
                prices.push(price.0);
                qtys.push(qty.0);
                counts.push(1_u32);
                ts_evs.push(timestamps.ts_event.0);
                ts_wires.push(timestamps.ts_wire.0);
            }
            BookEvent::CancelOrder {
                symbol,
                order_id,
                canceled_qty,
                timestamps,
            } => {
                kinds.push(2_i8);
                syms.push(symbol.to_string());
                oids.push(order_id.0);
                sides.push(1_i8);
                prices.push(0_i64);
                qtys.push(canceled_qty.0);
                counts.push(0_u32);
                ts_evs.push(timestamps.ts_event.0);
                ts_wires.push(timestamps.ts_wire.0);
            }
            BookEvent::ExecuteOrder {
                symbol,
                maker_order_id,
                aggressor_side,
                price,
                qty,
                timestamps,
            } => {
                kinds.push(3_i8);
                syms.push(symbol.to_string());
                oids.push(maker_order_id.0);
                sides.push(aggressor_side.sign() as i8);
                prices.push(price.0);
                qtys.push(qty.0);
                counts.push(1_u32);
                ts_evs.push(timestamps.ts_event.0);
                ts_wires.push(timestamps.ts_wire.0);
            }
            BookEvent::UpdateLevel {
                symbol,
                side,
                price,
                total_qty,
                order_count,
                timestamps,
            } => {
                kinds.push(4_i8);
                syms.push(symbol.to_string());
                oids.push(0_u64);
                sides.push(side.sign() as i8);
                prices.push(price.0);
                qtys.push(total_qty.0);
                counts.push(order_count);
                ts_evs.push(timestamps.ts_event.0);
                ts_wires.push(timestamps.ts_wire.0);
            }
            BookEvent::Clear { symbol } => {
                kinds.push(5_i8);
                syms.push(symbol.to_string());
                oids.push(0_u64);
                sides.push(1_i8);
                prices.push(0_i64);
                qtys.push(0_i64);
                counts.push(0_u32);
                ts_evs.push(0_u64);
                ts_wires.push(0_u64);
            }
        }
    }

    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(Int8Array::from(kinds)),
            Arc::new(StringArray::from(syms)),
            Arc::new(UInt64Array::from(oids)),
            Arc::new(Int8Array::from(sides)),
            Arc::new(Int64Array::from(prices)),
            Arc::new(Int64Array::from(qtys)),
            Arc::new(UInt32Array::from(counts)),
            Arc::new(UInt64Array::from(ts_evs)),
            Arc::new(UInt64Array::from(ts_wires)),
        ],
    )
    .map_err(pq_err)?;

    let mut buf = Vec::new();
    let mut writer =
        ArrowWriter::try_new(&mut buf, schema, Some(default_parquet_props())).map_err(pq_err)?;
    writer.write(&batch).map_err(pq_err)?;
    writer.close().map_err(pq_err)?;
    Ok(buf)
}

/// Reads normalized L2/L3 [`BookEvent`] streams from an in-memory Parquet byte slice.
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] or [`Error::Validation`] if decoding fails.
pub fn read_book_events_parquet_bytes(parquet_bytes: &[u8]) -> Result<Vec<BookEvent>> {
    let reader = ParquetRecordBatchReaderBuilder::try_new(arrow_buffer_bytes(parquet_bytes))
        .map_err(pq_err)?
        .build()
        .map_err(pq_err)?;
    let mut out = Vec::new();
    for batch_res in reader {
        let b = batch_res.map_err(pq_err)?;
        let kinds = col_as::<Int8Array>(&b, "kind")?;
        let syms = col_as::<StringArray>(&b, "symbol")?;
        let oids = col_as::<UInt64Array>(&b, "order_id")?;
        let sides = col_as::<Int8Array>(&b, "side_sign")?;
        let prices = col_as::<Int64Array>(&b, "price_ticks")?;
        let qtys = col_as::<Int64Array>(&b, "qty_lots")?;
        let counts = col_as::<UInt32Array>(&b, "order_count")?;
        let ts_evs = col_as::<UInt64Array>(&b, "ts_event")?;
        let ts_wires = col_as::<UInt64Array>(&b, "ts_wire")?;

        for i in 0..b.num_rows() {
            let symbol = SymbolId::new(syms.value(i))?;
            let side = if sides.value(i) >= 0 {
                Side::Buy
            } else {
                Side::Sell
            };
            let timestamps = EventTimestamps {
                ts_event: UnixNanos(ts_evs.value(i)),
                ts_wire: UnixNanos(ts_wires.value(i)),
                ts_local: UnixNanos(ts_wires.value(i)),
            };
            match kinds.value(i) {
                1 => out.push(BookEvent::AddOrder {
                    symbol,
                    order_id: VenueOrderId(oids.value(i)),
                    side,
                    price: PriceTicks(prices.value(i)),
                    qty: LotQty(qtys.value(i)),
                    timestamps,
                }),
                2 => out.push(BookEvent::CancelOrder {
                    symbol,
                    order_id: VenueOrderId(oids.value(i)),
                    canceled_qty: LotQty(qtys.value(i)),
                    timestamps,
                }),
                3 => out.push(BookEvent::ExecuteOrder {
                    symbol,
                    maker_order_id: VenueOrderId(oids.value(i)),
                    aggressor_side: side,
                    price: PriceTicks(prices.value(i)),
                    qty: LotQty(qtys.value(i)),
                    timestamps,
                }),
                4 => out.push(BookEvent::UpdateLevel {
                    symbol,
                    side,
                    price: PriceTicks(prices.value(i)),
                    total_qty: LotQty(qtys.value(i)),
                    order_count: counts.value(i),
                    timestamps,
                }),
                _ => out.push(BookEvent::Clear { symbol }),
            }
        }
    }
    Ok(out)
}

/// Serializes post-trade [`FillRecordRow`] TCA records into an in-memory Parquet byte vector.
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] if Arrow/Parquet encoding fails.
pub fn write_fills_parquet_bytes(fills: &[FillRecordRow]) -> Result<Vec<u8>> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("fill_ns", DataType::UInt64, false),
        Field::new("venue", DataType::Utf8, false),
        Field::new("symbol", DataType::Utf8, false),
        Field::new("side_sign", DataType::Int8, false),
        Field::new("qty", DataType::Float64, false),
        Field::new("fill_price", DataType::Float64, false),
        Field::new("mid_at_fill", DataType::Float64, false),
        Field::new("mid_plus_1s", DataType::Float64, false),
        Field::new("fee_cash", DataType::Float64, false),
    ]));

    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(UInt64Array::from(
                fills.iter().map(|r| r.fill_ns.0).collect::<Vec<_>>(),
            )),
            Arc::new(StringArray::from(
                fills.iter().map(|r| r.venue.as_str()).collect::<Vec<_>>(),
            )),
            Arc::new(StringArray::from(
                fills
                    .iter()
                    .map(|r| r.symbol.to_string())
                    .collect::<Vec<_>>(),
            )),
            Arc::new(Int8Array::from(
                fills
                    .iter()
                    .map(|r| r.side.sign() as i8)
                    .collect::<Vec<_>>(),
            )),
            Arc::new(Float64Array::from(
                fills.iter().map(|r| r.qty).collect::<Vec<_>>(),
            )),
            Arc::new(Float64Array::from(
                fills.iter().map(|r| r.fill_price).collect::<Vec<_>>(),
            )),
            Arc::new(Float64Array::from(
                fills.iter().map(|r| r.mid_at_fill).collect::<Vec<_>>(),
            )),
            Arc::new(Float64Array::from(
                fills.iter().map(|r| r.mid_plus_1s).collect::<Vec<_>>(),
            )),
            Arc::new(Float64Array::from(
                fills.iter().map(|r| r.fee_cash).collect::<Vec<_>>(),
            )),
        ],
    )
    .map_err(pq_err)?;

    let mut buf = Vec::new();
    let mut writer =
        ArrowWriter::try_new(&mut buf, schema, Some(default_parquet_props())).map_err(pq_err)?;
    writer.write(&batch).map_err(pq_err)?;
    writer.close().map_err(pq_err)?;
    Ok(buf)
}

/// Reads post-trade [`FillRecordRow`] TCA records from an in-memory Parquet byte slice.
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] or [`Error::Validation`] if decoding fails.
pub fn read_fills_parquet_bytes(parquet_bytes: &[u8]) -> Result<Vec<FillRecordRow>> {
    let reader = ParquetRecordBatchReaderBuilder::try_new(arrow_buffer_bytes(parquet_bytes))
        .map_err(pq_err)?
        .build()
        .map_err(pq_err)?;
    let mut out = Vec::new();
    for batch_res in reader {
        let b = batch_res.map_err(pq_err)?;
        let fill_ns = col_as::<UInt64Array>(&b, "fill_ns")?;
        let venue = col_as::<StringArray>(&b, "venue")?;
        let symbol = col_as::<StringArray>(&b, "symbol")?;
        let side = col_as::<Int8Array>(&b, "side_sign")?;
        let qty = col_as::<Float64Array>(&b, "qty")?;
        let fill_price = col_as::<Float64Array>(&b, "fill_price")?;
        let mid_at_fill = col_as::<Float64Array>(&b, "mid_at_fill")?;
        let mid_plus_1s = col_as::<Float64Array>(&b, "mid_plus_1s")?;
        let fee_cash = col_as::<Float64Array>(&b, "fee_cash")?;

        for i in 0..b.num_rows() {
            out.push(FillRecordRow {
                fill_ns: UnixNanos(fill_ns.value(i)),
                venue: String::from(venue.value(i)),
                symbol: SymbolId::new(symbol.value(i))?,
                side: if side.value(i) >= 0 {
                    Side::Buy
                } else {
                    Side::Sell
                },
                qty: qty.value(i),
                fill_price: fill_price.value(i),
                mid_at_fill: mid_at_fill.value(i),
                mid_plus_1s: mid_plus_1s.value(i),
                fee_cash: fee_cash.value(i),
            });
        }
    }
    Ok(out)
}

fn arrow_buffer_bytes(slice: &[u8]) -> bytes::Bytes {
    bytes::Bytes::copy_from_slice(slice)
}

fn col_as<'a, T: Array + 'static>(batch: &'a RecordBatch, name: &str) -> Result<&'a T> {
    let col = batch
        .column_by_name(name)
        .ok_or_else(|| Error::invalid("parquet.column", format!("missing column `{name}`")))?;
    col.as_any().downcast_ref::<T>().ok_or_else(|| {
        Error::invalid(
            "parquet.column_type",
            format!("unexpected Arrow data type for column `{name}`"),
        )
    })
}
