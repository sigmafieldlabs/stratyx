//! Allocation-free $O(1)$ log-linear High-Dynamic-Range (`HDR`) nanosecond latency histogram.

/// Fixed-size log-linear nanosecond latency histogram (`p50`, `p95`, `p99`, `p99.9`, `max`).
///
/// Uses 64 logarithmic octave groups $\times$ 16 linear sub-buckets (`1,024` `u64` counters = `8 KiB`,
/// fitting entirely in L1 data cache with zero dynamic heap allocation).
#[derive(Debug, Clone)]
pub struct HdrLatencyHistogram {
    buckets: [u64; Self::NUM_BUCKETS],
    total_count: u64,
    max_ns: u64,
}

impl Default for HdrLatencyHistogram {
    fn default() -> Self {
        Self::new()
    }
}

impl HdrLatencyHistogram {
    const SUB_BITS: u32 = 4;
    const SUB_COUNT: usize = 1 << Self::SUB_BITS;
    const NUM_BUCKETS: usize = 64 * Self::SUB_COUNT;

    /// Creates an empty zeroed [`HdrLatencyHistogram`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            buckets: [0_u64; Self::NUM_BUCKETS],
            total_count: 0,
            max_ns: 0,
        }
    }

    /// Records a single tick-to-trade or wire-parse latency sample in nanoseconds in $O(1)$ time.
    pub fn record_ns(&mut self, sample_ns: u64) {
        let idx = Self::bucket_index(sample_ns);
        self.buckets[idx] = self.buckets[idx].saturating_add(1);
        self.total_count = self.total_count.saturating_add(1);
        if sample_ns > self.max_ns {
            self.max_ns = sample_ns;
        }
    }

    /// Total recorded sample count.
    #[must_use]
    pub const fn count(&self) -> u64 {
        self.total_count
    }

    /// Maximum observed sample in nanoseconds.
    #[must_use]
    pub const fn max_ns(&self) -> u64 {
        self.max_ns
    }

    /// Estimates the latency quantile for `quantile` in `[0.0, 1.0]` (e.g. `0.999` for `p99.9`).
    #[must_use]
    pub fn quantile_ns(&self, quantile: f64) -> u64 {
        if self.total_count == 0 {
            return 0;
        }
        let q = quantile.clamp(0.0, 1.0);
        let target_rank = ((self.total_count as f64) * q).ceil() as u64;
        let target_rank = target_rank.max(1);
        let mut cumulative = 0_u64;
        for (idx, &cnt) in self.buckets.iter().enumerate() {
            cumulative = cumulative.saturating_add(cnt);
            if cumulative >= target_rank {
                return Self::bucket_upper_bound(idx);
            }
        }
        self.max_ns
    }

    const fn bucket_index(val: u64) -> usize {
        if val < (Self::SUB_COUNT as u64) {
            return val as usize;
        }
        let msb = 63 - val.leading_zeros();
        let shift = msb.saturating_sub(Self::SUB_BITS);
        let sub = ((val >> shift) as usize) & (Self::SUB_COUNT - 1);
        let group = (shift as usize) + 1;
        let idx = group * Self::SUB_COUNT + sub;
        if idx >= Self::NUM_BUCKETS {
            Self::NUM_BUCKETS - 1
        } else {
            idx
        }
    }

    const fn bucket_upper_bound(idx: usize) -> u64 {
        let group = idx / Self::SUB_COUNT;
        let sub = (idx % Self::SUB_COUNT) as u64;
        if group == 0 {
            sub
        } else {
            let shift = (group - 1) as u32;
            ((Self::SUB_COUNT as u64) | sub) << shift
        }
    }
}

#[cfg(test)]
mod tests {
    use stratyx_book::TimeInForce;
    use stratyx_core::{
        ClientOrderId, EventTimestamps, LotQty, PriceTicks, Result, Side, SymbolId, UnixNanos,
        VenueOrderId,
    };

    use crate::{
        FixNewOrderSingle, FixSessionHeader, FixTagCursor, HdrLatencyHistogram, ItchAddOrder,
        ItchHeader, ItchMessage, ItchMessageType, JournalReader, MoldUdp64Cursor, MoldUdp64Header,
        SbeBookLevelEntry, SbeGroupCursor, SbeGroupHeader, SbeMdUpdateAction, SbeMessageHeader,
        SbePriceNull9, append_journal_frame, encode_fix_new_order_single, fix_checksum,
        parse_fix_decimal_scaled,
    };

