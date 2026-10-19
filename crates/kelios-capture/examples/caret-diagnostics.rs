// Opt-in, geometry-only diagnostic. Does not start the recorder or another app.
fn main() -> anyhow::Result<()> {
    let seconds = std::env::args()
        .nth(1)
        .map(|value| value.parse::<u64>())
        .transpose()?
        .unwrap_or(15);
    if !(1..=30).contains(&seconds) {
        anyhow::bail!("Duration must be 1–30 seconds");
    }
    #[cfg(target_os = "windows")]
    kelios_capture::run_caret_geometry_probe(seconds)?;
    #[cfg(not(target_os = "windows"))]
    anyhow::bail!("Caret diagnostics require Windows");
    Ok(())
}
