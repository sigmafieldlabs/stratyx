//! Alloy EVM / `Uniswap v3-v4` Concentrated Liquidity ABI Calldata Encoder, `Swap` Event Decoder,
//! and deterministic local `ConcentratedAmmPool` execution simulator (`AD07`).

use std::collections::VecDeque;

use stratyx_book::ConcentratedAmmPool;
use stratyx_core::{
    ClientOrderId, Error, LiquidityRole, LotQty, Result, Side, TickScale, VenueId, VenueOrderId,
};
use stratyx_live::{ConnectionHealth, ExecutionGateway, LiveExecutionReport, VenueCapabilities};
use stratyx_oms::Order;

/// Canonical 4-byte Solidity function selector for `ISwapRouter::exactInputSingle`.
pub const SELECTOR_EXACT_INPUT_SINGLE: [u8; 4] = [0x41, 0x4b, 0xf3, 0x89];

/// Canonical 4-byte Solidity function selector for `INonfungiblePositionManager::mint`.
pub const SELECTOR_POSITION_MINT: [u8; 4] = [0x88, 0x31, 0x64, 0x56];

/// Parameters for ABI-encoding `ISwapRouter::exactInputSingle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExactInputSingleCall {
    /// 20-byte `tokenIn` contract address.
    pub token_in: [u8; 20],
    /// 20-byte `tokenOut` contract address.
    pub token_out: [u8; 20],
    /// Pool fee tier in hundredths of a bip (e.g., `500` = `5 bps`, `3000` = `30 bps`).
    pub fee_pips: u32,
    /// 20-byte recipient address.
    pub recipient: [u8; 20],
    /// Transaction expiry UNIX timestamp (`seconds`).
    pub deadline_sec: u64,
    /// Exact input token quantity (`u128` base units).
    pub amount_in: u128,
    /// Slippage protection minimum output token quantity (`u128` base units).
    pub amount_out_minimum: u128,
}

/// Decoded 160-byte payload from a `Uniswap v3` `Swap(address,address,int256,int256,uint160,uint128,int24)` log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodedUniswapV3SwapLog {
    /// Signed `amount0` delta (low 128 bits).
    pub amount0: i128,
    /// Signed `amount1` delta (low 128 bits).
    pub amount1: i128,
    /// Post-swap `sqrtPriceX96` (low 128 bits).
    pub sqrt_price_x96_low: u128,
    /// Active pool `liquidity`.
    pub liquidity: u128,
    /// Post-swap pool `tick` (`int24`).
    pub tick: i32,
}

fn push_word_address(out: &mut Vec<u8>, addr: &[u8; 20]) {
    out.extend_from_slice(&[0_u8; 12]);
    out.extend_from_slice(addr);
}

fn push_word_u128(out: &mut Vec<u8>, val: u128) {
    out.extend_from_slice(&[0_u8; 16]);
    out.extend_from_slice(&val.to_be_bytes());
}

/// Parameters for ABI-encoding `INonfungiblePositionManager::mint` (`Uniswap v3` LP range).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MintPositionCall {
    /// 20-byte `token0` contract address.
    pub token0: [u8; 20],
    /// 20-byte `token1` contract address.
    pub token1: [u8; 20],
    /// Pool fee tier in hundredths of a bip (`500`, `3000`, `10000`).
    pub fee_pips: u32,
    /// Lower concentrated tick boundary (`int24`).
    pub tick_lower: i32,
    /// Upper concentrated tick boundary (`int24`).
    pub tick_upper: i32,
    /// Desired `token0` deposit (`u128`).
    pub amount0_desired: u128,
    /// Desired `token1` deposit (`u128`).
    pub amount1_desired: u128,
    /// Recipient wallet address.
    pub recipient: [u8; 20],
    /// Expiry UNIX timestamp (`seconds`).
    pub deadline_sec: u64,
}

fn push_word_i32(out: &mut Vec<u8>, val: i32) {
    let fill = if val < 0 { 0xff_u8 } else { 0x00_u8 };
    out.extend_from_slice(&[fill; 28]);
    out.extend_from_slice(&val.to_be_bytes());
}

/// Encodes `INonfungiblePositionManager::mint` into a 356-byte (`4 + 11 * 32`) EVM calldata vector.
#[must_use]
pub fn encode_position_mint_calldata(call: &MintPositionCall) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + 11 * 32);
    out.extend_from_slice(&SELECTOR_POSITION_MINT);
    push_word_address(&mut out, &call.token0);
    push_word_address(&mut out, &call.token1);
    push_word_u128(&mut out, u128::from(call.fee_pips));
    push_word_i32(&mut out, call.tick_lower);
    push_word_i32(&mut out, call.tick_upper);
    push_word_u128(&mut out, call.amount0_desired);
    push_word_u128(&mut out, call.amount1_desired);
    push_word_u128(&mut out, 0); // amount0Min
    push_word_u128(&mut out, 0); // amount1Min
    push_word_address(&mut out, &call.recipient);
    push_word_u128(&mut out, u128::from(call.deadline_sec));
    out
}

/// Converts a `Uniswap v3` `slot0` `sqrtPriceX96` fixed-point `u128` into a floating-point spot price.
#[must_use]
pub fn decode_slot0_sqrt_price_x96(sqrt_price_x96: u128, decimals0: i32, decimals1: i32) -> f64 {
    let q96 = 79_228_162_514_264_337_593_543_950_336.0_f64; // 2^96
    let ratio = (sqrt_price_x96 as f64) / q96;
    let raw_price = ratio * ratio;
    raw_price * libm::pow(10.0, f64::from(decimals0 - decimals1))
}

