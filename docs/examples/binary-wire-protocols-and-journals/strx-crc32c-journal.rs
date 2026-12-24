use stratyx::prelude::*;

fn main() -> Result<()> {
    let mut stream = [0_u8; 256];
    let mut offset = 0_usize;

    let records: [(u16, u64, u64, &[u8]); 3] = [
        (1, 1, 1_000_000, b"MKT:AAPL:18500:100"),
        (2, 2, 1_000_050, b"CMD:BUY:AAPL:18500:25"),
        (4, 3, 1_000_120, b"EXEC:FILL:501:18500:25"),
    ];
    for (kind, seq, ts, payload) in records {
        let written = append_journal_frame(
            &mut stream[offset..],
            kind,
            seq,
            UnixNanos(ts),
            payload,
        )?;
        offset += written;
    }
    println!("STRX journal written: frames=3 total_bytes={offset}");

    let mut reader = JournalReader::new(&stream[..offset]);
    while let Some(frame) = reader.next_frame()? {
        let text = std::str::from_utf8(frame.payload).unwrap_or("");
        println!(
            "  seq={} kind={} ts={} len={} checksum={:#010x} payload={text}",
            frame.header.sequence,
            frame.header.record_kind,
            frame.header.timestamp_ns.0,
            frame.header.payload_len,
            frame.header.payload_checksum,
        );
    }

    // Flip 1 bit inside frame #2's payload to verify tamper detection
    let mut corrupted = stream;
    corrupted[32 + 18 + 32 + 4] ^= 0x01;
    let mut bad_reader = JournalReader::new(&corrupted[..offset]);
    let first_ok = bad_reader.next_frame()?.is_some();
    let second_err = bad_reader.next_frame().is_err();
    println!(
        "Tamper check: frame1_ok={first_ok} \
         frame2_checksum_rejected={second_err}"
    );
    Ok(())
}
