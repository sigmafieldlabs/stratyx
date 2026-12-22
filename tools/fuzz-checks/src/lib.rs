//! Deterministic adversarial and mutation-fuzz parser audit (`P9`: `FZ01`).
//!
//! Exercises every untrusted external byte and text parser (`FIX`, `MoldUDP64`, `ITCH 5.0`,
//! `CME SBE`, `Databento DBN MBO`, `STRX` binary journal, `IBKR TWS`, `EVM Uniswap v3` ABI logs,
//! multi-issue CSV parsers, and `"type"`-tagged JSON specs) across 12,000+ truncated, bit-flipped,
//! boundary-overflow, NUL/SOH-injected, and look-ahead-corrupted inputs to certify **zero panics**.

use stratyx::evaluate_tca_json;
use stratyx_adapters::{evm_uniswap::decode_uniswap_v3_swap_log, ibkr::decode_ibkr_tws_fields};
use stratyx_api::StrategySpec;
use stratyx_data::{
    DbnMboRecord, parse_bars_csv, parse_fills_csv, parse_fundamentals_csv, parse_l3_events_csv,
};
use stratyx_wire::{
    FixTagCursor, ItchMessage, JournalFrameHeader, JournalReader, MoldUdp64Cursor,
    SbeBookLevelEntry, SbeGroupCursor, SbeMessageHeader, parse_fix_decimal_scaled,
};

/// Feeds an arbitrary untrusted byte slice through every binary wire decoder in Stratyx.
pub fn exercise_all_binary_decoders(raw: &[u8]) {
    // 1. FIX Tag Cursor & scaled fixed-point decimal parser
    let mut fix = FixTagCursor::new(raw);
    for _ in 0..64 {
        match fix.next_field() {
            Ok(Some(field)) => {
                let _ = parse_fix_decimal_scaled(field.value, 2);
                let _ = parse_fix_decimal_scaled(field.value, 8);
            }
            Ok(None) | Err(_) => break,
        }
    }
    let _ = parse_fix_decimal_scaled(raw, 4);

    // 2. MoldUDP64 + TotalView-ITCH 5.0
    if let Ok(mut mold) = MoldUdp64Cursor::new(raw) {
        for _ in 0..32 {
            match mold.next_block() {
                Ok(Some((_seq, block))) => {
                    let _ = ItchMessage::decode(block);
                }
                Ok(None) | Err(_) => break,
            }
        }
    }
    let _ = ItchMessage::decode(raw);

    // 3. CME SBE Headers, Repeating Groups & Book Entries
    let _ = SbeMessageHeader::decode(raw);
    let _ = SbeBookLevelEntry::decode(raw);
    if let Ok(mut grp) = SbeGroupCursor::new(raw) {
        for _ in 0..32 {
            let Some(entry) = grp.next_entry_bytes() else {
                break;
            };
            let _ = SbeBookLevelEntry::decode(entry);
        }
    }

    // 4. Databento DBN MBO 48-byte binary frame
    let _ = DbnMboRecord::decode(raw);

    // 5. STRX checksummed binary event journal
    let _ = JournalFrameHeader::decode(raw);
    let mut jr = JournalReader::new(raw);
    for _ in 0..32 {
        match jr.next_frame() {
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => break,
        }
    }

    // 6. IBKR TWS NUL-delimited fields & EVM Uniswap v3 Swap ABI log
    let _ = decode_ibkr_tws_fields(raw);
    let _ = decode_uniswap_v3_swap_log(raw);
}

/// Feeds an arbitrary untrusted UTF-8 string through every CSV and JSON parser in Stratyx.
pub fn exercise_all_text_parsers(text: &str) {
    let _ = parse_bars_csv(text, 100.0);
    let _ = parse_l3_events_csv(text, 100.0);
    let _ = parse_fundamentals_csv(text);
    let _ = parse_fills_csv(text);
    let _ = StrategySpec::from_json(text);
    let _ = evaluate_tca_json(text);
}