/// Encodes `ISwapRouter::exactInputSingle` into a 260-byte (`4 + 8 * 32`) EVM calldata vector.
#[must_use]
pub fn encode_exact_input_single_calldata(call: &ExactInputSingleCall) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + 8 * 32);
    out.extend_from_slice(&SELECTOR_EXACT_INPUT_SINGLE);
    push_word_address(&mut out, &call.token_in);
    push_word_address(&mut out, &call.token_out);
    push_word_u128(&mut out, u128::from(call.fee_pips));
    push_word_address(&mut out, &call.recipient);
    push_word_u128(&mut out, u128::from(call.deadline_sec));
    push_word_u128(&mut out, call.amount_in);
    push_word_u128(&mut out, call.amount_out_minimum);
    push_word_u128(&mut out, 0); // sqrtPriceLimitX96 = 0 (unbounded within amountOutMinimum)
    out
}

/// Decodes a 160-byte (`5 * 32` words) `Uniswap v3` `Swap` log data buffer.
///
/// # Errors
///
/// Returns [`Error::ProtocolDecode`] if `data.len() < 160`.
pub fn decode_uniswap_v3_swap_log(data: &[u8]) -> Result<DecodedUniswapV3SwapLog> {
    if data.len() < 160 {
        return Err(Error::ProtocolDecode {
            protocol: "EVM_UNISWAP_V3",
            reason: String::from("Uniswap v3 Swap log requires 5 ABI words (160 bytes)"),
        });
    }
    let read_i128 = |word_idx: usize| -> i128 {
        let base = word_idx * 32 + 16;
        let mut arr = [0_u8; 16];
        arr.copy_from_slice(&data[base..base + 16]);
        i128::from_be_bytes(arr)
    };
    let read_u128 = |word_idx: usize| -> u128 {
        let base = word_idx * 32 + 16;
        let mut arr = [0_u8; 16];
        arr.copy_from_slice(&data[base..base + 16]);
        u128::from_be_bytes(arr)
    };
    let tick_base = 4 * 32 + 28;
    let tick = i32::from_be_bytes([
        data[tick_base],
        data[tick_base + 1],
        data[tick_base + 2],
        data[tick_base + 3],
    ]);
    Ok(DecodedUniswapV3SwapLog {
        amount0: read_i128(0),
        amount1: read_i128(1),
        sqrt_price_x96_low: read_u128(2),
        liquidity: read_u128(3),
        tick,
    })
}

/// Deterministic local `Uniswap v3` execution gateway simulating exact-input swaps against a
/// multi-tick [`ConcentratedAmmPool`] prior to mainnet / Flashbots bundle broadcast (`AD07`).
#[derive(Debug)]
pub struct EvmUniswapSimGateway {
    pool: ConcentratedAmmPool,
    tick_scale: TickScale,
    next_tx_id: u64,
    reports: VecDeque<LiveExecutionReport>,
}

impl EvmUniswapSimGateway {
    /// Wraps a [`ConcentratedAmmPool`] as a local pre-broadcast [`ExecutionGateway`].
    #[must_use]
    pub const fn new(pool: ConcentratedAmmPool, tick_scale: TickScale) -> Self {
        Self {
            pool,
            tick_scale,
            next_tx_id: 700_000,
            reports: VecDeque::new(),
        }
    }

    /// Current simulated pool spot price.
    #[must_use]
    pub fn spot_price(&self) -> f64 {
        self.pool.spot_price()
    }
}

impl ExecutionGateway for EvmUniswapSimGateway {
    fn capabilities(&self) -> VenueCapabilities {
        VenueCapabilities {
            venue_id: VenueId(301),
            supports_amend: false,
            supports_multi_leg_options: false,
            supports_cancel_on_disconnect: false,
            supports_post_only: false,
        }
    }

    fn health(&self) -> ConnectionHealth {
        ConnectionHealth::Healthy
    }

    fn submit_order(&mut self, order: &Order) -> Result<Option<VenueOrderId>> {
        let vid = VenueOrderId(self.next_tx_id);
        self.next_tx_id = self.next_tx_id.saturating_add(1);

        // Side::Sell sells base token0 for quote token1 (`zero_for_one = true`);
        // Side::Buy buys base token0 using quote amount approximated at current pool spot!
        let (zero_for_one, amount_in) = match order.side {
            Side::Sell => (true, order.original_qty.0 as f64),
            Side::Buy => (
                false,
                (order.original_qty.0 as f64) * self.pool.spot_price(),
            ),
        };
        let swap = self.pool.swap_exact_in(zero_for_one, amount_in)?;
        let eff_px = if zero_for_one {
            swap.amount_out / swap.amount_in
        } else {
            swap.amount_in / swap.amount_out.max(1e-12)
        };
        let fill_ticks = self.tick_scale.price_f64_to_ticks_nearest(eff_px)?;

        self.reports.push_back(LiveExecutionReport::Filled {
            client_order_id: order.client_order_id,
            venue_order_id: vid,
            symbol: order.symbol,
            side: order.side,
            fill_price: fill_ticks,
            fill_qty: LotQty(order.original_qty.0),
            role: LiquidityRole::Taker,
            timestamp_ns: order.created_ns,
        });
        Ok(Some(vid))
    }

    fn cancel_order(&mut self, _client_order_id: ClientOrderId) -> Result<()> {
        Ok(())
    }

    fn poll_execution_report(&mut self) -> Result<Option<LiveExecutionReport>> {
        Ok(self.reports.pop_front())
    }
}
