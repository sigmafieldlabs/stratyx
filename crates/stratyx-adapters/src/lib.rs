//! Public open-source Bring-Your-Own-Key (`BYOK`) market-data and brokerage/exchange venue
//! adapters for **Stratyx** (`P8`: `AD01`–`AD08`).
//!
//! ## Security & Credential Custody Boundary
//!
//! Every adapter in `stratyx-adapters` is auditable open-source infrastructure accepting explicit
//! caller-provided endpoint configurations ([`AdapterEndpointConfig`]) and pluggable
//! [`WireTransport`] streams. Stratyx never embeds API secrets, never reads undocumented host
//! keystores, and never scrapes unlicensed web pages. Persistent OS Keychain (`keyring`),
//! encrypted cloud vault storage, and OAuth2 token-refresh proxies live in the private
//! **SigmaField Trading** workstation layer.

#[cfg(feature = "net")]
pub mod net_transport;
pub mod signing;
pub mod transport;

#[cfg(feature = "alpaca")]
pub mod alpaca;
#[cfg(feature = "binance")]
pub mod binance;
#[cfg(feature = "databento")]
pub mod databento;
#[cfg(feature = "deribit")]
pub mod deribit;
#[cfg(feature = "evm-uniswap")]
pub mod evm_uniswap;
#[cfg(feature = "fix-gateway")]
pub mod fix_gateway;
#[cfg(feature = "hyperliquid")]
pub mod hyperliquid;
#[cfg(feature = "ibkr")]
pub mod ibkr;

use serde::{Deserialize, Serialize};
use stratyx_core::{AssetClass, VenueId};
use stratyx_live::VenueCapabilities;

#[cfg(feature = "net")]
pub use net_transport::{
    ParsedBinanceDepthSnapshot, ReqwestRestClient, TokioWsConfig, TokioWsTransport,
    parse_binance_rest_depth_snapshot,
};
pub use signing::{
    EcdsaRecoverableSig, Eip1559TxRequest, HmacSha256Signer, Secp256k1Eip712Signer,
    build_alpaca_auth, eip712_signing_hash, keccak256, sign_databento_cram_response,
};
pub use transport::{LoopbackWireTransport, WireTransport};

/// Deployment environment target (`Paper / Sandbox / Testnet` vs. `Live Production`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum AdapterEnvironment {
    /// Simulated brokerage paper account or crypto exchange testnet.
    PaperOrTestnet,
    /// Live capital production venue endpoint.
    LiveProduction,
}

/// Explicit caller-supplied endpoint configuration for a public BYOK venue adapter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AdapterEndpointConfig {
    /// Canonical adapter slug (for example `"alpaca"`, `"binance"`, `"databento"`).
    pub venue_slug: String,
    /// Paper/Testnet vs. Live production environment selector.
    pub environment: AdapterEnvironment,
    /// Primary WebSocket, FIX, or RPC endpoint URI.
    pub primary_endpoint: String,
    /// Optional secondary REST snapshot or historical recovery URI.
    pub rest_endpoint: Option<String>,
    /// Enable exchange-side `Cancel-On-Disconnect` (`COD`) when supported by venue.
    pub cancel_on_disconnect: bool,
}

impl AdapterEndpointConfig {
    /// Convenience constructor for a paper/testnet endpoint configuration.
    #[must_use]
    pub fn paper(slug: &str, endpoint: &str) -> Self {
        Self {
            venue_slug: slug.to_owned(),
            environment: AdapterEnvironment::PaperOrTestnet,
            primary_endpoint: endpoint.to_owned(),
            rest_endpoint: None,
            cancel_on_disconnect: true,
        }
    }
}

/// Metadata describing a compiled Tier-1 Stratyx venue connector.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AdapterDescriptor {
    /// Canonical lowercase venue slug.
    pub slug: String,
    /// Human-readable display title.
    pub display_name: String,
    /// Supported asset classes on this connector.
    pub asset_classes: Vec<AssetClass>,
    /// Execution capabilities advertised by the venue.
    pub capabilities: VenueCapabilities,
    /// Default paper/testnet endpoint URI for zero-friction onboarding.
    pub default_paper_endpoint: String,
}

