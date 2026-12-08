/// The dragged percent not yet written, and whether the one-shot timer that will write it is armed.
#[derive(Default)]
pub struct PendingWrite {
    percent: Option<u32>,
    is_timer_armed: bool,
}

impl PendingWrite {
    pub fn is_pending(&self) -> bool {
        self.percent.is_some()
    }

    pub fn set(&mut self, percent: Option<u32>) {
        self.percent = percent;
    }

    /// Marks the timer armed; returns whether the caller must start it (false when it already runs).
    pub fn arm_timer(&mut self) -> bool {
        !std::mem::replace(&mut self.is_timer_armed, true)
    }

    /// Takes the value to write and disarms; the second item says whether the caller must kill the timer.
    pub fn take(&mut self) -> (Option<u32>, bool) {
        (self.percent.take(), std::mem::take(&mut self.is_timer_armed))
    }

    /// Drops the value without writing it; returns whether the caller must kill the timer.
    pub fn cancel(&mut self) -> bool {
        self.take().1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_timer_is_started_once_while_a_value_waits() {
        let mut pending = PendingWrite::default();
        pending.set(Some(40));
        assert!(pending.arm_timer());
        assert!(!pending.arm_timer());
    }

    #[test]
    fn taking_the_value_hands_it_over_and_asks_to_kill_the_armed_timer() {
        let mut pending = PendingWrite::default();
        pending.set(Some(40));
        pending.arm_timer();
        assert_eq!(pending.take(), (Some(40), true));
        assert!(!pending.is_pending());
        assert_eq!(pending.take(), (None, false));
    }

    #[test]
    fn cancelling_drops_the_value_so_no_late_write_follows_and_kills_the_timer() {
        let mut pending = PendingWrite::default();
        pending.set(Some(73));
        pending.arm_timer();
        assert!(pending.cancel());
        assert_eq!(pending.take(), (None, false));
        assert!(!pending.cancel(), "nothing is armed any more");
    }
}
