use std::cell::RefCell;
use std::rc::Rc;

use stratyx::prelude::*;

fn main() -> Result<()> {
    let feed = datasets::l3_equity_feed()?;
    let maker = StrategySpec::avellaneda_stoikov()
        .risk_aversion(0.05)
        .order_intensity(1.2)
        .volatility_ticks(2.0)
        .horizon_sec(30.0)
        .quote_lots(25)
        .max_inventory_lots(250)
        .hysteresis_ticks(1)
        .build()?;
    let run = feed.replay(maker).build()?;

    let blotter = run.to_text();
    let blotter_lines: Vec<&str> = blotter.lines().collect();
    let max_cols = blotter_lines
        .iter()
        .map(|l| l.chars().count())
        .max()
        .unwrap_or(0);
    println!("Blotter lines={} max_width={max_cols}", blotter_lines.len());
    for line in blotter_lines.iter().take(4) {
        println!("{line}");
    }

    let captured: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&captured);
    set_show_handler(Some(Box::new(move |html| {
        sink.borrow_mut().push(html.to_owned());
        Ok(())
    })));
    run.show()?;
    set_show_handler(None);

    let pages = captured.borrow();
    let html = &pages[0];
    let svg_count = html.matches("<svg").count();
    let has_themes = html.contains("lg-light") && html.contains("lg-dark");
    println!(
        "Captured HTML: count={} doctype={} svgs={svg_count} \
         dual_logos={has_themes}",
        pages.len(),
        html.starts_with("<!DOCTYPE html>"),
    );
    Ok(())
}
