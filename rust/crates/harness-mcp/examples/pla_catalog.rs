// /llm_harness/rust/crates/harness-mcp/examples/pla_catalog.rs
//! Prints pla's job list as the JSON file that `--mcp-run create --jobs-catalog <file>` reads.
//! Run: cargo run -p harness-mcp --example pla_catalog [image] > docs/specs/pla_jobs_catalog.json
use harness_mcp::jobs::JobCatalog;

fn main() {
    let image = std::env::args().nth(1).unwrap_or_else(|| "hala-pla-worker:latest".to_string());
    let catalog = JobCatalog::hala_pla_catalog(image);
    println!("{}", serde_json::to_string_pretty(&catalog).expect("the job list turns into JSON"));
}