#[cfg(any(
    feature = "databento",
    feature = "alpaca",
    feature = "ibkr",
    feature = "binance",
    feature = "deribit",
    feature = "hyperliquid",
    feature = "evm-uniswap",
    feature = "fix-gateway"
))]
fn build_descriptor(
    slug: &str,
    display_name: &str,
    asset_classes: &[AssetClass],
    capabilities: VenueCapabilities,
    default_paper_endpoint: &str,
) -> AdapterDescriptor {
    AdapterDescriptor {
        slug: slug.to_owned(),
        display_name: display_name.to_owned(),
        asset_classes: asset_classes.to_vec(),
        capabilities,
        default_paper_endpoint: default_paper_endpoint.to_owned(),
    }
}

/// Returns the catalog of Tier-1 BYOK venue connectors enabled via Cargo features in this build.
#[must_use]
pub fn enabled_tier1_adapters() -> Vec<AdapterDescriptor> {
    vec![
        #[cfg(feature = "databento")]
        build_descriptor(
            "databento",
            "Databento (DBN L1/L2/L3 Historical & Live)",
            &[
                AssetClass::Equity,
                AssetClass::Future,
                AssetClass::Option,
                AssetClass::Commodity,
            ],
            VenueCapabilities {
                venue_id: VenueId(101),
                supports_amend: false,
                supports_multi_leg_options: true,
                supports_cancel_on_disconnect: false,
                supports_post_only: false,
            },
            "tcp://lsg.databento.com:13000",
        ),
        #[cfg(feature = "alpaca")]
        build_descriptor(
            "alpaca",
            "Alpaca Markets (US Equities, Options & Crypto Paper/Live)",
            &[AssetClass::Equity, AssetClass::Option, AssetClass::Spot],
            VenueCapabilities {
                venue_id: VenueId(102),
                supports_amend: true,
                supports_multi_leg_options: true,
                supports_cancel_on_disconnect: false,
                supports_post_only: false,
            },
            "https://paper-api.alpaca.markets",
        ),
        #[cfg(feature = "ibkr")]
        build_descriptor(
            "ibkr",
            "Interactive Brokers (TWS / IB Gateway)",
            &[
                AssetClass::Equity,
                AssetClass::Future,
                AssetClass::Option,
                AssetClass::MultiLegOption,
                AssetClass::Fx,
                AssetClass::Rates,
                AssetClass::Credit,
                AssetClass::Commodity,
            ],
            VenueCapabilities {
                venue_id: VenueId(103),
                supports_amend: true,
                supports_multi_leg_options: true,
                supports_cancel_on_disconnect: true,
                supports_post_only: false,
            },
            "tcp://127.0.0.1:4002",
        ),
        #[cfg(feature = "binance")]
        build_descriptor(
            "binance",
            "Binance (Spot & USD-M / COIN-M Perpetuals)",
            &[AssetClass::Spot, AssetClass::CryptoPerpetual],
            VenueCapabilities {
                venue_id: VenueId(201),
                supports_amend: true,
                supports_multi_leg_options: false,
                supports_cancel_on_disconnect: true,
                supports_post_only: true,
            },
            "wss://testnet.binancefuture.com/ws-fapi/v1",
        ),
        #[cfg(feature = "deribit")]
        build_descriptor(
            "deribit",
            "Deribit (Crypto Options, Combos & Perpetuals)",
            &[
                AssetClass::Option,
                AssetClass::MultiLegOption,
                AssetClass::CryptoPerpetual,
                AssetClass::Future,
            ],
            VenueCapabilities {
                venue_id: VenueId(202),
                supports_amend: true,
                supports_multi_leg_options: true,
                supports_cancel_on_disconnect: true,
                supports_post_only: true,
            },
            "wss://test.deribit.com/ws/api/v2",
        ),
        #[cfg(feature = "hyperliquid")]
        build_descriptor(
            "hyperliquid",
            "Hyperliquid (On-Chain L1 CLOB Spot & Perpetuals)",
            &[AssetClass::Spot, AssetClass::CryptoPerpetual],
            VenueCapabilities {
                venue_id: VenueId(203),
                supports_amend: true,
                supports_multi_leg_options: false,
                supports_cancel_on_disconnect: true,
                supports_post_only: true,
            },
            "wss://api.hyperliquid-testnet.xyz/ws",
        ),
        #[cfg(feature = "evm-uniswap")]
        build_descriptor(
            "evm-uniswap",
            "Alloy EVM / Uniswap v3-v4 Concentrated Liquidity & Local Sim",
            &[AssetClass::DeFiAmmPool, AssetClass::Spot],
            VenueCapabilities {
                venue_id: VenueId(301),
                supports_amend: false,
                supports_multi_leg_options: false,
                supports_cancel_on_disconnect: false,
                supports_post_only: false,
            },
            "http://127.0.0.1:8545",
        ),
        #[cfg(feature = "fix-gateway")]
        build_descriptor(
            "fix-gateway",
            "Standard Institutional FIX 4.2 / 4.4 Order-Entry & Drop-Copy Initiator",
            &[
                AssetClass::Equity,
                AssetClass::Future,
                AssetClass::Option,
                AssetClass::MultiLegOption,
                AssetClass::Fx,
                AssetClass::Rates,
                AssetClass::Credit,
                AssetClass::Commodity,
            ],
            VenueCapabilities {
                venue_id: VenueId(401),
                supports_amend: true,
                supports_multi_leg_options: true,
                supports_cancel_on_disconnect: true,
                supports_post_only: true,
            },
            "tcp://127.0.0.1:9878",
        ),
    ]
}

