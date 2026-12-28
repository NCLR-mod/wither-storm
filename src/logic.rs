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
pub const INVENTORY_FUSE_TICKS: u32 = 12000;
pub fn inventory_fuse_step(saved: Option<u32>) -> u32 {
    saved.map(|v| v.min(INVENTORY_FUSE_TICKS).saturating_sub(20)).unwrap_or(INVENTORY_FUSE_TICKS)
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FragmentIdentity { pub group: u128, pub role: u8 }
impl FragmentIdentity {
    pub fn new(group: u128, role: u8) -> Option<Self> {
        (group != 0 && role < 2).then_some(Self { group, role })
    }
}
pub fn distance_sq(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter().zip(b).map(|(x,y)| (x-y).powi(2)).sum()
}
pub fn fragment_spawn_offset(role: u8, yaw: f64) -> [f64; 3] {
    let a = yaw.to_radians();
    let side = if role == 0 { -24.0 } else { 24.0 };
    [side*a.cos(), 6.0, side*a.sin()]
}
pub fn fragment_motion(pos: [f64; 3], parent: [f64; 3], yaw: f64, role: u8) -> [f64; 3] {
    if !yaw.is_finite() || pos.iter().chain(parent.iter()).any(|x| !x.is_finite()) { return [0.0; 3]; }
    let offset = fragment_spawn_offset(role,yaw);
    let desired = [parent[0]+offset[0], (parent[1]+offset[1]).clamp(-60.0,310.0), parent[2]+offset[2]];
    let dx = desired[0]-pos[0];
    let dz = desired[2]-pos[2];
    if distance_sq(pos,desired) > 128.0*128.0 { return [dx,desired[1]-pos[1],dz]; }
    let scale = (1.2/dx.hypot(dz).max(1.2)).min(1.0);
    [dx*scale, (desired[1]-pos[1]).clamp(-0.65,0.65), dz*scale]
}
/// Server-side tapered beam geometry. The cutoff is the first solid collision.
#[derive(Clone, Copy, Debug)]
pub struct Beam { pub origin: [f64; 3], pub dir: [f64; 3], pub length: f64 }
impl Beam {
    pub fn toward(origin: [f64; 3], target: [f64; 3], max_len: f64) -> Option<Self> {
        let v = std::array::from_fn::<_, 3, _>(|i| target[i]-origin[i]);
        let d = distance_sq(origin,target).sqrt();
        if !d.is_finite() || d < 0.001 || !max_len.is_finite() || max_len <= 0.0 { return None; }
        Some(Self { origin, dir: v.map(|x| x/d), length: max_len })
    }
    pub fn endpoint(self) -> [f64; 3] { std::array::from_fn(|i| self.origin[i]+self.dir[i]*self.length) }
    pub fn truncate(&mut self, hit: [f64; 3]) { self.length = self.length.min(distance_sq(self.origin,hit).sqrt()); }
    pub fn contains(self, p: [f64; 3]) -> bool {
        let v = std::array::from_fn::<_, 3, _>(|i| p[i]-self.origin[i]);
        let along = v.iter().zip(self.dir).map(|(a,b)| a*b).sum::<f64>();
        if !along.is_finite() || along < 0.0 || along > self.length { return false; }
        let radial_sq = v.iter().zip(self.dir).map(|(a,b)| (a-b*along).powi(2)).sum::<f64>();
        let radius = (1.68 + along*0.056).min(6.0);
        radial_sq <= radius*radius
    }
}
/// Periodic instability after each quarter of the parent's core is lost.
pub fn fragment_unstable(core_hp: Option<f32>, now: u64, role: u8) -> bool {
    let Some(hp) = core_hp.filter(|v| v.is_finite() && *v > 0.0 && *v <= 75.0) else { return false; };
    let window = if hp <= 25.0 { 80 } else if hp <= 50.0 { 60 } else { 40 };
    (now + u64::from(role)*100) % 200 < window
}
pub fn pull_velocity(p: [f64; 3], target: [f64; 3], speed: f64) -> [f64; 3] {
    let d = distance_sq(p,target).sqrt();
    if !d.is_finite() || d < 0.001 { return [0.0;3]; }
    std::array::from_fn(|i| (target[i]-p[i])/d*speed.min(d))
}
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
    #[test] fn inventory_timer_initializes_and_reaches_ejection_boundary() {
        assert_eq!(inventory_fuse_step(None),12000);
        let mut ticks = 12000;
        for _ in 0..570 { ticks = inventory_fuse_step(Some(ticks)); }
        assert_eq!(ticks, FORMIDI_FUSE);
        assert_eq!(inventory_fuse_step(Some(3)),0);
        assert_eq!(inventory_fuse_step(Some(u32::MAX)),11980);
    }
    #[test] fn fragment_identity_distinguishes_groups_and_roles() {
        assert_ne!(FragmentIdentity::new(1,0),FragmentIdentity::new(1,1));
        assert_ne!(FragmentIdentity::new(1,0),FragmentIdentity::new(2,0));
        assert_eq!(FragmentIdentity::new(0,0),None);
        assert_eq!(FragmentIdentity::new(1,2),None);
    }
    #[test] fn fragment_spawn_offsets_are_opposed() {
        for yaw in [0.0,90.0,180.0,270.0] {
            let a = fragment_spawn_offset(0,yaw);
            let b = fragment_spawn_offset(1,yaw);
            assert!((a[0]+b[0]).abs()<0.001);
            assert!((a[2]+b[2]).abs()<0.001);
            assert!((a[0].hypot(a[2])-24.0).abs()<0.001);
        }
    }
    #[test] fn fragment_motion_is_bounded_and_seeks_own_side() {
        let a = fragment_motion([0.0;3],[0.0,10.0,0.0],0.0,0);
        let b = fragment_motion([0.0;3],[0.0,10.0,0.0],0.0,1);
        assert_eq!(a,[-1.2,0.65,0.0]);
        assert_eq!(fragment_motion([0.0;3],[200.0,0.0,0.0],0.0,1),[224.0,6.0,0.0]);
        assert_eq!(b,[1.2,0.65,0.0]);
        assert_eq!(fragment_motion([24.0,106.0,0.0],[0.0,100.0,0.0],0.0,1),[0.0;3]);
        assert_eq!(fragment_motion([f64::NAN,0.0,0.0],[0.0;3],0.0,0),[0.0;3]);
    }
    #[test] fn beam_uses_entire_axis_and_respects_obstruction() {
        let mut b = Beam::toward([0.;3],[0.,0.,30.],63.).unwrap();
        assert!(b.contains([0.,0.,5.]));
        assert!(b.contains([1.,0.,30.]));
        assert!(!b.contains([0.,0.,-1.]));
        assert!(!b.contains([9.,0.,30.]));
        b.truncate([0.,0.,12.]);
        assert_eq!(b.endpoint(), [0.,0.,12.]);
        assert!(!b.contains([0.,0.,13.]));
        assert!(Beam::toward([0.;3],[0.;3],63.).is_none());
    }
    #[test] fn damage_windows_increase_and_alternate() {
        assert!(!fragment_unstable(None,0,0));
        assert!(!fragment_unstable(Some(100.),0,0));
        assert!(fragment_unstable(Some(75.),39,0));
        assert!(!fragment_unstable(Some(75.),40,0));
        assert!(fragment_unstable(Some(50.),59,0));
        assert!(fragment_unstable(Some(25.),79,0));
        assert!(fragment_unstable(Some(25.),100,1));
        assert!(!fragment_unstable(Some(25.),0,1));
    }
    #[test] fn pull_velocity_does_not_overshoot() {
        assert_eq!(pull_velocity([0.;3],[0.,0.,0.1],0.2),[0.,0.,0.1]);
        assert_eq!(pull_velocity([0.;3],[0.,0.,5.],0.2),[0.,0.,0.2]);
        assert_eq!(pull_velocity([0.;3],[0.;3],0.2),[0.;3]);
    }
    #[test] fn a_sync_packet_extends_lifetime() {
        assert!(!stale_sync(100,0));
        assert!(stale_sync(101,0));
        assert!(!stale_sync(101,99));
    }
}
