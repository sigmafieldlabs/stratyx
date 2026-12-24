import stratyx as sx

fx_feed = sx.datasets.l3_fx_spot_feed()
glft = fx_feed.replay(
    sx.Strategy.glft(
        gamma=0.8,
        sigma_ticks=0.5,
        intensity_a=2.5,
        kappa=1.5,
        quote_lots=20,
        max_inventory_lots=80,
    )
)

step = 0


def skewed_fx(ctx: sx.ReplayContext, bbo: sx.Bbo) -> None:
    global step
    step += 1
    if step % 12 != 1:
        return
    ctx.cancel_all()
    bid_off = 1 if bbo.imbalance < -0.10 else 0
    ask_off = 1 if bbo.imbalance > 0.10 else 0
    bid_px = (bbo.bid_ticks - bid_off) / 100000.0
    ask_px = (bbo.ask_ticks + ask_off) / 100000.0
    if ctx.inventory_lots < 60:
        ctx.buy_limit(bid_px, 20, post_only=True)
    if ctx.inventory_lots > -60:
        ctx.sell_limit(ask_px, 20, post_only=True)


custom = fx_feed.replay_custom("FX Imbalance Skew", skewed_fx)
for label, run in [("EURUSD GLFT  ", glft), ("EURUSD Skewed", custom)]:
    print(
        f"{label} -> Fills: {run.fill_count}"
        f" | End inv: {run.final_inventory_lots} lots"
        f" | PnL: {run.net_pnl_cash:+.4f}"
    )
