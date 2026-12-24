import stratyx as sx

feed = sx.datasets.l3_equity_feed()
step_p = 0


def passive_maker(ctx: sx.ReplayContext, bbo: sx.Bbo) -> None:
    global step_p
    step_p += 1
    if step_p % 25 == 1:
        ctx.cancel_all()
        if bbo.microprice >= bbo.mid and ctx.inventory_lots < 60:
            ctx.buy_limit(bbo.bid, 20, post_only=True)
        if bbo.microprice <= bbo.mid and ctx.inventory_lots > -60:
            ctx.sell_limit(bbo.ask, 20, post_only=True)


step_c = 0


def cross_rejected(ctx: sx.ReplayContext, bbo: sx.Bbo) -> None:
    global step_c
    step_c += 1
    if step_c % 40 == 1:
        ctx.buy_limit(bbo.ask, 20, post_only=True)


maker = feed.replay_custom("Post-Only Maker", passive_maker)
guard = feed.replay_custom("Crossing Guard", cross_rejected)
print(
    f"Passive post-only -> Fills: {maker.fill_count}"
    f" | Maker: {maker.maker_fill_ratio * 100:.1f}%"
    f" | Net PnL: ${maker.net_pnl_cash:.2f}"
)
print(f"Marketable post-only fills (rejected at touch): {guard.fill_count}")
maker.show()
