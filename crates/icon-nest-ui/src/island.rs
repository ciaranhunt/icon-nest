//! Shared monotonic countdown and reversible capsule motion.
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Timer(Option<Instant>);
impl Timer {
    pub fn toggle(&mut self, now: Instant) {
        self.0 = if self.0.is_some() {
            None
        } else {
            Some(now + Duration::from_secs(300))
        };
    }

    pub fn expired(&self, now: Instant) -> bool {
        self.0.is_some_and(|deadline| now >= deadline)
    }

    pub fn label(&self, now: Instant) -> Option<String> {
        let left = self
            .0?
            .saturating_duration_since(now)
            .as_millis()
            .div_ceil(1000);
        Some(if left == 0 {
            "时间到".to_owned()
        } else {
            format!("{:02}:{:02}", left / 60, left % 60)
        })
    }
}

pub fn motion(progress: f32) -> (f32, f32) {
    let t = progress.clamp(0., 1.);
    let ease = t * t * (3. - 2. * t);
    (200. + 160. * ease, 36. + 148. * ease)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timer_expires_until_acknowledged_and_can_cancel() {
        let mut t = Timer::default();
        let now = Instant::now();
        t.toggle(now);
        assert_eq!(t.label(now).unwrap(), "05:00");
        assert_eq!(
            t.label(now + Duration::from_millis(299500)).unwrap(),
            "00:01"
        );
        assert_eq!(t.label(now + Duration::from_secs(360)).unwrap(), "时间到");
        t.toggle(now + Duration::from_secs(360));
        assert!(t.label(now).is_none());
        t.toggle(now);
        t.toggle(now);
        assert!(t.label(now).is_none());
    }
    #[test]
    fn animation_is_bounded() {
        assert_eq!(motion(-1.), (200., 36.));
        assert_eq!(motion(0.5), (280., 110.));
        assert_eq!(motion(2.), (360., 184.));
    }
}
