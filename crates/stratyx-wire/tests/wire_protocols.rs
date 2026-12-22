//! Focused protocol framing, checksum, boundary, adversarial, and `proptest` quantile-monotonicity
//! tests for `stratyx-wire` (`U8`).

use proptest::prelude::*;
use stratyx_book::TimeInForce;
use stratyx_core::{ClientOrderId, LotQty, PriceTicks, Result, Side, UnixNanos};
use stratyx_wire::{
    FIX_SOH, FixCancelRequest, FixNewOrderSingle, FixSessionHeader, FixTagCursor,
    HdrLatencyHistogram, JOURNAL_MAGIC, JournalFrameHeader, JournalReader, MoldUdp64Cursor,
    MoldUdp64Header, SBE_PRICE_NULL_9, SbeGroupHeader, SbeMessageHeader, SbePriceNull9,
    append_journal_frame, encode_fix_cancel_request, encode_fix_heartbeat,
    encode_fix_new_order_single, fix_checksum, fnv1a_32, parse_fix_decimal_scaled, parse_fix_i64,
    parse_fix_u64,
};

fn sample_fix_session() -> FixSessionHeader<'static> {
    FixSessionHeader {
        begin_string: b"FIX.4.4",
        sender_comp_id: b"STRATYX",
        target_comp_id: b"VENUE",
        msg_seq_num: 7,
        sending_time_utc: b"20261221-12:00:00.000",
    }
}

#[test]
fn parse_fix_u64_decodes_zero_and_max_bounds() -> Result<()> {
    assert_eq!(parse_fix_u64(b"0")?, 0);
    assert_eq!(parse_fix_u64(b"18446744073709551615")?, u64::MAX);
    Ok(())
}

#[test]
fn parse_fix_u64_rejects_empty_non_digit_and_overflow() {
    assert!(parse_fix_u64(b"").is_err());
    assert!(parse_fix_u64(b"12a4").is_err());
    assert!(parse_fix_u64(b"18446744073709551616").is_err());
}

#[test]
fn parse_fix_i64_handles_signs_and_i64_min() -> Result<()> {
    assert_eq!(parse_fix_i64(b"+42")?, 42);
    assert_eq!(parse_fix_i64(b"-9223372036854775808")?, i64::MIN);
    assert!(parse_fix_i64(b"-").is_err());
    assert!(parse_fix_i64(b"").is_err());
    Ok(())
}

#[test]
fn parse_fix_decimal_scaled_converts_without_float_drift() -> Result<()> {
    assert_eq!(parse_fix_decimal_scaled(b"185.25", 2)?, 18_525);
    assert_eq!(parse_fix_decimal_scaled(b"185.2", 4)?, 1_852_000);
    assert_eq!(parse_fix_decimal_scaled(b"-0.0005", 4)?, -5);
    assert_eq!(parse_fix_decimal_scaled(b"250", 2)?, 25_000);
    Ok(())
}

#[test]
fn parse_fix_decimal_scaled_rejects_excess_precision_and_malformed_dots() {
    assert!(parse_fix_decimal_scaled(b"185.255", 2).is_err());
    assert!(parse_fix_decimal_scaled(b"185..2", 2).is_err());
    assert!(parse_fix_decimal_scaled(b".", 2).is_err());
    assert!(parse_fix_decimal_scaled(b"", 2).is_err());
    assert!(parse_fix_decimal_scaled(b"1.0", 13).is_err());
}

#[test]
fn fix_tag_cursor_scans_all_fields_and_rejects_missing_delimiters() -> Result<()> {
    let raw = b"8=FIX.4.4\x0135=D\x0155=AAPL\x01";
    let mut cur = FixTagCursor::new(raw);
    assert_eq!(cur.next_field()?.map(|f| f.tag), Some(8));
    assert_eq!(cur.next_field()?.map(|f| f.value), Some(&b"D"[..]));
    assert_eq!(cur.next_field()?.map(|f| f.value), Some(&b"AAPL"[..]));
    assert_eq!(cur.next_field()?, None);

    assert!(FixTagCursor::new(b"8FIX.4.4\x01").next_field().is_err());
    assert!(FixTagCursor::new(b"8=FIX.4.4").next_field().is_err());
    Ok(())
}

