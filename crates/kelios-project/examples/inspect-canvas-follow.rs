//! Read-only plan inspection. Decoding/upgrading happens in memory; no media
//! is opened and neither the manifest nor the recording directory is written.
use kelios_project::{CanvasFollowPlan, ProjectManifest, decode_manifest};

fn reversals(plan: &CanvasFollowPlan) -> usize {
    let mut direction = 0;
    let mut changes = 0;
    for pair in plan.points.windows(2) {
        let delta = i32::from(pair[1].target.unwrap_or([pair[1].x, pair[1].y])[0])
            - i32::from(pair[0].target.unwrap_or([pair[0].x, pair[0].y])[0]);
        if delta != 0 {
            if direction != 0 && delta.signum() != direction {
                changes += 1;
            }
            direction = delta.signum();
        }
    }
    changes
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("Pass one project.json path")?;
    let bytes = std::fs::read(path)?;
    let before: ProjectManifest = serde_json::from_slice(&bytes)?;
    let after = decode_manifest(&bytes, "follow-inspection")?;
    let old = before
        .canvas_follow
        .as_ref()
        .ok_or("Follow Activity is not enabled")?;
    let new = after.canvas_follow.as_ref().ok_or("No upgraded plan")?;
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "before":{"version":old.version,"points":old.points.len(),"horizontal_target_reversals":reversals(old)},
        "after":{"version":new.version,"points":new.points.len(),"horizontal_target_reversals":reversals(new),"estimated_typing_segments":new.caret_ramp_starts},
            "source_events_unchanged":before.interactions==after.interactions,
            "tracks_unchanged":before.tracks==after.tracks,
            "duration_unchanged":before.duration_ticks==after.duration_ticks,
            "target_changes":new.points.iter().map(|point|serde_json::json!({"at_ticks":point.at_ticks,"target":point.target})).collect::<Vec<_>>(),
        }))?
    );
    Ok(())
}