    #[test]
    fn stack_fix_encoder_and_zero_heap_decimal_parser_roundtrip() -> Result<()> {
        assert_eq!(parse_fix_decimal_scaled(b"150.25", 2)?, 15_025);
        assert_eq!(parse_fix_decimal_scaled(b"-0.005", 4)?, -50);

        let session = FixSessionHeader {
            begin_string: b"FIX.4.4",
            sender_comp_id: b"STRATYX",
            target_comp_id: b"VENUE",
            msg_seq_num: 42,
            sending_time_utc: b"20261221-06:30:00.000",
        };
        let nos = FixNewOrderSingle {
            cl_ord_id: ClientOrderId(9001),
            symbol: b"AAPL",
            side: Side::Buy,
            qty: LotQty(250),
            limit_price: Some((PriceTicks(18_575), 2)),
            tif: TimeInForce::Ioc,
        };
        let mut wire = [0_u8; 256];
        let written = encode_fix_new_order_single(&session, &nos, &mut wire)?;
        let packet = &wire[..written];

        // Verify Tag 10 checksum matches payload preceding `10=XXX\x01`
        let csum = fix_checksum(&packet[..written - 7]);
        let mut cur = FixTagCursor::new(packet);
        let mut found_px = None;
        let mut found_tag10 = None;
        while let Some(field) = cur.next_field()? {
            if field.tag == 44 {
                found_px = Some(parse_fix_decimal_scaled(field.value, 2)?);
            }
            if field.tag == 10 {
                found_tag10 = Some(field.value);
            }
        }
        assert_eq!(found_px, Some(18_575));
        let exp_10 = [
            b'0' + (csum / 100),
            b'0' + ((csum / 10) % 10),
            b'0' + (csum % 10),
        ];
        assert_eq!(found_tag10, Some(&exp_10[..]));
        Ok(())
    }

    #[test]
    fn moldudp64_itch50_cme_sbe_journal_and_hdr_roundtrip() -> Result<()> {
        let sym = SymbolId::new("AAPL")?;
        let add = ItchAddOrder {
            header: ItchHeader {
                msg_type: ItchMessageType::AddOrder,
                stock_locate: 1,
                tracking_number: 7,
                timestamp_ns: UnixNanos(34_200_000_000_000),
            },
            order_ref: VenueOrderId(555),
            side: Side::Buy,
            shares: 100,
            stock_ascii: *b"AAPL    ",
            price_raw_1e4: 1_852_500, // $185.2500
            mpid: None,
        };
        let itch_bytes = add.encode_no_mpid();

        let mold_hdr = MoldUdp64Header {
            session: *b"NASDAQ2026",
            sequence_number: 1_001,
            message_count: 1,
        };
        let mut datagram = Vec::with_capacity(64);
        datagram.extend_from_slice(&mold_hdr.encode());
        datagram.extend_from_slice(&(itch_bytes.len() as u16).to_be_bytes());
        datagram.extend_from_slice(&itch_bytes);

        let mut mcur = MoldUdp64Cursor::new(&datagram)?;
        let blk = mcur.next_block()?;
        assert!(blk.is_some());
        if let Some((seq, msg_slice)) = blk {
            assert_eq!(seq, 1_001);
            let decoded = ItchMessage::decode(msg_slice)?;
            let ev = decoded.to_book_event(sym, 100, UnixNanos(1), UnixNanos(2));
            assert!(ev.is_some());
        }

        // CME SBE message + 1-item repeating group round-trip
        let sbe_hdr = SbeMessageHeader {
            block_length: 0,
            template_id: 46,
            schema_id: 1,
            version: 12,
        };
        let grp_hdr = SbeGroupHeader {
            block_length: SbeBookLevelEntry::ENCODED_LEN as u16,
            num_in_group: 1,
        };
        let entry = SbeBookLevelEntry {
            price: SbePriceNull9(5_800_250_000_000),
            entry_size: 45,
            number_of_orders: 9,
            price_level: 1,
            update_action: SbeMdUpdateAction::New,
            side: Side::Buy,
        };
        let mut sbe_pkt = [0_u8; 32];
        sbe_pkt[0..8].copy_from_slice(&sbe_hdr.encode());
        sbe_pkt[8..12].copy_from_slice(&grp_hdr.encode());
        sbe_pkt[12..32].copy_from_slice(&entry.encode());

        let parsed_sbe = SbeMessageHeader::decode(&sbe_pkt)?;
        assert_eq!(parsed_sbe.template_id, 46);
        let mut gcur = SbeGroupCursor::new(&sbe_pkt[8..])?;
        let raw_e = gcur.next_entry_bytes();
        assert!(raw_e.is_some());
        if let Some(eb) = raw_e {
            let de = SbeBookLevelEntry::decode(eb)?;
            assert_eq!(de, entry);
            assert!(
                de.to_book_event(sym, 250_000_000, EventTimestamps::default())
                    .is_some()
            );
        }

        // Multi-frame STRX journal stream with corruption detection
        let mut jbuf = [0_u8; 128];
        let n1 = append_journal_frame(&mut jbuf, 1, 10, UnixNanos(100), b"TICK1")?;
        let n2 = append_journal_frame(&mut jbuf[n1..], 2, 11, UnixNanos(200), b"ORD1")?;
        let mut reader = JournalReader::new(&jbuf[..n1 + n2]);
        assert_eq!(reader.next_frame()?.map(|f| f.payload), Some(&b"TICK1"[..]));
        assert_eq!(reader.next_frame()?.map(|f| f.payload), Some(&b"ORD1"[..]));
        assert!(reader.next_frame()?.is_none());

        // Flip 1 bit in payload -> reader must flag checksum corruption!
        jbuf[33] ^= 0xFF;
        let mut corrupt_reader = JournalReader::new(&jbuf[..n1]);
        assert!(corrupt_reader.next_frame().is_err());

        let mut hist = HdrLatencyHistogram::new();
        for ns in 100..=1_000 {
            hist.record_ns(ns);
        }
        assert_eq!(hist.count(), 901);
        assert!(hist.quantile_ns(0.99) >= 900);
        Ok(())
    }
}
