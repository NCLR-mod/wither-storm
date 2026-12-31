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
const NEAR: f64 = 80.; // Existing phase-four+ horizontal consumption radius.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Chase {
    phase: u8,
    target: Option<u128>,
    anchor: [i32; 2],
    stationary: u32,
    remaining: u32,
    released: bool,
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
        }
    }
    pub fn active(self) -> bool {
        self.remaining > 0 && self.target.is_some()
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
            self.target = Some(uuid);
            self.anchor = chunk;
            self.stationary = 0;
            self.released = false;
        }
        let left = !within(self.anchor, chunk);
        if left {
            self.anchor = chunk;
            self.stationary = 0;
            if self.remaining > 0 {
                self.released = true;
            }
        } else {
            self.stationary = self.stationary.saturating_add(1).min(STATIONARY);
        }
        let started = self.remaining == 0 && self.stationary >= STATIONARY;
        if started {
            self.remaining = DURATION;
            self.released = false;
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
            }
        }
        old.phase != self.phase
            || old.target != self.target
            || old.anchor != self.anchor
            || old.released != self.released
            || (old.remaining == 0) != (self.remaining == 0)
            || major
            || started
    }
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
}