#[test]
fn encode_fix_new_order_single_backpatches_exact_body_len_and_tag10_checksum() -> Result<()> {
    let mut buf = [0_u8; 256];
    let n = encode_fix_new_order_single(
        &sample_fix_session(),
        &FixNewOrderSingle {
            cl_ord_id: ClientOrderId(1001),
            symbol: b"AAPL",
            side: Side::Buy,
            qty: LotQty(50),
            limit_price: Some((PriceTicks(18_525), 2)),
            tif: TimeInForce::Gtc,
        },
        &mut buf,
    )?;
    let frame = &buf[..n];
    assert_eq!(frame[n - 1], FIX_SOH);
    let expected_csum = fix_checksum(&frame[..n - 7]);
    let tag10_digits = parse_fix_u64(&frame[n - 4..n - 1])?;
    assert_eq!(tag10_digits, u64::from(expected_csum));
    Ok(())
}

#[test]
fn encode_fix_new_order_single_rejects_non_positive_qty_and_tiny_buffer() {
    let mut buf = [0_u8; 256];
    assert!(
        encode_fix_new_order_single(
            &sample_fix_session(),
            &FixNewOrderSingle {
                cl_ord_id: ClientOrderId(1),
                symbol: b"AAPL",
                side: Side::Buy,
                qty: LotQty(0),
                limit_price: None,
                tif: TimeInForce::Ioc,
            },
            &mut buf,
        )
        .is_err()
    );
    let mut tiny = [0_u8; 16];
    assert!(
        encode_fix_new_order_single(
            &sample_fix_session(),
            &FixNewOrderSingle {
                cl_ord_id: ClientOrderId(1),
                symbol: b"AAPL",
                side: Side::Buy,
                qty: LotQty(10),
                limit_price: None,
                tif: TimeInForce::Ioc,
            },
            &mut tiny,
        )
        .is_err()
    );
}

#[test]
fn encode_fix_cancel_and_heartbeat_emit_valid_fix_frames() -> Result<()> {
    let mut buf = [0_u8; 256];
    let nc = encode_fix_cancel_request(
        &sample_fix_session(),
        &FixCancelRequest {
            cancel_cl_ord_id: ClientOrderId(1002),
            orig_cl_ord_id: ClientOrderId(1001),
            symbol: b"AAPL",
            side: Side::Buy,
        },
        &mut buf,
    )?;
    assert!(String::from_utf8_lossy(&buf[..nc]).contains("35=F\x01"));

    let nh = encode_fix_heartbeat(&sample_fix_session(), Some(b"TESTREQ1"), &mut buf)?;
    assert!(String::from_utf8_lossy(&buf[..nh]).contains("112=TESTREQ1\x01"));
    Ok(())
}

#[test]
fn moldudp64_header_roundtrips_heartbeat_eos_and_rejects_short_datagram() -> Result<()> {
    let hb = MoldUdp64Header {
        session: *b"NASDAQ2026",
        sequence_number: 42,
        message_count: 0,
    };
    assert!(hb.is_heartbeat() && !hb.is_end_of_session());
    let decoded = MoldUdp64Header::decode(&hb.encode())?;
    assert_eq!(decoded, hb);

    let eos = MoldUdp64Header {
        session: *b"NASDAQ2026",
        sequence_number: 100,
        message_count: 0xFFFF,
    };
    assert!(eos.is_end_of_session());
    assert!(MoldUdp64Header::decode(&[0_u8; 19]).is_err());
    Ok(())
}

#[test]
fn moldudp64_cursor_rejects_truncated_message_block() -> Result<()> {
    let hdr = MoldUdp64Header {
        session: *b"SESSION001",
        sequence_number: 1,
        message_count: 1,
    };
    let mut pkt = hdr.encode().to_vec();
    pkt.extend_from_slice(&20_u16.to_be_bytes());
    pkt.extend_from_slice(&[1, 2, 3]); // claims 20 bytes, only 3 present!
    let mut cur = MoldUdp64Cursor::new(&pkt)?;
    assert!(cur.next_block().is_err());
    Ok(())
}