#[cfg(test)]
mod tests {
    use stratyx_book::{ConcentratedAmmPool, OrderFlags, SelfTradePrevention, TimeInForce};
    use stratyx_core::{
        AccountId, Bps, ClientOrderId, LotQty, OptionLeg, PriceTicks, Result, Side, StrategyId,
        SymbolId, TickScale, UnixNanos, VenueId, VenueOrderId,
    };
    use stratyx_data::{DbnAction, DbnMboRecord};
    use stratyx_live::{ExecutionGateway, LiveExecutionReport, MarketDataFeed};
    use stratyx_oms::{Order, OrderState, OrderType};

    use crate::{
        AdapterEndpointConfig, LoopbackWireTransport,
        alpaca::AlpacaAdapter,
        binance::BinanceAdapter,
        databento::DatabentoAdapter,
        deribit::{DeribitAdapter, DeribitMassQuoteItem},
        enabled_tier1_adapters,
        evm_uniswap::{
            EvmUniswapSimGateway, ExactInputSingleCall, SELECTOR_EXACT_INPUT_SINGLE,
            decode_uniswap_v3_swap_log, encode_exact_input_single_calldata,
        },
        fix_gateway::FixExecutionAdapter,
        hyperliquid::HyperliquidAdapter,
        ibkr::IbkrTwsAdapter,
    };

    fn sample_order(sym: SymbolId, px: i64, post_only: bool) -> Order {
        Order {
            client_order_id: ClientOrderId(42),
            venue_order_id: None,
            strategy_id: StrategyId(1),
            account_id: AccountId(1),
            venue_id: VenueId(100),
            symbol: sym,
            side: Side::Buy,
            order_type: OrderType::Limit {
                limit_price: PriceTicks(px),
            },
            tif: TimeInForce::Gtc,
            flags: OrderFlags {
                post_only,
                post_only_slide: false,
                display_qty: None,
            },
            stp: SelfTradePrevention::CancelNewest,
            original_qty: LotQty(10),
            filled_qty: LotQty::ZERO,
            state: OrderState::New,
            created_ns: UnixNanos(1_000_000),
        }
    }

    #[test]
    fn all_eight_tier1_connectors_register_under_default_features() {
        let venues = enabled_tier1_adapters();
        assert_eq!(venues.len(), 8);
        assert!(venues.iter().any(|v| v.slug == "databento"));
        assert!(
            venues
                .iter()
                .any(|v| v.slug == "deribit" && v.capabilities.supports_multi_leg_options)
        );
        assert!(venues.iter().any(|v| v.slug == "evm-uniswap"));
        assert!(venues.iter().any(|v| v.slug == "fix-gateway"));
    }

