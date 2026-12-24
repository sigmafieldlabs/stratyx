---
description: Parse MoldUDP64/ITCH 5.0 multicast packets and CME SBE frames, stack-encode FIX 4.2 orders without heap allocations and verify checksummed STRX binary replay journals.
learn: microstructure/5.3
---

# Decode ITCH, CME SBE and replay journals

Direct-market-access (`DMA`) and colocation gateways cannot afford per-message heap allocations, UTF-8 `String` formatting, or IEEE-754 float parsing on the wire path. `stratyx::wire` operates strictly on borrowed byte slices (`&[u8]` and `&mut [u8]`) with zero OS socket coupling—achieving `4.0 ns` median `CME SBE` decode, `7.2 ns` median `MoldUDP64 + ITCH 5.0` decode, and `0` allocator calls across the entire `205 ns` in-memory tick-to-trade pipeline.

## Decode `MoldUDP64 / ITCH 5.0`, `CME SBE` and zero-alloc `FIX 4.2`

Three exchange wire codecs normalize raw venue packets directly into fixed-point `BookEvent`s and outbound order frames:

1. ** Equities multicast (`MoldUdp64Cursor` + `ItchMessage`):** Strips the `20`-byte big-endian `MoldUDP64` session/sequence header, iterates length-prefixed `NASDAQ TotalView-ITCH 5.0` blocks (`'A'`/`'F'` Add, `'E'` Execute, `'X'` Cancel, `'D'` Delete, `'U'` Replace), and scales `4`-decimal `$0.0001` prices (`price_raw_1e4`) into `PriceTicks` via integer division.
2. **Futures binary multicast (`SbeMessageHeader` + `SbeGroupCursor` + `SbeBookLevelEntry`):** Decodes little-endian `CME MDP 3.0` templates (such as `MDIncrementalRefreshBook46`, `template_id = 46`) and converts `PRICENULL9` ($10^{-9}$ fixed-exponent mantissas) into contract ticks (`250_000_000` mantissa units per `0.25`-point E-mini S&P tick).
3. **Zero-allocation `FIX 4.2 / 4.4` (`encode_fix_new_order_single` + `FixTagCursor`):** Writes `NewOrderSingle (35=D)` or `OrderCancelRequest (35=F)` directly into a stack `[u8; 256]` slice—reserving a fixed `5`-digit `9=00000\x01` slot backpatched in $O(1)$ time before appending the modulo-`256` Tag `10` checksum—and parses inbound ASCII decimal prices into scaled `i64` ticks via `parse_fix_decimal_scaled` with zero float rounding.

[itch-and-sbe-wire.rs](../../examples/binary-wire-protocols-and-journals/itch-and-sbe-wire.rs)

Each codec executes on stack buffers alone:

- **ITCH 5.0 over MoldUDP64:** Sequence `42` decodes the `36`-byte `'A'` `AddOrder` (`1,850,000` in `$0.0001` units $\div 100 = 18,500` penny ticks) and updates `L3SlabBook` best bid to `18,500`.
- **CME SBE:** Template `46` decodes level `1` ask depth (`45` contracts) and maps `5,815.25` (`5_815_250_000_000` mantissa $\div 250_000_000$) to exact `ES` tick `23,261`.
- **FIX 4.2:** `encode_fix_new_order_single` serializes a `157`-byte, `17`-tag `NewOrderSingle (35=D)` packet; scanning it back through `FixTagCursor` and `parse_fix_decimal_scaled(..., 2)` recovers exact limit price `18,504` (`$185.04`).

## Record and verify checksummed `STRX` replay journals

Every live OEMS session can persist normalized market ticks, outbound order commands, risk decisions, and execution reports into an append-only `STRX` binary journal for deterministic post-mortem replay. Each frame prefixes its payload with a `32`-byte big-endian `JournalFrameHeader` (half a `64`-byte CPU cache line):

| Offset | Field | Width | Purpose |
| --- | --- | --- | --- |
| `0..4` | `JOURNAL_MAGIC` | `4 B` | ASCII `"STRX"` framing signature |
| `4..8` | `version` + `record_kind` | `2 B + 2 B` | Schema version (`1`) & event tag (`1=MKT`, `2=CMD`, `3=RISK`, `4=EXEC`) |
| `8..16` | `sequence` | `8 B` | Strictly monotonic `u64` sequence number |
| `16..24` | `timestamp_ns` | `8 B` | Causal `UnixNanos` event timestamp |
| `24..32` | `payload_len` + `payload_checksum` | `4 B + 4 B` | Byte length and `32`-bit integrity digest |

[strx-crc32c-journal.rs](../../examples/binary-wire-protocols-and-journals/strx-crc32c-journal.rs)

`append_journal_frame` packs all `3` frames (`18`-, `21`-, and `22`-byte payloads plus `3 × 32`-byte headers) into `157` contiguous bytes with zero heap allocations. `JournalReader` validates the `"STRX"` magic bytes, enforces strictly increasing `sequence` numbers (`1`, `2`, `3`), and verifies each `32`-bit payload digest (`0x84698106`, `0x6187b7f4`, `0xdeab1da6`). Flipping a single bit inside frame `2`'s payload passes frame `1` (`frame1_ok = true`) and deterministically halts on frame `2` (`frame2_checksum_rejected = true`) before corrupted state can enter a replay book.

> [!NOTE]
> This chapter covers native Rust zero-allocation Tier-2 wire codecs (`stratyx::wire`) and binary journaling primitives used by `LiveEngineRunner` and custom exchange gateways.
