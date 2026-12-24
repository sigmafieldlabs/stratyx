use stratyx::core::OptionRight;
use stratyx::prelude::*;
use stratyx::strategy::american_baw_price;

fn main() -> Result<()> {
    for strike in [175.0, 185.0, 195.0] {
        let put_px = american_baw_price(
            OptionRight::Put,
            185.0,
            strike,
            0.5,
            0.24,
            0.05,
            0.0,
        );
        let call_no_div = american_baw_price(
            OptionRight::Call,
            185.0,
            strike,
            0.5,
            0.24,
            0.05,
            0.0,
        );
        let call_div = american_baw_price(
            OptionRight::Call,
            185.0,
            strike,
            0.5,
            0.24,
            0.05,
            0.04,
        );
        println!(
            "K=${strike:.0} -> Put: ${put_px:.4} \
             | Call (q=0%): ${call_no_div:.4} | Call (q=4%): ${call_div:.4}"
        );
    }
    Ok(())
}