    #[test]
    fn databento_alpaca_ibkr_and_binance_adapters_roundtrip_wire_frames() -> Result<()> {
        let sym = SymbolId::new("AAPL")?;
        let scale = TickScale::standard_decimals(2)?;

        // 1. Databento DBN MBO
        let mut db_tx = LoopbackWireTransport::connected();
        let rec = DbnMboRecord {
            ts_event: UnixNanos(100),
            ts_recv: UnixNanos(110),
            order_id: VenueOrderId(77),
            price_1e9: 185_500_000_000,
            size: 100,
            instrument_id: 1,
            action: DbnAction::Add,
            side: Side::Buy,
        };
        db_tx.push_inbound_bytes(rec.encode().to_vec());
        let mut db = DatabentoAdapter::new(
            AdapterEndpointConfig::paper("databento", "tcp://lsg.databento.com:13000"),
            db_tx,
            sym,
            10_000_000, // $0.01 tick in 1e-9 units
        );
        db.subscribe_book(sym)?;
        assert!(db.poll_next_event()?.is_some());

        // 2. Alpaca Markets JSON WS + Order
        let mut alp_tx = LoopbackWireTransport::connected();
        alp_tx.push_inbound_text(
            "{\"T\":\"q\",\"S\":\"AAPL\",\"bp\":185.25,\"bs\":200,\"t_ns\":999}",
        );
        let mut alp = AlpacaAdapter::new(
            AdapterEndpointConfig::paper("alpaca", "https://paper-api.alpaca.markets"),
            alp_tx,
            scale,
        );
        let _ = alp.submit_order(&sample_order(sym, 18_525, false))?;
        assert!(alp.poll_next_event()?.is_some());
        assert!(
            alp.transport_mut().drain_outbound_text()[0].contains("\"limit_price\":\"185.25\"")
        );

        // 3. Interactive Brokers TWS NUL-delimited + multi-leg BAG combo
        let mut ib_tx = LoopbackWireTransport::connected();
        ib_tx.push_inbound_bytes(crate::ibkr::encode_ibkr_tws_fields(&[
            "11", "42", "9001", "AAPL", "BOT", "10", "185.20", "12345",
        ]));
        let mut ib = IbkrTwsAdapter::new(
            AdapterEndpointConfig::paper("ibkr", "tcp://127.0.0.1:4002"),
            ib_tx,
            scale,
        );
        ib.submit_bag_combo_order(
            ClientOrderId(55),
            sym,
            Side::Buy,
            LotQty(1),
            PriceTicks(250),
            &[
                OptionLeg {
                    leg_symbol: SymbolId::new("AAPLC185")?,
                    side: Side::Buy,
                    ratio: 1,
                },
                OptionLeg {
                    leg_symbol: SymbolId::new("AAPLC190")?,
                    side: Side::Sell,
                    ratio: 1,
                },
            ],
        )?;
        assert!(matches!(
            ib.poll_execution_report()?,
            Some(LiveExecutionReport::Filled { .. })
        ));

        // 4. Binance GTX PostOnly & depthUpdate U..=u range tracking
        let btc = SymbolId::new("BTCUSDT")?;
        let mut bn_tx = LoopbackWireTransport::connected();
        bn_tx.push_inbound_text(
            "{\"e\":\"depthUpdate\",\"E\":1700000000000,\"s\":\"BTCUSDT\",\"U\":500,\"u\":502,\"b\":[[\"65000.50\",\"1.25\"]],\"a\":[]}",
        );
        let mut bn = BinanceAdapter::new(
            AdapterEndpointConfig::paper("binance", "wss://testnet.binancefuture.com/ws-fapi/v1"),
            bn_tx,
            scale,
            100.0,
        );
        let _ = bn.submit_order(&sample_order(btc, 6_500_050, true))?;
        assert!(bn.poll_next_event()?.is_some());
        assert_eq!(bn.last_sequence_range(), Some((500, 502)));
        assert!(bn.transport_mut().drain_outbound_text()[0].contains("\"timeInForce\":\"GTX\""));
        Ok(())
    }

