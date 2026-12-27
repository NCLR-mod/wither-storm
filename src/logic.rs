// Pure gameplay helpers, also runnable with rustc --test src/logic.rs.
pub fn startup_age(hp: f32, base: f32, ticks: u64) -> u64 {
    (((hp - 1.0) / (base - 1.0)).clamp(0.0, 1.0) * ticks as f32).round() as u64
}
pub fn in_range(center: [f64; 3], entity: [f64; 3], radius: f64) -> bool {
    center.iter().zip(entity).map(|(a,b)| (a-b).powi(2)).sum::<f64>() <= radius * radius
}
pub fn in_blast_range(center: [f64; 3], entity: [f64; 3]) -> bool {
    in_range(center, entity, 128.0)
}
pub const RECOVERY_TICKS: u32 = 36000;
pub const FORMIDI_FUSE: u32 = 600;
pub const SUPER_TNT_FUSE: u32 = 80;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BombFuse { pub formidi: bool, pub remaining: u32 }
impl BombFuse {
    pub fn new(formidi: bool) -> Self {
        Self { formidi, remaining: if formidi { FORMIDI_FUSE } else { SUPER_TNT_FUSE } }
    }
    pub fn restore(formidi: bool, remaining: u32) -> Self {
        Self { formidi, remaining: remaining.min(Self::new(formidi).remaining) }
    }
    pub fn tick(&mut self) { self.remaining = self.remaining.saturating_sub(1); }
    pub fn seconds_left(self) -> u32 { self.remaining.div_ceil(20) }
    pub fn pulse_interval(self) -> u32 {
        match self.remaining { 0..=60 => 10, 61..=200 => 20, _ => 40 }
    }
}
pub fn dismantled_descent(y: f64, ground: i32) -> f64 {
    if !y.is_finite() || ground <= -64 { return y; }
    let target = ground as f64 + 2.0;
    if y > target { (y - 0.75).max(target) } else { y }
}
pub fn can_dismantle(stage: u8, dying: bool, recovery: u32) -> bool {
    stage == 12 && !dying && recovery == 0
}
pub fn can_evolve(stage: u8, count: u8, recovery: u32) -> bool {
    stage.saturating_add(1) < count && stage != 12 && recovery == 0
}
pub fn recovery_step(remaining: u32, nearby: bool) -> u32 {
    if nearby && remaining < RECOVERY_TICKS - 200 { 0 } else { remaining.saturating_sub(1) }
}
pub fn stale_sync(now: u64, last: u64) -> bool { now.saturating_sub(last) > 100 }
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn startup_resumes_from_saved_health() {
        assert_eq!(startup_age(1.,400.,1000),0);
        assert_eq!(startup_age(200.5,400.,1000),500);
        assert_eq!(startup_age(400.,400.,1000),1000);
    }
    #[test] fn bomb_does_not_damage_far_away_storm() {
        assert!(in_blast_range([0.,0.,0.],[0.,128.,0.]));
        assert!(!in_blast_range([0.,0.,0.],[80.,80.,80.]));
    }
    #[test] fn dismantled_form_can_resume_after_grace_or_timeout() {
        assert_eq!(recovery_step(36000,true),35999);
        assert_eq!(recovery_step(35799,true),0);
        assert_eq!(recovery_step(1,false),0);
    }
    #[test] fn fuse_runs_for_exact_ticks_and_never_underflows() {
        let mut f = BombFuse::new(true);
        assert_eq!(f.seconds_left(), 30);
        for _ in 0..599 { f.tick(); }
        assert_eq!(f.remaining, 1);
        assert_eq!(f.seconds_left(), 1);
        f.tick(); f.tick(); assert_eq!(f.remaining, 0);
        assert_eq!(BombFuse::new(false).remaining, 80);
    }
    #[test] fn fuse_checkpoint_round_trip_and_pulses_accelerate() {
        assert_eq!(BombFuse::restore(true, 271).remaining, 271);
        assert_eq!(BombFuse::restore(false, 600).remaining, SUPER_TNT_FUSE);
        assert_eq!(BombFuse::restore(true, 0).remaining, 0);
        assert!(BombFuse::restore(true, 10).pulse_interval() < BombFuse::new(true).pulse_interval());
    }
    #[test] fn dismantled_form_descends_without_overshooting_or_rising() {
        assert_eq!(dismantled_descent(90.0, 64), 89.25);
        assert_eq!(dismantled_descent(66.2, 64), 66.0);
        assert_eq!(dismantled_descent(65.0, 64), 65.0);
        assert_eq!(dismantled_descent(90.0, -64), 90.0);
    }
    #[test] fn bomb_is_required_to_cross_phase_five_point_five() {
        assert!(can_evolve(11,17,0)); assert!(!can_evolve(12,17,0));
        assert!(!can_evolve(13,17,1)); assert!(can_evolve(14,17,0));
        assert!(!can_evolve(16,17,0));
        assert!(can_dismantle(12,false,0)); assert!(!can_dismantle(11,false,0));
        assert!(!can_dismantle(14,false,0)); assert!(!can_dismantle(12,true,0));
        assert!(!can_dismantle(12,false,1));
    }
    #[test] fn a_sync_packet_extends_lifetime() {
        assert!(!stale_sync(100,0));
        assert!(stale_sync(101,0));
        assert!(!stale_sync(101,99));
    }
}
