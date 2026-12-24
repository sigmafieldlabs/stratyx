from stratyx import ExecMethod, datasets

feed = datasets.l3_equity_feed()
mandate = datasets.execution_mandate()

cmp = feed.compare_execution(
    mandate,
    [
        ExecMethod.almgren_chriss(1e-4, 0.0),
        ExecMethod.almgren_chriss(1e-4, 0.004),
        ExecMethod.obizhaeva_wang(0.18),
    ],
)
print(cmp)
cmp.show()

for traj in cmp.trajectories:
    s = traj["child_trade_sizes"]
    print(
        f"{traj['label']:<26} | s1={s[0]:7.1f} "
        f"s5={s[4]:6.1f} s10={s[9]:7.1f}"
    )
