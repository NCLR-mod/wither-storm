//! Original chase trigger and nominal duration from CWSM's documented mechanics.
//! https://crackerswitherstormmod.wiki.gg/wiki/Chase_mechanics
//! https://github.com/nonamecrackers2/cwsm-update-info/blob/main/1.19.4-3.3-changelog.md
//! The port retains the 512-block tracking bound and two-chunk flight tickets.
//! Far-target decay is a bounded approximation, not the undisclosed original
//! random formula. Away/unloaded targets pause rather than create chunk loads.
use super::*;
pub const STATIONARY: u32 = 36_000;
pub const DURATION: u32 = 12_000;
pub const SPEED: f64 = 11.45 / 20.;
pub const RADIUS: i64 = 8;
// Public default-config comments: targetRunawayAttemptMinutes=2,
// targetRunawayAttemptsRequired=5, minutesTillRunawayAttemptDiminish=16.
// https://github.com/Yorunina/No-Flesh-Within-Chest/blob/main/defaultconfigs/witherstormmod-server.toml
// The original Java implementation is not available; this is an independent
// bounded reproduction of the documented timers. Count only outside an
// ongoing chase/distraction to avoid resetting either existing state.
const RUNAWAY_STAY: u32 = 2 * 60 * 20;
const RUNAWAY_LIMIT: u8 = 5;
const RUNAWAY_DECAY: u32 = 16 * 60 * 20;
const NEAR: f64 = 80.; // Existing phase-four+ horizontal consumption radius.
// Documented base settings; the original random modifiers are not exposed.
// The 512-block port bound is intentionally stricter than original 1000+range.
const WAIT: u32 = 2 * 60 * 20;
const DISTRACTED: u32 = 25 * 60 * 20;
const MIN_DISTRACTION: f64 = NEAR + 50.;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Protection {
    None,
    Waiting(u128),
    Distracted,
}
impl Protection {
    pub fn player(self, uuid: u128) -> bool {
        matches!(self, Self::Distracted) || self == Self::Waiting(uuid)
    }
    pub fn mobs(self) -> bool {
        self == Self::Distracted
    }
    // Skull splash cannot be scoped to the chase target in the port.
    pub fn projectiles(self) -> bool {
        self != Self::None
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Chase {
    phase: u8,
    target: Option<u128>,
    anchor: [i32; 2],
    stationary: u32,
    remaining: u32,
    released: bool,
    wait: u32,
    distracted: u32,
    waypoint: Option<[i32; 2]>,
    attempts: u8,
    decay: u32,
}
impl Chase {
    pub const fn new(phase: u8) -> Self {
        Self {
            phase,
            target: None,
            anchor: [0; 2],
            stationary: 0,
            remaining: 0,
            released: false,
            wait: 0,
            distracted: 0,
            waypoint: None,
            attempts: 0,
            decay: 0,
        }
    }
    pub fn active(self) -> bool {
        self.remaining > 0 && self.target.is_some()
    }
    pub fn protection(self) -> Protection {
        if self.distracted > 0 {
            Protection::Distracted
        } else if self.wait > 0 {
            self.target.map_or(Protection::None, Protection::Waiting)
        } else {
            Protection::None
        }
    }
    pub fn waiting(self) -> bool {
        self.wait > 0
    }
    pub fn distracted(self) -> bool {
        self.distracted > 0
    }
    pub fn waypoint(self) -> Option<[i32; 2]> {
        self.waypoint
    }
    pub fn set_waypoint(&mut self, p: [i32; 2]) -> bool {
        if !self.distracted() || !valid_waypoint(p) || self.waypoint.is_some() {
            return false;
        }
        self.waypoint = Some(p);
        true
    }
    fn clear_attempts(&mut self) {
        self.attempts = 0;
        self.decay = 0;
    }
    fn clear_distraction(&mut self) {
        self.wait = 0;
        self.distracted = 0;
        self.waypoint = None;
    }
    fn try_distraction(&mut self, distance: f64) {
        if distance > logic::FLIGHT_TRACK_RANGE {
            return;
        }
        if distance <= MIN_DISTRACTION {
            self.wait = WAIT;
        } else {
            self.distracted = DISTRACTED;
        }
    }
    // The state is keyed by real player UUID, not an entity ID which may be
    // reused after death/reconnect. No player, no ticking or force-loading.
    // Returns whether a durable transition needs an immediate checkpoint.
    pub fn step(&mut self, phase: u8, target: Option<(u128, [i32; 2], f64)>, now: u64) -> bool {
        let old = *self;
        if phase < 4 || phase < self.phase {
            *self = Self::new(phase);
            return old != *self;
        }
        let major = phase > self.phase;
        self.phase = phase;
        if major {
            self.clear_attempts();
            self.clear_distraction();
            self.remaining = DURATION;
            self.released = false;
        }
        let Some((uuid, chunk, distance)) = target.filter(|(u, c, d)| {
            *u != 0
                && logic::valid_chunk(*c)
                && d.is_finite()
                && *d >= 0.
                && *d <= logic::FLIGHT_TRACK_RANGE
        }) else {
            return old != *self;
        };
        let switched = self.target != Some(uuid);
        if switched {
            // Never carry another player's stationary timer into a newly
            // selected ultimate target. A phase trigger with no target can
            // be admitted when that first target becomes available.
            if self.target.is_some() && !major {
                self.remaining = 0;
            }
            self.clear_attempts();
            self.clear_distraction();
            self.target = Some(uuid);
            self.anchor = chunk;
            self.stationary = 0;
            self.released = false;
        }
        let left = !within(self.anchor, chunk);
        let mut runaway_started = false;
        let normal = self.remaining == 0 && self.wait == 0 && self.distracted == 0;
        if left {
            self.decay = 0;
            // A real departure after at least two loaded minutes is one
            // attempt, not every boundary crossing or every walking tick.
            if normal && self.stationary >= RUNAWAY_STAY {
                self.attempts = self.attempts.saturating_add(1);
                if self.attempts >= RUNAWAY_LIMIT {
                    self.clear_attempts();
                    self.remaining = DURATION;
                    // This departure already fulfills the leave-radius
                    // precondition. Spend the first tick on the NEXT step.
                    self.released = true;
                    runaway_started = true;
                }
            }
            self.anchor = chunk;
            self.stationary = 0;
            if self.remaining > 0 {
                self.released = true;
            }
        } else {
            self.stationary = self.stationary.saturating_add(1).min(STATIONARY);
            if normal && self.attempts > 0 {
                self.decay += 1;
                if self.decay >= RUNAWAY_DECAY {
                    self.attempts -= 1;
                    self.decay = 0;
                }
            }
        }
        let stationary_started = self.remaining == 0 && self.stationary >= STATIONARY;
        let started = stationary_started || runaway_started;
        if stationary_started {
            self.clear_attempts();
            self.clear_distraction();
            self.remaining = DURATION;
            self.released = false;
        }
        // Follow the real target for identity and stationarity even while
        // distracted; a fresh major phase or a new target cancels this state.
        if self.wait > 0 {
            self.wait -= 1;
            if self.wait == 0 && distance > MIN_DISTRACTION {
                self.distracted = DISTRACTED;
            }
        } else if self.distracted > 0 {
            self.distracted -= 1;
            if self.distracted == 0 {
                self.waypoint = None;
            }
        }
        // Once the chase target leaves the tracked circle, the clock stays
        // released even if the target subsequently stops or comes back.
        // Within the port's beam intake radius, exactly one tick is spent
        // per loaded tick. Distant targets use a conservative quarter rate.
        if !major
            && !started
            && self.remaining > 0
            && self.released
            && (distance <= NEAR || now % 4 == 0)
        {
            self.remaining -= 1;
            if self.remaining == 0 {
                self.released = false;
                self.stationary = 0;
                self.anchor = chunk;
                self.try_distraction(distance);
            }
        }
        old.phase != self.phase
            || old.target != self.target
            || old.anchor != self.anchor
            || old.released != self.released
            || (old.remaining == 0) != (self.remaining == 0)
            || (old.wait == 0) != (self.wait == 0)
            || (old.distracted == 0) != (self.distracted == 0)
            || old.waypoint != self.waypoint
            || old.attempts != self.attempts
            || major
            || started
    }
}
fn valid_waypoint(p: [i32; 2]) -> bool {
    logic::chunk_for_position([p[0] as f64, 64., p[1] as f64]).is_some()
}
// Choose a bounded, loaded, off-target location. No structure search or new
// chunk tickets. Prefer away from the chase target, but try alternate angles
// in stepped order to allow loaded terrain near a player. Never walk into a
// world-border or choose an unloaded cell. The saved goal is not retargeted
// as the player moves; normal scanning/terrain animation keeps running.
pub fn choose_waypoint(
    origin: [f64; 3],
    target: [f64; 3],
    seed: u64,
    mut loaded: impl FnMut([i32; 3]) -> bool,
) -> Option<[i32; 2]> {
    if origin.iter().chain(target.iter()).any(|v| !v.is_finite()) {
        return None;
    }
    let away = [origin[0] - target[0], origin[2] - target[2]];
    let base = away[1].atan2(away[0]);
    let jitter = (super::rnd01(seed) - 0.5) * 0.9;
    let sign = if super::rnd64(seed) & 1 == 0 { 1. } else { -1. };
    for distance in [96., 64., 48.] {
        for turn in [0., 0.6, -0.6, 1.2, -1.2] {
            let angle = base + jitter + turn * sign;
            let p = [
                (origin[0] + angle.cos() * distance).floor() as i32,
                (origin[2] + angle.sin() * distance).floor() as i32,
            ];
            if !valid_waypoint(p) {
                continue;
            }
            let before = logic::hypot2(origin[0] - target[0], origin[2] - target[2]);
            let after = logic::hypot2(p[0] as f64 - target[0], p[1] as f64 - target[2]);
            if after <= before + 16. {
                continue;
            }
            let cell = [p[0], origin[1].floor().clamp(-63., 319.) as i32, p[1]];
            if loaded(cell) {
                return Some(p);
            }
        }
    }
    None
}
fn within(a: [i32; 2], b: [i32; 2]) -> bool {
    let dx = i64::from(a[0]) - i64::from(b[0]);
    let dz = i64::from(a[1]) - i64::from(b[1]);
    // valid_chunk bounds each coordinate; no integer overflow.
    dx.abs() <= RADIUS && dz.abs() <= RADIUS && dx * dx + dz * dz <= RADIUS * RADIUS
}

fn encode(s: &Chase) -> Result<Compound, AttachmentError> {
    Ok(Compound::from([
        ("phase".into(), Tag::Byte(s.phase as i8)),
        (
            "target".into(),
            Tag::String(format!("{:032x}", s.target.unwrap_or(0)).as_str().into()),
        ),
        ("x".into(), Tag::Int(s.anchor[0])),
        ("z".into(), Tag::Int(s.anchor[1])),
        ("stationary".into(), Tag::Int(s.stationary as i32)),
        ("remaining".into(), Tag::Int(s.remaining as i32)),
        ("released".into(), Tag::Byte(s.released as i8)),
        ("attempts".into(), Tag::Byte(s.attempts as i8)),
        ("attempt_decay".into(), Tag::Int(s.decay as i32)),
        ("wait".into(), Tag::Int(s.wait as i32)),
        ("distracted".into(), Tag::Int(s.distracted as i32)),
        ("waypoint".into(), Tag::Byte(s.waypoint.is_some() as i8)),
        (
            "waypoint_x".into(),
            Tag::Int(s.waypoint.unwrap_or([0; 2])[0]),
        ),
        (
            "waypoint_z".into(),
            Tag::Int(s.waypoint.unwrap_or([0; 2])[1]),
        ),
    ]))
}
fn decode(t: &Compound) -> Result<Chase, AttachmentError> {
    let wrong = || AttachmentError::Decode;
    let phase = match t.get(&"phase".into()) {
        Some(Tag::Byte(v)) if (0..=7).contains(v) => *v as u8,
        _ => return Err(wrong()),
    };
    let uuid = match t.get(&"target".into()) {
        Some(Tag::String(v)) => {
            u128::from_str_radix(&v.to_string_lossy(), 16).map_err(|_| wrong())?
        }
        _ => return Err(wrong()),
    };
    let int = |k: &str| match t.get(&k.into()) {
        Some(Tag::Int(v)) => Ok(*v),
        _ => Err(wrong()),
    };
    let anchor = [int("x")?, int("z")?];
    let stationary = u32::try_from(int("stationary")?).map_err(|_| wrong())?;
    let remaining = u32::try_from(int("remaining")?).map_err(|_| wrong())?;
    let released = match t.get(&"released".into()) {
        Some(Tag::Byte(0)) => false,
        Some(Tag::Byte(1)) => true,
        _ => return Err(wrong()),
    };
    // Old chase_v1 saves lack all five distraction keys; retain existing
    // phase, target and countdown. Partial or invalid new state fails closed.
    let keys = ["wait", "distracted", "waypoint", "waypoint_x", "waypoint_z"];
    let none = keys.iter().all(|k| !t.contains_key(&(*k).into()));
    let (wait, distracted, waypoint) = if none {
        (0, 0, None)
    } else {
        let wait = u32::try_from(int("wait")?).map_err(|_| wrong())?;
        let distracted = u32::try_from(int("distracted")?).map_err(|_| wrong())?;
        let p = [int("waypoint_x")?, int("waypoint_z")?];
        let waypoint = match t.get(&"waypoint".into()) {
            Some(Tag::Byte(0)) if p == [0; 2] => None,
            Some(Tag::Byte(1)) if valid_waypoint(p) => Some(p),
            _ => return Err(wrong()),
        };
        (wait, distracted, waypoint)
    };
    // .66/.67 have neither runaway field. Partial/corrupt additions fail
    // closed, preserving the existing attachment's strict decoder.
    let (attempts, decay) = match (t.get(&"attempts".into()), t.get(&"attempt_decay".into())) {
        (None, None) => (0, 0),
        (Some(Tag::Byte(a)), Some(Tag::Int(d))) if *a >= 0 && *d >= 0 => (*a as u8, *d as u32),
        _ => return Err(wrong()),
    };
    if attempts >= RUNAWAY_LIMIT
        || decay >= RUNAWAY_DECAY
        || (attempts == 0 && decay != 0)
        || (attempts != 0
            && (uuid == 0 || phase < 4 || remaining > 0 || wait > 0 || distracted > 0))
        || decay > stationary
    {
        return Err(wrong());
    }
    if wait > WAIT
        || distracted > DISTRACTED
        || (wait > 0 && distracted > 0)
        || ((wait > 0 || distracted > 0) && (uuid == 0 || phase < 4 || remaining > 0))
        || (waypoint.is_some() && distracted == 0)
    {
        return Err(wrong());
    }
    if !logic::valid_chunk(anchor)
        || stationary > STATIONARY
        || remaining > DURATION
        || (released && (remaining == 0 || uuid == 0))
        || (uuid == 0 && (stationary != 0 || anchor != [0; 2]))
        || (phase < 4 && (uuid != 0 || remaining != 0))
    {
        return Err(wrong());
    }
    Ok(Chase {
        phase,
        target: (uuid != 0).then_some(uuid),
        anchor,
        stationary,
        remaining,
        released,
        wait,
        distracted,
        waypoint,
        attempts,
        decay,
    })
}
static SAVE: AttachmentType<Chase> = AttachmentType {
    namespace: "wither_storm",
    name: "chase_v1",
    default: || Chase::new(0),
    codec: Some(AttachmentCodec { encode, decode }),
    copy_on_death: false,
    sync: false,
};
pub fn read(h: &mut dyn ServerHost, e: EntityRef, phase: u8) -> Chase {
    // Existing saves should not suddenly enter a chase solely because the
    // new code was installed. Resume only a real stored state.
    SAVE.get_existing(h, Holder::Entity(e.id()))
        .ok()
        .flatten()
        .unwrap_or(Chase::new(phase))
}
pub fn save(h: &mut dyn ServerHost, e: EntityRef, s: Chase) {
    let _ = SAVE.set(h, Holder::Entity(e.id()), s);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn target(id: u128, x: i32, z: i32, d: f64) -> Option<(u128, [i32; 2], f64)> {
        Some((id, [x, z], d))
    }
    #[test]
    fn stationary_default_exact_ticks_and_circle() {
        let mut s = Chase::new(4);
        for i in 0..STATIONARY - 1 {
            s.step(4, target(1, 0, 0, 40.), i as u64);
        }
        assert!(!s.active());
        assert_eq!(s.stationary, STATIONARY - 1);
        s.step(4, target(1, 8, 0, 40.), STATIONARY as u64);
        assert!(s.active());
        assert_eq!(s.remaining, DURATION);
        s.step(4, target(1, 6, 6, 40.), 37_000);
        assert!(s.released);
        assert_eq!(s.remaining, DURATION - 1);
        assert!(within([0, 0], [8, 0]));
        assert!(!within([0, 0], [6, 6]));
        assert!(within([-8, -8], [-4, -4]));
    }
    #[test]
    fn major_evolution_not_subphase_and_clock_waits() {
        let mut s = Chase::new(3);
        s.step(3, target(1, 0, 0, 40.), 1);
        assert!(!s.active());
        s.step(4, target(1, 0, 0, 40.), 2);
        assert!(s.active());
        for i in 0..200 {
            s.step(4, target(1, 7, 0, 40.), i);
        }
        assert_eq!(s.remaining, DURATION);
        assert!(!s.released);
        s.step(4, target(1, 9, 0, 40.), 3);
        assert!(s.released);
        for i in 1..DURATION {
            s.step(4, target(1, 9, 0, 40.), (i + 4) as u64);
        }
        assert!(!s.active());
        s.step(5, target(1, 9, 0, 40.), 20_000);
        assert_eq!(s.remaining, DURATION);
    }
    #[test]
    fn absent_and_switch_do_not_reuse_timer_or_count_offline() {
        let mut s = Chase::new(4);
        for i in 0..500 {
            s.step(4, target(10, 0, 0, 40.), i);
        }
        let old = s;
        s.step(4, None, 1_000_000);
        assert_eq!(s, old);
        s.step(4, target(11, 0, 0, 40.), 23);
        assert_eq!(s.stationary, 1);
        s.step(5, None, 24);
        assert_eq!(s.remaining, DURATION);
        s.step(5, target(11, 0, 0, 40.), 25);
        assert!(s.active());
        s.step(5, target(11, 9, 0, 100.), 26);
        assert!(s.released);
        assert_eq!(s.remaining, DURATION);
        s.step(5, target(11, 9, 0, 100.), 28);
        assert_eq!(s.remaining, DURATION - 1);
        s.step(5, target(12, 9, 0, 100.), 29);
        assert!(!s.active());
        assert_eq!(s.stationary, 1);
    }
    #[test]
    fn pending_first_target_and_persistent_roundtrip() {
        let mut s = Chase::new(3);
        s.step(4, None, 1);
        assert!(!s.active());
        assert_eq!(s.remaining, DURATION);
        assert_eq!(decode(&encode(&s).unwrap()).unwrap(), s);
        s.step(4, target(0xabcdef, -12, 7, 80.), 2);
        assert!(s.active());
        s.step(4, target(0xabcdef, -3, 7, 80.), 3);
        assert!(s.released);
        let mut t = encode(&s).unwrap();
        assert_eq!(decode(&t).unwrap(), s);
        t.insert("remaining".into(), Tag::Int(12001));
        assert!(decode(&t).is_err());
        t = encode(&s).unwrap();
        t.insert("target".into(), Tag::String("0".into()));
        assert!(decode(&t).is_err());
        t = encode(&s).unwrap();
        t.insert("x".into(), Tag::Int(i32::MAX));
        assert!(decode(&t).is_err());
    }
    fn finishing(d: f64) -> Chase {
        let mut c = Chase::new(4);
        c.target = Some(1);
        c.anchor = [0, 0];
        c.released = true;
        c.remaining = 1;
        assert!(c.step(4, target(1, 0, 0, d), 4));
        c
    }
    #[test]
    fn real_chase_end_wait_and_distance_gate() {
        let mut c = finishing(80.);
        assert_eq!(c.wait, WAIT);
        assert_eq!(c.protection(), Protection::Waiting(1));
        assert!(c.protection().player(1));
        assert!(!c.protection().player(2));
        assert!(!c.protection().mobs());
        assert!(c.protection().projectiles());
        for i in 1..WAIT {
            c.step(4, target(1, 0, 0, 180.), i as u64);
        }
        assert_eq!(c.wait, 1);
        assert!(!c.distracted());
        assert!(c.step(4, target(1, 0, 0, 180.), WAIT as u64));
        assert_eq!(c.distracted, DISTRACTED);
        assert!(c.protection().player(2));
        assert!(c.protection().mobs());
        assert!(c.set_waypoint([96, 0]));
        assert!(!c.set_waypoint([1, 2]));
        for i in 1..DISTRACTED {
            c.step(4, target(1, 0, 0, 180.), i as u64);
        }
        assert_eq!(c.distracted, 1);
        c.step(4, target(1, 0, 0, 180.), DISTRACTED as u64);
        assert_eq!(c.protection(), Protection::None);
        assert_eq!(c.waypoint(), None);
        let mut close = finishing(80.);
        for i in 0..WAIT {
            close.step(4, target(1, 0, 0, 80.), i as u64);
        }
        assert_eq!(close.protection(), Protection::None);
        assert_eq!(finishing(150.).protection(), Protection::Distracted);
    }
    #[test]
    fn distraction_is_scoped_and_valid_old_saves_load() {
        let mut c = finishing(180.);
        assert!(c.set_waypoint([-48, 20]));
        let old = c;
        c.step(4, None, 999);
        assert_eq!(c, old);
        let data = encode(&c).unwrap();
        assert_eq!(decode(&data).unwrap(), c);
        let mut broken = data.clone();
        broken.insert("wait".into(), Tag::Int(1));
        assert!(decode(&broken).is_err());
        broken = data.clone();
        broken.insert("waypoint_x".into(), Tag::Int(i32::MAX));
        assert!(decode(&broken).is_err());
        c.step(5, target(1, 0, 0, 180.), 7);
        assert!(c.active());
        assert_eq!(c.protection(), Protection::None);
        let mut c = finishing(170.);
        c.step(4, target(2, 0, 0, 170.), 7);
        assert!(!c.active());
        assert_eq!(c.protection(), Protection::None);
        let mut legacy = encode(&Chase::new(4)).unwrap();
        for k in [
            "wait",
            "distracted",
            "waypoint",
            "waypoint_x",
            "waypoint_z",
            "attempts",
            "attempt_decay",
        ] {
            legacy.remove(&k.into());
        }
        assert_eq!(decode(&legacy).unwrap(), Chase::new(4));
    }
    #[test]
    fn wandering_only_chooses_loaded_away_location() {
        let origin = [0., 64., 0.];
        let player = [100., 64., 0.];
        let mut reads = 0;
        let p = choose_waypoint(origin, player, 9, |p| {
            reads += 1;
            p[0] < -40
        })
        .unwrap();
        assert!(p[0] < -40);
        assert!(reads <= 15);
        assert!(logic::hypot2(p[0] as f64 - 100., p[1] as f64) > 116.);
        reads = 0;
        assert!(
            choose_waypoint(origin, player, 9, |_| {
                reads += 1;
                false
            })
            .is_none()
        );
        assert_eq!(reads, 15);
        assert!(choose_waypoint([f64::NAN, 64., 0.], player, 9, |_| true).is_none());
    }
    #[derive(Default)]
    struct Store {
        values: HashMap<u32, Attachments>,
    }
    impl AttachmentHost for Store {
        fn attachments(
            &mut self,
            holder: Holder,
            _: AttachmentAccess,
        ) -> Result<&mut Attachments, AttachmentError> {
            match holder {
                Holder::Entity(id) => self
                    .values
                    .get_mut(&id)
                    .ok_or(AttachmentError::MissingHolder),
                _ => Err(AttachmentError::MissingHolder),
            }
        }
    }
    impl LevelHost for Store {}
    impl LevelRandomHost for Store {
        fn attachments(&mut self) -> &mut dyn AttachmentStore {
            self
        }
    }
    #[test]
    fn native_attachment_persists_chase_across_reload_and_is_scoped() {
        let mut store = Store::default();
        store.values.insert(41, Attachments::default());
        store.values.insert(42, Attachments::default());
        let h = Holder::Entity(41);
        let mut c = Chase::new(3);
        c.step(4, target(8, 0, 0, 50.), 1);
        c.step(4, target(8, 9, 0, 50.), 2);
        assert!(c.released);
        SAVE.set(&mut store, h, c).unwrap();
        let saved = store.values[&41].to_nbt();
        store.values.insert(41, Attachments::from_nbt(saved));
        assert_eq!(SAVE.get_existing(&mut store, h).unwrap(), Some(c));
        assert_eq!(
            SAVE.get_existing(&mut store, Holder::Entity(42)).unwrap(),
            None
        );
        let mut loaded = SAVE.get_existing(&mut store, h).unwrap().unwrap();
        loaded.step(4, target(8, 9, 0, 50.), 3);
        assert_eq!(loaded.remaining, c.remaining - 1);
    }
    #[test]
    fn native_save_preserves_runaway_count_and_partial_decay() {
        let mut store = Store::default();
        store.values.insert(81, Attachments::default());
        store.values.insert(82, Attachments::default());
        let h = Holder::Entity(81);
        let mut c = Chase::new(4);
        for i in 0..RUNAWAY_STAY {
            c.step(4, target(7, 0, 0, 40.), i as u64);
        }
        c.step(4, target(7, 9, 0, 40.), 3000);
        for i in 0..RUNAWAY_DECAY - 1 {
            c.step(4, target(7, 9, 0, 40.), i as u64);
        }
        assert_eq!((c.attempts, c.decay), (1, RUNAWAY_DECAY - 1));
        SAVE.set(&mut store, h, c).unwrap();
        let nbt = store.values[&81].to_nbt();
        store.values.insert(81, Attachments::from_nbt(nbt));
        let mut loaded = SAVE.get_existing(&mut store, h).unwrap().unwrap();
        assert_eq!(loaded, c);
        assert_eq!(
            SAVE.get_existing(&mut store, Holder::Entity(82)).unwrap(),
            None
        );
        assert!(loaded.step(4, target(7, 9, 0, 40.), 12345));
        assert_eq!((loaded.attempts, loaded.decay), (0, 0));
    }
    #[test]
    fn distraction_attachment_resumes_saved_goal_and_timer() {
        let mut store = Store::default();
        store.values.insert(71, Attachments::default());
        let mut c = finishing(180.);
        assert!(c.set_waypoint([48, 64]));
        let h = Holder::Entity(71);
        SAVE.set(&mut store, h, c).unwrap();
        let nbt = store.values[&71].to_nbt();
        store.values.insert(71, Attachments::from_nbt(nbt));
        let mut loaded = SAVE.get_existing(&mut store, h).unwrap().unwrap();
        assert_eq!(loaded, c);
        loaded.step(4, target(1, 0, 0, 180.), 9);
        assert_eq!(loaded.distracted, DISTRACTED - 1);
        assert_eq!(loaded.waypoint(), Some([48, 64]));
        assert_eq!(loaded.protection(), Protection::Distracted);
    }
}

#[cfg(test)]
mod runaway_tests {
    use super::*;
    fn t(id: u128, x: i32) -> Option<(u128, [i32; 2], f64)> {
        Some((id, [x, 0], 40.))
    }
    fn stay(c: &mut Chase, id: u128, x: i32, n: u32) {
        for i in 0..n {
            c.step(4, t(id, x), u64::from(i));
        }
    }
    #[test]
    fn five_qualified_departures_trigger_full_chase_not_boundary_spam() {
        let mut c = Chase::new(4);
        stay(&mut c, 1, 0, RUNAWAY_STAY - 1);
        c.step(4, t(1, 9), 5000);
        assert_eq!(c.attempts, 0);
        let mut at = 9;
        for attempt in 1..=RUNAWAY_LIMIT {
            stay(&mut c, 1, at, RUNAWAY_STAY);
            at += 9;
            assert!(c.step(4, t(1, at), 6000));
            if attempt < RUNAWAY_LIMIT {
                assert_eq!(c.attempts, attempt);
                assert!(!c.active());
                at += 9;
                c.step(4, t(1, at), 6001);
                assert_eq!(c.attempts, attempt);
            }
        }
        assert_eq!(c.attempts, 0);
        assert!(c.active() && c.released);
        assert_eq!(c.remaining, DURATION);
        c.step(4, t(1, at), 6002);
        assert_eq!(c.remaining, DURATION - 1);
    }
    #[test]
    fn decay_is_continuous_loaded_stationarity_and_pauses_without_target() {
        let mut c = Chase::new(4);
        stay(&mut c, 1, 0, RUNAWAY_STAY);
        c.step(4, t(1, 9), 1);
        stay(&mut c, 1, 9, RUNAWAY_DECAY - 1);
        assert_eq!((c.attempts, c.decay), (1, RUNAWAY_DECAY - 1));
        let old = c;
        c.step(4, None, 1_000_000);
        assert_eq!(c, old);
        assert!(c.step(4, t(1, 9), 1_000_001));
        assert_eq!((c.attempts, c.decay), (0, 0));
        // Moving within the original circle counts as staying; departure
        // resets decay. Entering a new target's circle cannot inherit it.
        c = Chase::new(4);
        stay(&mut c, 1, 0, RUNAWAY_STAY);
        c.step(4, t(1, 9), 1);
        stay(&mut c, 1, 16, 100);
        assert_eq!(c.decay, 100);
        c.step(4, t(1, 18), 2);
        assert_eq!((c.attempts, c.decay), (1, 0));
        c.step(4, t(2, 18), 3);
        assert_eq!((c.attempts, c.decay), (0, 0));
    }
    #[test]
    fn legacy_and_new_attachment_codecs_reject_partial_or_invalid_state() {
        let mut c = Chase::new(4);
        stay(&mut c, 1, 0, RUNAWAY_STAY);
        c.step(4, t(1, 9), 1);
        stay(&mut c, 1, 9, 120);
        let saved = encode(&c).unwrap();
        assert_eq!(decode(&saved).unwrap(), c);
        let mut bad = saved.clone();
        bad.remove(&"attempt_decay".into());
        assert!(decode(&bad).is_err());
        bad = saved.clone();
        bad.insert("attempts".into(), Tag::Byte(5));
        assert!(decode(&bad).is_err());
        bad = saved.clone();
        bad.insert("attempt_decay".into(), Tag::Int(RUNAWAY_DECAY as i32));
        assert!(decode(&bad).is_err());
        bad = saved.clone();
        bad.remove(&"attempt_decay".into());
        bad.remove(&"attempts".into());
        let old = decode(&bad).unwrap();
        assert_eq!((old.attempts, old.decay), (0, 0));
        assert_eq!(old.stationary, c.stationary);
        let mut loaded = decode(&saved).unwrap();
        loaded.step(5, t(1, 9), 9000);
        assert_eq!((loaded.attempts, loaded.decay), (0, 0));
        assert!(loaded.active());
    }
    #[test]
    fn existing_chase_and_distraction_are_not_restarted_by_runaway_attempts() {
        let mut c = Chase::new(3);
        c.step(4, t(1, 0), 0);
        stay(&mut c, 1, 0, RUNAWAY_STAY);
        c.step(4, t(1, 9), 1);
        assert_eq!(c.attempts, 0);
        assert!(c.released);
        assert_eq!(c.remaining, DURATION - 1);
        c = Chase::new(4);
        c.target = Some(1);
        c.wait = WAIT;
        // Last tick of waiting, already stationary: never count during wait.
        c.stationary = RUNAWAY_STAY;
        c.step(4, t(1, 9), 2);
        assert_eq!(c.attempts, 0);
        assert_eq!(c.wait, WAIT - 1);
    }
}
