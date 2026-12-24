use stratyx::prelude::*;

fn main() -> Result<()> {
    let l3_csv = "\
ts_ns,action,symbol,order_id,side,price,qty
1792071000000000000,add,MSFT,1,Buy,415.00,100
1792071000005000000,add,MSFT,2,Sell,415.04,100
1792071000020000000,add,MSFT,3,Buy,414.99,120
1792071000025000000,add,MSFT,4,Sell,415.05,120
1792071000060000000,execute,MSFT,1,Sell,415.00,130
1792071000090000000,add,MSFT,5,Buy,415.00,90
1792071000130000000,execute,MSFT,2,Buy,415.04,130
1792071000160000000,execute,MSFT,5,Sell,415.00,110
";
    let bars_csv = "\
symbol,open_ns,close_ns,open,high,low,close,volume
MSFT,1000,2000,415.00,415.40,414.90,415.20,18500
MSFT,2000,3000,415.20,415.60,415.10,415.50,21200
";

    let l3_feed = Feed::from_l3_csv(l3_csv, 100.0)?;
    let bar_feed = Feed::from_bars_csv(bars_csv, 100.0)?;
    let strat = StrategySpec::avellaneda_stoikov()
        .quote_lots(10)
        .volatility_ticks(0.5)
        .build()?;
    let run = l3_feed.replay(strat).build()?;

    println!(
        "Custom L3: {} | {} events",
        l3_feed.symbol(),
        l3_feed.events().len()
    );
    println!(
        "Replay fills: {} | Net PnL: ${:.2}",
        run.results.fill_count, run.results.net_pnl_cash
    );
    println!("Custom bar feed symbol: {}", bar_feed.symbol());
    Ok(())
}
