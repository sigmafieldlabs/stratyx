from stratyx import datasets


class MicropriceSniper:
    def __init__(self):
        self.ticks = 0
        self.filled_lots = 0

    def on_book_top(self, ctx, bbo):
        self.ticks += 1
        if self.ticks % 8 != 0:
            return
        ctx.cancel_all()
        edge = (bbo.microprice - bbo.mid) * 100.0
        if edge > 0.35 and ctx.inventory_lots < 40:
            ctx.buy_limit(bbo.bid, 20, post_only=True)
        elif edge < -0.35 and ctx.inventory_lots > -40:
            ctx.sell_limit(bbo.ask, 20, post_only=True)

    def on_fill(self, _oid, _side, _px, qty):
        self.filled_lots += int(qty)


feed = datasets.l3_equity_feed()
sniper = MicropriceSniper()
run = feed.replay_custom("MicropriceSniper", sniper)
print(run)
run.show()
print(
    f"filled_lots={sniper.filled_lots} "
    f"| net_pnl=${run.net_pnl_cash:.2f}"
)
