//! Standard `FIX 4.2 / 4.4` session recovery (`Logon`, `Logout`, `TestRequest`, `ResendRequest`,
//! `SequenceReset-GapFill`) and [`LoopbackWireTransport`] tests for `stratyx-live`.

use stratyx_core::{Result, TickScale};
use stratyx_live::{
    AdapterEndpointConfig, ExecutionGateway, FixExecutionAdapter, FixSessionState,
    LoopbackWireTransport, WireTransport,
};

#[test]
fn loopback_wire_transport_rejects_outbound_io_when_disconnected() {
    let mut tx = LoopbackWireTransport::default();
    assert!(!tx.is_connected());
    assert!(tx.send_text("hello").is_err());
    assert!(tx.send_bytes(b"hello").is_err());
}

#[test]
fn fix_session_logon_gap_recovery_and_logout_transition_cleanly() -> Result<()> {
    let scale = TickScale::standard_decimals(2)?;
    let mut fix = FixExecutionAdapter::new(
        AdapterEndpointConfig::paper("fix-gateway", "tcp://127.0.0.1:9878"),
        LoopbackWireTransport::connected(),
        "FIX.4.4",
        "STRATYX",
        "BROKER",
        scale,
    );
    fix.send_logon(30, false)?;
    assert_eq!(fix.session_state(), FixSessionState::LogonSent);

    fix.transport_mut()
        .push_inbound_bytes(b"8=FIX.4.4\x0135=A\x0134=1\x0110=000\x01".to_vec());
    let _ = fix.poll_execution_report()?;
    assert_eq!(fix.session_state(), FixSessionState::Active);

    // Out-of-order inbound sequence 5 triggers ResendRequest (35=2)
    fix.transport_mut()
        .push_inbound_bytes(b"8=FIX.4.4\x0135=0\x0134=5\x0110=000\x01".to_vec());
    let _ = fix.poll_execution_report()?;
    assert_eq!(fix.session_state(), FixSessionState::RecoveryAwaitingResend);

    // SequenceReset-GapFill (35=4, 36=6) restores Active session
    fix.transport_mut()
        .push_inbound_bytes(b"8=FIX.4.4\x0135=4\x01123=Y\x0136=6\x0110=000\x01".to_vec());
    let _ = fix.poll_execution_report()?;
    assert_eq!(fix.session_state(), FixSessionState::Active);
    assert_eq!(fix.expected_inbound_seq(), 6);

    fix.send_logout(Some("EOD"))?;
    fix.transport_mut()
        .push_inbound_bytes(b"8=FIX.4.4\x0135=5\x0134=6\x0110=000\x01".to_vec());
    let _ = fix.poll_execution_report()?;
    assert_eq!(fix.session_state(), FixSessionState::LoggedOut);
    Ok(())
}
