//! Calibrate only from distinct, stable tracking packets, not display frames.
use glam::Quat;
use std::time::{Duration, Instant};
#[derive(Default)]
pub(super) struct Calibration {
    neutral: Option<Quat>,
    mean: Option<Quat>,
    first: Option<Instant>,
    last: Option<Instant>,
    count: u32,
}
impl Calibration {
    pub fn ready(&self) -> bool {
        self.neutral.is_some()
    }
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn target(&mut self, raw: Option<[f32; 4]>, packet: Option<Instant>) -> Quat {
        let (Some(raw), Some(packet)) = (raw, packet) else {
            return Quat::IDENTITY;
        };
        let raw = Quat::from_array(raw);
        if !raw.is_finite() || !(0.8..=1.2).contains(&raw.length()) {
            return Quat::IDENTITY;
        }
        let converted = convert(raw.normalize());
        if self.neutral.is_none() {
            if self.last == Some(packet) {
                return Quat::IDENTITY;
            }
            if self.last.is_some_and(|last| {
                packet <= last
                    || packet.saturating_duration_since(last) > Duration::from_millis(500)
            }) {
                self.reset();
            }
            self.last = Some(packet);
            if self
                .mean
                .is_none_or(|mean| mean.angle_between(converted) > 8.0f32.to_radians())
            {
                self.mean = Some(converted);
                self.first = Some(packet);
                self.count = 1;
            } else {
                self.count += 1;
                self.mean = Some(self.mean.unwrap().slerp(converted, 1.0 / self.count as f32));
            }
            if self.count >= 8
                && self.first.is_some_and(|first| {
                    packet.saturating_duration_since(first) >= Duration::from_millis(350)
                })
            {
                self.neutral = self.mean;
            }
            // Never apply startup pose noise while collecting the neutral pose.
            return Quat::IDENTITY;
        }
        mapped_relative(converted, self.neutral.unwrap())
    }
}
pub(super) fn convert(raw: Quat) -> Quat {
    Quat::from_xyzw(-raw.y, -raw.x, raw.z, raw.w).normalize()
}
pub(super) fn mapped_relative(converted: Quat, neutral: Quat) -> Quat {
    let relative = (converted * neutral.inverse()).normalize();
    let mut result = Quat::from_xyzw(relative.x, relative.y, -relative.z, relative.w);
    if result.w < 0.0 {
        result = -result;
    }
    let (axis, angle) = result.to_axis_angle();
    Quat::from_axis_angle(axis, angle.min(1.15))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bad_first_packet_does_not_lock_the_avatar_downward() {
        let now = Instant::now();
        let rest = Quat::from_xyzw(0.670225, 0.727681, 0.002225, -0.145854).normalize();
        let mut calibration = Calibration::default();
        calibration.target(
            Some((rest * Quat::from_rotation_y(1.0)).to_array()),
            Some(now),
        );
        for i in 1..10 {
            let t = now + Duration::from_millis(i * 67);
            assert!(
                calibration
                    .target(Some(rest.to_array()), Some(t))
                    .angle_between(Quat::IDENTITY)
                    < 0.001
            );
        }
        assert!(calibration.ready());
        assert!(
            calibration
                .target(Some(rest.to_array()), Some(now + Duration::from_secs(1)))
                .angle_between(Quat::IDENTITY)
                < 0.001
        );
        calibration.reset();
        assert!(!calibration.ready());
    }
    #[test]
    fn repeated_render_frames_cannot_calibrate_from_one_packet() {
        let now = Instant::now();
        let mut c = Calibration::default();
        for _ in 0..100 {
            c.target(Some(Quat::IDENTITY.to_array()), Some(now));
        }
        assert!(!c.ready());
    }
    #[test]
    fn recenter_uses_the_new_stable_pose_and_preserves_subsequent_motion() {
        let now = Instant::now();
        let mut c = Calibration::default();
        for i in 0..8 {
            c.target(
                Some(Quat::IDENTITY.to_array()),
                Some(now + Duration::from_millis(i * 67)),
            );
        }
        assert!(c.ready());
        c.reset();
        let rest = Quat::from_euler(glam::EulerRot::XYZ, 2.9, 0.1, 1.5);
        for i in 8..16 {
            c.target(
                Some(rest.to_array()),
                Some(now + Duration::from_millis(i * 67)),
            );
        }
        assert!(c.ready());
        let down = c.target(
            Some((rest * Quat::from_rotation_y(-0.3)).to_array()),
            Some(now + Duration::from_secs(2)),
        ) * glam::Vec3::Z;
        assert!(down.y < -0.2 && down.x.abs() < 0.001);
    }
}