    #[test]
    fn deribit_hyperliquid_evm_uniswap_and_fix_adapters_roundtrip_wire_frames() -> Result<()> {
        let scale = TickScale::standard_decimals(2)?;
        let eth = SymbolId::new("ETHPERP")?;

        // 5. Deribit JSON-RPC 2.0 MMP + mass_quote
        let db_tx = LoopbackWireTransport::connected();
        let mut deribit = DeribitAdapter::new(
            AdapterEndpointConfig::paper("deribit", "wss://test.deribit.com/ws/api/v2"),
            db_tx.clone(),
            scale,
        );
        deribit.configure_mmp("eth", 5, 10, 50.0, 25.0)?;
        deribit.submit_mass_quote(
            "eth_surface",
            &[DeribitMassQuoteItem {
                symbol: eth,
                side: Side::Buy,
                price: PriceTicks(350_000),
                qty: LotQty(5),
            }],
        )?;
        let sent = deribit.transport_mut().drain_outbound_text();
        assert!(sent[0].contains("private/set_mmp_config"));
        assert!(sent[1].contains("private/mass_quote"));

        // 6. Hyperliquid ALO order + scheduleCancel dead-man's switch
        let mut hl = HyperliquidAdapter::new(
            AdapterEndpointConfig::paper("hyperliquid", "wss://api.hyperliquid-testnet.xyz/ws"),
            LoopbackWireTransport::connected(),
            scale,
            1_700_000_000_000,
        );
        let _ = hl.submit_order(&sample_order(eth, 350_000, true))?;
        hl.arm_schedule_cancel(1_700_000_015_000)?;
        let hl_out = hl.transport_mut().drain_outbound_text();
        assert!(hl_out[0].contains("\"tif\":\"Alo\""));
        assert!(hl_out[1].contains("\"scheduleCancel\""));

        // 7. Alloy EVM / Uniswap v3 ABI Calldata + Swap log + Local ConcentratedAmmPool sim
        let calldata = encode_exact_input_single_calldata(&ExactInputSingleCall {
            token_in: [0x11; 20],
            token_out: [0x22; 20],
            fee_pips: 500,
            recipient: [0x33; 20],
            deadline_sec: 1_800_000_000,
            amount_in: 1_000_000,
            amount_out_minimum: 995_000,
        });
        assert_eq!(calldata.len(), 260);
        assert_eq!(&calldata[0..4], &SELECTOR_EXACT_INPUT_SINGLE);
        let mut log_bytes = vec![0_u8; 160];
        log_bytes[16..32].copy_from_slice(&(-500_i128).to_be_bytes());
        log_bytes[48..64].copy_from_slice(&(1_750_000_i128).to_be_bytes());
        let decoded = decode_uniswap_v3_swap_log(&log_bytes)?;
        assert_eq!(decoded.amount0, -500);
        assert_eq!(decoded.amount1, 1_750_000);

        let mut pool = ConcentratedAmmPool::new(3_500.0, Bps(5), 10)?;
        pool.mint_range(80_000, 83_000, 500_000.0)?;
        let mut evm_gw = EvmUniswapSimGateway::new(pool, scale);
        let _ = evm_gw.submit_order(&sample_order(eth, 350_000, false))?;
        assert!(matches!(
            evm_gw.poll_execution_report()?,
            Some(LiveExecutionReport::Filled { .. })
        ));

        // 8. Institutional FIX 4.4 Order-Entry & Drop-Copy ExecutionReport (35=8)
        let aapl = SymbolId::new("AAPL")?;
        let mut fix_tx = LoopbackWireTransport::connected();
        fix_tx.push_inbound_bytes(
            b"8=FIX.4.4\x019=00080\x0135=8\x0139=2\x0111=42\x0137=9988\x0155=AAPL\x0154=1\x0131=185.25\x0132=10\x0110=000\x01"
                .to_vec(),
        );
        let mut fix = FixExecutionAdapter::new(
            AdapterEndpointConfig::paper("fix-gateway", "tcp://127.0.0.1:9878"),
            fix_tx,
            "FIX.4.4",
            "STRATYX",
            "BROKER",
            scale,
        );
        let _ = fix.submit_order(&sample_order(aapl, 18_525, false))?;
        fix.send_heartbeat(Some(b"PING1"))?;
        assert_eq!(fix.transport_mut().drain_outbound_bytes().len(), 2);
        assert!(matches!(
            fix.poll_execution_report()?,
            Some(LiveExecutionReport::Filled {
                fill_price: PriceTicks(18_525),
                fill_qty: LotQty(10),
                ..
            })
        ));
        Ok(())
    }

