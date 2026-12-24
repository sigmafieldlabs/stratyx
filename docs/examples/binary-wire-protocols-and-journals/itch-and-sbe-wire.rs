use stratyx::prelude::*;
use stratyx::wire::{
    ItchAddOrder, ItchHeader, ItchMessageType, MoldUdp64Header, SbeGroupHeader,
    SbeMdUpdateAction, SbePriceNull9,
};

fn main() -> Result<()> {
    let sym = SymbolId::new("AAPL")?;
    let bid_itch = ItchAddOrder {
        header: ItchHeader {
            msg_type: ItchMessageType::AddOrder,
            stock_locate: 1,
            tracking_number: 1,
            timestamp_ns: UnixNanos(1_500_000),
        },
        order_ref: VenueOrderId(9001),
        side: Side::Buy,
        shares: 100,
        stock_ascii: *b"AAPL    ",
        price_raw_1e4: 1_850_000,
        mpid: None,
    }
    .encode_no_mpid();
    let mold_hdr = MoldUdp64Header {
        session: *b"NASDAQITCH",
        sequence_number: 42,
        message_count: 1,
    }
    .encode();
    let mut datagram = [0_u8; 58];
    datagram[0..20].copy_from_slice(&mold_hdr);
    datagram[20..22].copy_from_slice(&(36_u16.to_be_bytes()));
    datagram[22..58].copy_from_slice(&bid_itch);

    let mut book = L3SlabBook::with_capacity(sym, L3BookCapacity::default())?;
    let mut cursor = MoldUdp64Cursor::new(&datagram)?;
    while let Some((seq, raw_msg)) = cursor.next_block()? {
        let msg = ItchMessage::decode(raw_msg)?;
        let t_w = UnixNanos(1_500_100);
        let t_l = UnixNanos(1_500_200);
        if let Some(ev) = msg.to_book_event(sym, 100, t_w, t_l) {
            let _ = book.apply_event(&ev);
        }
        println!(
            "ITCH MoldUDP64 seq={seq} best_bid_ticks={}",
            book.best_bid().map_or(0, |l| l.price.0),
        );
    }

    let sbe_hdr = SbeMessageHeader {
        block_length: 0,
        template_id: 46,
        schema_id: 1,
        version: 12,
    }
    .encode();
    let grp_hdr = SbeGroupHeader {
        block_length: 20,
        num_in_group: 1,
    }
    .encode();
    let lvl = SbeBookLevelEntry {
        price: SbePriceNull9(5_815_250_000_000),
        entry_size: 45,
        number_of_orders: 6,
        price_level: 1,
        update_action: SbeMdUpdateAction::New,
        side: Side::Sell,
    }
    .encode();
    let mut sbe_pkt = [0_u8; 32];
    sbe_pkt[0..8].copy_from_slice(&sbe_hdr);
    sbe_pkt[8..12].copy_from_slice(&grp_hdr);
    sbe_pkt[12..32].copy_from_slice(&lvl);

    let dec_hdr = SbeMessageHeader::decode(&sbe_pkt)?;
    let mut sbe_cur = SbeGroupCursor::new(&sbe_pkt[8..])?;
    if let Some(entry_bytes) = sbe_cur.next_entry_bytes() {
        let entry = SbeBookLevelEntry::decode(entry_bytes)?;
        let es_ticks = entry
            .price
            .to_price_ticks(250_000_000)
            .unwrap_or(PriceTicks::ZERO);
        println!(
            "CME SBE template={} level={} size={} es_ticks={}",
            dec_hdr.template_id,
            entry.price_level,
            entry.entry_size,
            es_ticks.0,
        );
    }

    let fix_hdr = FixSessionHeader {
        begin_string: b"FIX.4.2",
        sender_comp_id: b"STRATYX",
        target_comp_id: b"VENUE",
        msg_seq_num: 7,
        sending_time_utc: b"20261015-13:30:00.000",
    };
    let nos = FixNewOrderSingle {
        cl_ord_id: ClientOrderId(501),
        symbol: b"AAPL",
        side: Side::Buy,
        qty: LotQty(100),
        limit_price: Some((PriceTicks(18_504), 2)),
        tif: TimeInForce::Ioc,
    };
    let mut fix_buf = [0_u8; 256];
    let n = encode_fix_new_order_single(&fix_hdr, &nos, &mut fix_buf)?;
    let mut tags = FixTagCursor::new(&fix_buf[..n]);
    let mut parsed_px = 0_i64;
    let mut tag_count = 0_usize;
    while let Some(field) = tags.next_field()? {
        tag_count += 1;
        if field.tag == 44 {
            parsed_px = parse_fix_decimal_scaled(field.value, 2)?;
        }
    }
    println!("FIX 4.2 35=D bytes={n} tags={tag_count} tag44_ticks={parsed_px}");
    Ok(())
}
