import stratyx as sx

feed = sx.datasets.l3_equity_feed()
step_u = 0


def unguarded(ctx: sx.ReplayContext, bbo: sx.Bbo) -> None:
    global step_u
    step_u += 1
    if step_u % 30 == 1:
        ctx.cancel_all()
        ctx.buy_limit(bbo.bid, 20, post_only=True)
        ctx.sell_limit(bbo.ask, 20, post_only=True)


step_g = 0


def sweep_guarded(ctx: sx.ReplayContext, bbo: sx.Bbo) -> None:
    global step_g
    step_g += 1
    if step_g % 15 == 1:
        ctx.cancel_all()
        if bbo.imbalance > -0.10 and ctx.inventory_lots < 40:
            ctx.buy_limit(bbo.bid, 20, post_only=True)
        if bbo.imbalance < 0.10 and ctx.inventory_lots > -40:
            ctx.sell_limit(bbo.ask, 20, post_only=True)


raw = feed.replay_custom("Unguarded Maker", unguarded)
safe = feed.replay_custom("Sweep-Guarded Maker", sweep_guarded)
print(
    f"Unguarded     -> Fills: {raw.fill_count}"
    f" | Maker: {raw.maker_fill_ratio * 100:.1f}%"
    f" | Net PnL: ${raw.net_pnl_cash:.2f}"
)
print(
    f"Sweep-guarded -> Fills: {safe.fill_count}"
    f" | Maker: {safe.maker_fill_ratio * 100:.1f}%"
    f" | Net PnL: ${safe.net_pnl_cash:.2f}"
)
safe.show()