    #[test]
    fn hmac_cram_eip712_eip1559_signing_and_fix_resend_recovery_pass() -> Result<()> {
        use crate::fix_gateway::FixSessionState;
        use crate::signing::{
            Eip1559TxRequest, HmacSha256Signer, Secp256k1Eip712Signer, build_alpaca_auth,
            sign_databento_cram_response,
        };

        // 1. HMAC-SHA256 Binance query & Deribit auth RPC + Databento CRAM-SHA256 + Alpaca headers
        let hmac = HmacSha256Signer::new(
            b"NhqPtmdSJYdKjVHjA7PZj4Mge3R5YNiP1e3UZjInClVN65XAbvqqM6A7H5fATj0j",
        )?;
        let signed_q =
            hmac.sign_binance_query("symbol=LTCBTC&side=BUY", 1_499_827_319_559, 5_000)?;
        assert!(signed_q.contains("&signature=") && signed_q.len() > 90);
        let deribit_auth = hmac.sign_deribit_auth_rpc("client1", 1_700_000_000_000, "n123", 1)?;
        assert!(deribit_auth.contains("\"grant_type\":\"client_signature\""));
        let cram =
            sign_databento_cram_response("db-secretkey98765", "cram=challenge123", "GLBX.MDP3")?;
        assert!(cram.starts_with("auth=") && cram.contains("-98765|dataset=GLBX.MDP3"));
        let (alp_hdrs, alp_ws) = build_alpaca_auth("PKTEST", "SKTEST");
        assert_eq!(alp_hdrs[0].0, "APCA-API-KEY-ID");
        assert!(alp_ws.contains("\"action\":\"auth\""));

        // 2. Secp256k1 EVM address, Hyperliquid EIP-712 L1 action signature, and EIP-1559 raw signed tx
        let evm_signer = Secp256k1Eip712Signer::from_hex(
            "0xac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80",
        )?;
        // Well-known Hardhat/Foundry account #0 address: 0xf39Fd6e51aad88F6F4ce6aB8827279cffFb92266
        assert_eq!(
            hex::encode(evm_signer.evm_address()),
            "f39fd6e51aad88f6f4ce6ab8827279cfffb92266"
        );
        let hl_sig = evm_signer.sign_hyperliquid_l1_action(
            false,
            "{\"type\":\"scheduleCancel\"}",
            1_700_000_000_000,
        )?;
        assert!(hl_sig.v == 27 || hl_sig.v == 28);
        assert!(hl_sig.to_hyperliquid_json().contains("\"r\":\"0x"));

        let raw_tx = evm_signer.encode_and_sign_eip1559_tx(&Eip1559TxRequest {
            chain_id: 42_161,
            nonce: 7,
            max_priority_fee_per_gas: 100_000_000,
            max_fee_per_gas: 500_000_000,
            gas_limit: 180_000,
            to: [0xEE; 20],
            value_wei: 0,
            calldata: vec![0x41, 0x4b, 0xf3, 0x89],
        })?;
        assert_eq!(raw_tx[0], 0x02); // EIP-1559 Type-2 envelope prefix!
        assert!(raw_tx.len() > 80);

        // 3. Full FIX 4.4 Session State Machine: Logon -> TestRequest auto-Heartbeat -> Seq Gap ResendRequest -> GapFill
        let scale = TickScale::standard_decimals(2)?;
        let mut fix = FixExecutionAdapter::new(
            AdapterEndpointConfig::paper("fix-gateway", "tcp://127.0.0.1:9878"),
            LoopbackWireTransport::connected(),
            "FIX.4.4",
            "STRATYX",
            "EXCH",
            scale,
        );
        fix.send_logon(30, true)?;
        assert_eq!(fix.session_state(), FixSessionState::LogonSent);

        // Counterparty sends Logon (seq=1), TestRequest (seq=2, 112=PING99), then jumps to ExecutionReport (seq=5 -> GAP 3..4!)
        fix.transport_mut()
            .push_inbound_bytes(b"8=FIX.4.4\x0135=A\x0134=1\x0110=000\x01".to_vec());
        let _ = fix.poll_execution_report()?;
        assert_eq!(fix.session_state(), FixSessionState::Active);

        fix.transport_mut()
            .push_inbound_bytes(b"8=FIX.4.4\x0135=1\x0134=2\x01112=PING99\x0110=000\x01".to_vec());
        let _ = fix.poll_execution_report()?;

        fix.transport_mut()
            .push_inbound_bytes(b"8=FIX.4.4\x0135=0\x0134=5\x0110=000\x01".to_vec());
        let _ = fix.poll_execution_report()?;
        assert_eq!(fix.session_state(), FixSessionState::RecoveryAwaitingResend);

        let sent = fix.transport_mut().drain_outbound_bytes();
        // Outbound frames: [0] Logon (35=A), [1] Auto-Heartbeat (35=0, 112=PING99), [2] Auto-ResendRequest (35=2, 7=3)
        assert_eq!(sent.len(), 3);
        assert!(String::from_utf8_lossy(&sent[1]).contains("112=PING99"));
        assert!(String::from_utf8_lossy(&sent[2]).contains("35=2\x01"));
        assert!(String::from_utf8_lossy(&sent[2]).contains("7=3\x01"));

        // Counterparty sends SequenceReset-GapFill (35=4, 36=6) -> session recovers to Active with expected_inbound_seq == 6!
        fix.transport_mut()
            .push_inbound_bytes(b"8=FIX.4.4\x0135=4\x01123=Y\x0136=6\x0110=000\x01".to_vec());
        let _ = fix.poll_execution_report()?;
        assert_eq!(fix.session_state(), FixSessionState::Active);
        assert_eq!(fix.expected_inbound_seq(), 6);

        #[cfg(feature = "net")]
        {
            use crate::net_transport::parse_binance_rest_depth_snapshot;
            let snap = parse_binance_rest_depth_snapshot(
                r#"{"lastUpdateId":1024,"bids":[["65000.00","1.50"]],"asks":[["65001.00","2.00"]]}"#,
                scale,
                100.0,
            )?;
            assert_eq!(snap.last_update_id, 1024);
            assert_eq!(snap.bids[0], (PriceTicks(6_500_000), LotQty(150)));
        }
        Ok(())
    }

