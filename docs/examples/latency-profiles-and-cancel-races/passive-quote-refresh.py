import stratyx as sx


def run_race(signal_ns: int) -> sx.ReplayOutcome:
    csv_text = f"""ts_ns,action,symbol,order_id,side,price,qty
1000000,add,AAPL,1,Buy,185.00,50
1002000,add,AAPL,2,Sell,185.04,50
{signal_ns},add,AAPL,3,Sell,185.02,200
1090000,execute,AAPL,1,Sell,185.00,120
1150000,add,AAPL,4,Buy,184.92,100
1160000,add,AAPL,5,Sell,184.96,100
"""
    feed = sx.Feed.from_l3_csv(csv_text, 100.0)
    step = 0

    def quoter(ctx: sx.ReplayContext, bbo: sx.Bbo) -> None:
        nonlocal step
        step += 1
        if step == 1:
            ctx.buy_limit(bbo.bid, 25, post_only=True)
        elif step == 2:
            ctx.cancel_all()

    return feed.replay_custom("Cancel Race", quoter)


early = run_race(1040000)
late = run_race(1070000)
print(
    f"Early cancel (1040us) -> Fills: {early.fill_count}"
    f" | CancelRejects: {early.cancel_reject_races}"
    f" | PnL: {early.net_pnl_cash:+.2f}"
)
print(
    f"Late cancel  (1070us) -> Fills: {late.fill_count}"
    f" | CancelRejects: {late.cancel_reject_races}"
    f" | PnL: {late.net_pnl_cash:+.2f}"
)
