//! Independent, reversible control-centre transition. No navigation or I/O.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlTransition {
    start: u64,
    from: f32,
    to: f32,
    duration: u64,
}
impl ControlTransition {
    pub fn held(progress: f32) -> Self {
        let progress = progress.clamp(0.0, 1.0);
        Self { start: 0, from: progress, to: progress, duration: 1 }
    }
    pub fn settling(progress: f32, now: u64, open: bool) -> Self {
        let from = progress.clamp(0.0, 1.0);
        let to = if open { 1.0 } else { 0.0 };
        Self { start: now, from, to, duration: (220.0 * (to - from).abs()).ceil().max(1.0) as u64 }
    }
    pub fn opening(now: u64) -> Self {
        Self { start: now, from: 0.0, to: 1.0, duration: 180 }
    }
    pub fn closing(self, now: u64) -> Self {
        let from = self.progress(now);
        Self { start: now, from, to: 0.0, duration: (140.0 * from).ceil().max(1.0) as u64 }
    }
    pub fn progress(self, now: u64) -> f32 {
        let t = (now.saturating_sub(self.start) as f32 / self.duration as f32).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - t).powi(3);
        self.from + (self.to - self.from) * eased
    }
    pub fn finished(self, now: u64) -> bool {
        now.saturating_sub(self.start) >= self.duration
    }
    pub fn is_closing(self) -> bool { self.to == 0.0 }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opening_is_bounded_and_finishes() {
        let transition = ControlTransition::opening(100);
        assert_eq!(transition.progress(50), 0.0);
        assert_eq!(transition.progress(100), 0.0);
        let mut before = 0.0;
        for time in 100..=400 {
            let progress = transition.progress(time);
            assert!((0.0..=1.0).contains(&progress));
            assert!(progress >= before);
            before = progress;
        }
        assert!(!transition.finished(279));
        assert!(transition.finished(280));
        assert_eq!(transition.progress(280), 1.0);
    }
    #[test]
    fn reversal_is_continuous_and_closes() {
        let opening = ControlTransition::opening(100);
        let closing = opening.closing(145);
        assert_eq!(closing.progress(145), opening.progress(145));
        assert!(closing.is_closing());
        assert_eq!(closing.progress(400), 0.0);
        assert!(closing.finished(400));
    }
    #[test]
    fn immediate_close_does_not_divide_by_zero() {
        let closing = ControlTransition::opening(100).closing(100);
        assert_eq!(closing.progress(100), 0.0);
        assert!(closing.finished(101));
    }
}
