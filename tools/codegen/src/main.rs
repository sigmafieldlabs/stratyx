//! Generates (or verifies with `--check`) canonical JSON Schemas under `schema/` from Stratyx Rust
//! types (`schemars`).

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use schemars::schema_for;
use stratyx_analytics::{CscvPboResult, ImplementationShortfallBreakdown, VenueScorecard};
use stratyx_api::{ExecMethod, OrderMandate, RiskPolicy, StrategySpec};
use stratyx_core::InstrumentSpec;
use stratyx_reports::{Report, TearsheetSummary};

fn process_schema(
    dir: &Path,
    filename: &str,
    schema: &schemars::Schema,
    check_only: bool,
    drifted: &mut Vec<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut json = serde_json::to_string_pretty(schema)?;
    json.push('\n');
    let target = dir.join(filename);
    if check_only {
        match fs::read_to_string(&target) {
            Ok(existing) if existing == json => {}
            _ => drifted.push(filename.to_owned()),
        }
    } else {
        fs::write(target, json)?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let check_only = env::args().any(|arg| arg == "--check");
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .ok_or("failed to resolve workspace root from tools/codegen")?;
    let schema_dir = root.join("schema");
    if !check_only {
        fs::create_dir_all(&schema_dir)?;
    }

    let mut drifted = Vec::new();
    process_schema(
        &schema_dir,
        "instrument-spec.schema.json",
        &schema_for!(InstrumentSpec),
        check_only,
        &mut drifted,
    )?;
    process_schema(
        &schema_dir,
        "strategy-spec.schema.json",
        &schema_for!(StrategySpec),
        check_only,
        &mut drifted,
    )?;
    process_schema(
        &schema_dir,
        "exec-method.schema.json",
        &schema_for!(ExecMethod),
        check_only,
        &mut drifted,
    )?;
    process_schema(
        &schema_dir,
        "order-mandate.schema.json",
        &schema_for!(OrderMandate),
        check_only,
        &mut drifted,
    )?;
    process_schema(
        &schema_dir,
        "risk-policy.schema.json",
        &schema_for!(RiskPolicy),
        check_only,
        &mut drifted,
    )?;
    process_schema(
        &schema_dir,
        "tca-breakdown.schema.json",
        &schema_for!(ImplementationShortfallBreakdown),
        check_only,
        &mut drifted,
    )?;
    process_schema(
        &schema_dir,
        "venue-scorecard.schema.json",
        &schema_for!(VenueScorecard),
        check_only,
        &mut drifted,
    )?;
    process_schema(
        &schema_dir,
        "cscv-pbo.schema.json",
        &schema_for!(CscvPboResult),
        check_only,
        &mut drifted,
    )?;
    process_schema(
        &schema_dir,
        "report.schema.json",
        &schema_for!(Report),
        check_only,
        &mut drifted,
    )?;
    process_schema(
        &schema_dir,
        "tearsheet-summary.schema.json",
        &schema_for!(TearsheetSummary),
        check_only,
        &mut drifted,
    )?;

    if !drifted.is_empty() {
        return Err(format!(
            "out-of-sync JSON schema files (run `cargo run -p stratyx-codegen`): {}",
            drifted.join(", ")
        )
        .into());
    }
    Ok(())
}
