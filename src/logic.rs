// Pure gameplay helpers, also runnable with rustc --test src/logic.rs.
pub fn startup_age(hp: f32, base: f32, ticks: u64) -> u64 {
    (((hp - 1.0) / (base - 1.0)).clamp(0.0, 1.0) * ticks as f32).round() as u64
}
pub fn in_blast_range(center: [f64; 3], entity: [f64; 3]) -> bool {
    center.iter().zip(entity).map(|(a,b)| (a-b).powi(2)).sum::<f64>() <= 128.0 * 128.0
}
pub fn recovery_step(remaining: u32, nearby: bool) -> u32 {
    if nearby && remaining < 35800 { 0 } else { remaining.saturating_sub(1) }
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
    #[test] fn a_sync_packet_extends_lifetime() {
        assert!(!stale_sync(100,0));
        assert!(stale_sync(101,0));
        assert!(!stale_sync(101,99));
    }
}
