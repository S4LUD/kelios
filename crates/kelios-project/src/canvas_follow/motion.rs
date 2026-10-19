use super::CanvasFollowPoint;

/// Exact first-order response to a held or linearly moving target. Evaluating
/// at arbitrary source times keeps preview, export and seeks deterministic.
pub(super) fn position_on_segment(
    left: CanvasFollowPoint,
    right: Option<CanvasFollowPoint>,
    ticks: u64,
    smoothing: u64,
    ramp: bool,
) -> (f64, f64) {
    let target = left.target.unwrap_or([left.x, left.y]);
    let elapsed = ticks.saturating_sub(left.at_ticks) as f64;
    let tau = smoothing.max(1) as f64;
    let remaining = (-elapsed / tau).exp();
    let end = right.filter(|point| ramp && point.at_ticks > left.at_ticks);
    let axis = |from: u16, start: u16, axis: usize| {
        if let Some(end) = end {
            let to = end.target.unwrap_or([end.x, end.y])[axis];
            let velocity =
                (f64::from(to) - f64::from(start)) / (end.at_ticks - left.at_ticks) as f64;
            (f64::from(start)
                + velocity * (elapsed - tau)
                + (f64::from(from) - f64::from(start) + velocity * tau) * remaining)
                .round()
        } else {
            (f64::from(start) + (f64::from(from) - f64::from(start)) * remaining).round()
        }
    };
    (axis(left.x, target[0], 0), axis(left.y, target[1], 1))
}