    #[cfg(feature = "net")]
    #[tokio::test]
    async fn tokio_ws_transport_streams_frames_over_live_async_websocket() -> Result<()> {
        use crate::{TokioWsConfig, TokioWsTransport, WireTransport};
        use futures_util::{SinkExt as _, StreamExt as _};
        use std::time::Duration;
        use tokio::net::TcpListener;
        use tokio_tungstenite::tungstenite::Message;

        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| stratyx_core::Error::invalid("tcp_bind", e.to_string()))?;
        let addr = listener
            .local_addr()
            .map_err(|e| stratyx_core::Error::invalid("local_addr", e.to_string()))?;

        let server = tokio::spawn(async move {
            if let Ok((tcp, _)) = listener.accept().await
                && let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await
                && let Some(Ok(Message::Text(txt))) = ws.next().await
            {
                let _ = ws.send(Message::Text(format!("ACK:{txt}").into())).await;
            }
        });

        let mut client = TokioWsTransport::spawn_on(
            &tokio::runtime::Handle::current(),
            TokioWsConfig::new(format!("ws://{addr}")),
        )?;

        for _ in 0..40 {
            if client.is_connected() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(client.is_connected());
        client.send_text("SUBSCRIBE_BTC")?;

        let mut received = None;
        for _ in 0..40 {
            if let Some(msg) = client.recv_text()? {
                received = Some(msg);
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(received.as_deref(), Some("ACK:SUBSCRIBE_BTC"));
        client.shutdown();
        let _ = server.await;
        Ok(())
    }
}