#[cfg(test)]
mod tests {
    use crate::{exercise_all_binary_decoders, exercise_all_text_parsers};

    struct SplitMix64(u64);

    impl SplitMix64 {
        fn next_u64(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }
    }

    #[test]
    fn binary_wire_decoders_never_panic_across_10000_adversarial_mutations() {
        let seeds: &[&[u8]] = &[
            b"",
            b"=",
            b"\x01",
            b"8=FIX.4.2\x019=99999\x0135=D\x0111=-9999999999999999999999\x01",
            b"STRX\x00\x01\x00\x01\xff\xff\xff\xff\xff\xff\xff\xff",
            b"A\x00\x01\x00\x00\x00\x00\x00\x00\x00\x01\x00\x00\x00\x00\x00\x00\x00\x09B",
            &[0xFF; 256],
            &[0x00; 256],
        ];
        for s in seeds {
            exercise_all_binary_decoders(s);
            for cut in 0..s.len() {
                exercise_all_binary_decoders(&s[..cut]);
            }
        }

        let mut rng = SplitMix64(0x5354_5241_5459_5831);
        let mut buf = [0_u8; 220];
        for iter in 0..10_000_usize {
            let len = (rng.next_u64() as usize) % buf.len();
            for chunk in buf[..len].chunks_mut(8) {
                let bytes = rng.next_u64().to_le_bytes();
                let n = chunk.len();
                chunk.copy_from_slice(&bytes[..n]);
            }
            // Periodically inject protocol magic headers (`STRX`, `8=FIX`, `A`, `0xFFFF`) to reach deep branches!
            if iter % 5 == 0 && len >= 4 {
                buf[0..4].copy_from_slice(b"STRX");
            } else if iter % 5 == 1 && len >= 6 {
                buf[0..6].copy_from_slice(b"8=FIX\x01");
            } else if iter % 5 == 2 && !buf.is_empty() {
                buf[0] = b'A';
            }
            exercise_all_binary_decoders(&buf[..len]);
        }
    }

    #[test]
    fn csv_and_json_parsers_never_panic_on_adversarial_and_corrupted_inputs() {
        let adversarial_strings = [
            "",
            "\n\n\n",
            ",,,,\n,,,,",
            "\"unterminated_quote,1,2,3",
            "symbol,open_ns,close_ns,open,high,low,close,volume\nAAPL,999999999999999999999999999,0,NaN,inf,-inf,-1,-99999999999999999999",
            "ts_ns,action,symbol,order_id,side,price,qty\n0,UNKNOWN_ACTION,TOOLONGSYMBOL123,-5,WRONG,1e309,-10",
            "symbol,period_end_ns,known_at_ns,metric,value\nAAPL,500,100,eps,2.50", // Look-ahead bias!
            "fill_ns,venue,symbol,side,qty,fill_price,mid_at_fill,mid_plus_1s,fee_cash\n1,V,AAPL,Buy,0,-1,NaN,0,0",
            "{",
            "{\"type\":\"avellaneda_stoikov\",\"risk_aversion_gamma\":-5,\"intensity_kappa\":0,\"volatility_ticks\":\"bad\"}",
            "{\"type\":\"unknown_strategy\"}",
            "{\"side\":\"Buy\",\"target_qty\":-100}",
        ];
        for s in adversarial_strings {
            exercise_all_text_parsers(s);
        }

        let mut rng = SplitMix64(0xCAFE_BABE_1234_5678);
        let alphabet = b"0123456789.,-\"'\n{}[]:aAbBsSeEINFnan\x00";
        for _ in 0..2_000 {
            let len = (rng.next_u64() as usize) % 96;
            let mut s = String::with_capacity(len);
            for _ in 0..len {
                let idx = (rng.next_u64() as usize) % alphabet.len();
                s.push(char::from(alphabet[idx]));
            }
            exercise_all_text_parsers(&s);
        }
    }
}
