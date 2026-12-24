import stratyx as sx

feed = sx.datasets.l3_equity_feed()
stats = {"steps": 0, "buy_tilt": 0, "sell_tilt": 0, "sample": ""}


def inspect_bbo(ctx: sx.ReplayContext, bbo: sx.Bbo) -> None:
    stats["steps"] += 1
    if bbo.imbalance > 0.15:
        stats["buy_tilt"] += 1
        if not stats["sample"]:
            stats["sample"] = (
                f"Bid ${bbo.bid:.2f} x {bbo.bid_qty}"
                f" | Ask ${bbo.ask:.2f} x {bbo.ask_qty}"
                f" | Mid ${bbo.mid:.4f}"
                f" | Micro ${bbo.microprice:.4f}"
                f" | Imb {bbo.imbalance:+.3f}"
            )
    elif bbo.imbalance < -0.15:
        stats["sell_tilt"] += 1


feed.replay_custom("Microprice Audit", inspect_bbo)
print(
    f"BBO updates: {stats['steps']}"
    f" | Buy-tilted: {stats['buy_tilt']}"
    f" | Sell-tilted: {stats['sell_tilt']}"
)
print(stats["sample"])