#[test]
fn sbe_price_null9_and_headers_roundtrip_little_endian() -> Result<()> {
    assert!(SbePriceNull9(SBE_PRICE_NULL_9).is_null());
    assert_eq!(
        SbePriceNull9(SBE_PRICE_NULL_9).to_price_ticks(250_000_000),
        None
    );
    assert_eq!(
        SbePriceNull9(5_000_250_000_000).to_price_ticks(250_000_000),
        Some(PriceTicks(20_001))
    );

    let h = SbeMessageHeader {
        block_length: 12,
        template_id: 46,
        schema_id: 1,
        version: 13,
    };
    assert_eq!(SbeMessageHeader::decode(&h.encode())?, h);
    assert!(SbeMessageHeader::decode(&[0_u8; 7]).is_err());

    let gh = SbeGroupHeader {
        block_length: 32,
        num_in_group: 4,
    };
    assert_eq!(SbeGroupHeader::decode(&gh.encode())?, gh);
    Ok(())
}

#[test]
fn strx_journal_appends_reads_and_detects_bitflip_and_sequence_regression() -> Result<()> {
    let mut stream = [0_u8; 256];
    let n1 = append_journal_frame(&mut stream, 1, 10, UnixNanos(1_000), b"ALPHA")?;
    let n2 = append_journal_frame(&mut stream[n1..], 2, 11, UnixNanos(2_000), b"BETA")?;
    assert_eq!(&stream[0..4], &JOURNAL_MAGIC);

    let mut reader = JournalReader::new(&stream[..n1 + n2]);
    let f1 = reader
        .next_frame()?
        .ok_or_else(|| stratyx_core::Error::invalid("journal", "missing f1"))?;
    assert_eq!(f1.payload, b"ALPHA");
    let f2 = reader
        .next_frame()?
        .ok_or_else(|| stratyx_core::Error::invalid("journal", "missing f2"))?;
    assert_eq!(f2.payload, b"BETA");
    assert_eq!(reader.next_frame()?, None);

    // Flip 1 bit in frame 2 payload -> checksum mismatch error!
    stream[n1 + JournalFrameHeader::ENCODED_LEN] ^= 0x01;
    let mut corrupt_reader = JournalReader::new(&stream[..n1 + n2]);
    let _ = corrupt_reader.next_frame()?;
    assert!(corrupt_reader.next_frame().is_err());
    assert_ne!(fnv1a_32(b"ALPHA"), fnv1a_32(b"ALPHB"));
    Ok(())
}

#[test]
fn strx_journal_rejects_non_monotonic_frame_sequences() -> Result<()> {
    let mut stream = [0_u8; 128];
    let n1 = append_journal_frame(&mut stream, 1, 10, UnixNanos(1_000), b"A")?;
    let n2 = append_journal_frame(&mut stream[n1..], 1, 10, UnixNanos(2_000), b"B")?;
    let mut reader = JournalReader::new(&stream[..n1 + n2]);
    let _ = reader.next_frame()?;
    assert!(reader.next_frame().is_err());
    Ok(())
}

#[test]
fn hdr_latency_histogram_tracks_count_max_and_empty_zero_quantile() {
    let mut hist = HdrLatencyHistogram::new();
    assert_eq!(hist.quantile_ns(0.99), 0);
    for s in 1..=100_u64 {
        hist.record_ns(s * 100);
    }
    assert_eq!(hist.count(), 100);
    assert_eq!(hist.max_ns(), 10_000);
    assert!(hist.quantile_ns(0.50) <= hist.quantile_ns(0.99));
}

proptest! {
    #[test]
    fn hdr_histogram_quantiles_are_monotone_across_nanosecond_to_second_ranges(
        samples in prop::collection::vec(0_u64..5_000_000_000_u64, 1..150)
    ) {
        let mut hist = HdrLatencyHistogram::new();
        for &s in &samples {
            hist.record_ns(s);
        }
        let p25 = hist.quantile_ns(0.25);
        let p50 = hist.quantile_ns(0.50);
        let p90 = hist.quantile_ns(0.90);
        let p99 = hist.quantile_ns(0.99);
        let p999 = hist.quantile_ns(0.999);
        prop_assert!(p25 <= p50 && p50 <= p90 && p90 <= p99 && p99 <= p999);
    }
}
