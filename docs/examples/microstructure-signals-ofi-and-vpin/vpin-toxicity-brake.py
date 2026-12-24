from stratyx import datasets


class VpinToxicityMaker:
    def __init__(self):
        self.steps = 0
        self.fills = 0
        self.tox_ema = 0.0

    def on_book_top(self, ctx, bbo):
        self.tox_ema = 0.85 * self.tox_ema + 0.15 * abs(bbo.imbalance)
        self.steps += 1
        if self.steps % 6 != 0:
            return
        ctx.cancel_all()
        widen = 0.02 if self.tox_ema > 0.30 else 0.0
        if ctx.inventory_lots < 60:
            ctx.buy_limit(bbo.bid - widen, 15, post_only=True)
        if ctx.inventory_lots > -60:
            ctx.sell_limit(bbo.ask + widen, 15, post_only=True)

    def on_fill(self, _oid, _side, _px, _qty):
        self.fills += 1


feed = datasets.l3_equity_feed()
maker = VpinToxicityMaker()
run = feed.replay_custom("VpinToxicityMaker", maker)
print(run)
run.show()
print(
    f"tracked_fills={maker.fills} | final_tox={maker.tox_ema:.3f}"
)
