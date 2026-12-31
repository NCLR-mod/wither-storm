//! CWSM 3.3: the phasometer is a spyglass-like instrument that reads the
//! actual storm it is aimed at, not the nearest storm in the dimension.
//! https://github.com/nonamecrackers2/cwsm-update-info/blob/main/1.19.4-3.3-changelog.md
//! https://crackerswitherstormmod.wiki.gg/wiki/Guide:Frequently_asked_questions
//! NCLR's native scope predicate is vanilla-ID-only. Use the public use,
//! FOV, hand and GUI hooks so the original item ID keeps its own scope.
use super::*;
use std::collections::HashSet;
const ITEM: &str = "wither_storm:phasometer";
const RANGE: f64 = 1024.;
const USE_TICKS: i32 = 1200;
static SCOPING: LazyLock<Mutex<HashSet<u128>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

pub fn reset() {
    lock(&SCOPING).clear();
}

pub fn client_scoping(h: &dyn ClientHost) -> bool {
    if !h.camera_type().is_first_person() {
        return false;
    }
    let Some(p) = h.local_player() else {
        return false;
    };
    if p.is_spectator(h) != Some(false) {
        return false;
    }
    let Some(use_state) = h.local_item_use() else {
        return false;
    };
    use_state.ticks_remaining > 0
        && h.living(p.entity())
            .and_then(|l| l.hand_item(h, use_state.hand))
            .is_some_and(|s| s.count() > 0 && s.item().id(h) == ITEM)
}

fn direction(yaw: f32, pitch: f32) -> Option<[f64; 3]> {
    if !yaw.is_finite() || !pitch.is_finite() {
        return None;
    }
    let (yaw, pitch) = (f64::from(yaw).to_radians(), f64::from(pitch).to_radians());
    Some([
        -yaw.sin() * pitch.cos(),
        -pitch.sin(),
        yaw.cos() * pitch.cos(),
    ])
}

/// The ray intersects the real native collision box at its first entry,
/// not the huge distant-render bounds nor a nearest-entity approximation.
fn ray_entry(eye: [f64; 3], dir: [f64; 3], bb: [[f64; 3]; 2], limit: f64) -> Option<f64> {
    if !eye
        .iter()
        .chain(dir.iter())
        .chain(bb.iter().flatten())
        .all(|x| x.is_finite())
        || !limit.is_finite()
        || limit <= 0.
        || (0..3).any(|i| bb[0][i] > bb[1][i])
    {
        return None;
    }
    if dir.iter().all(|x| x.abs() < 1e-12) {
        return None;
    }
    let (mut low, mut high) = (0.0f64, limit);
    for i in 0..3 {
        if dir[i].abs() < 1e-12 {
            if eye[i] < bb[0][i] || eye[i] > bb[1][i] {
                return None;
            }
        } else {
            let a = (bb[0][i] - eye[i]) / dir[i];
            let b = (bb[1][i] - eye[i]) / dir[i];
            low = low.max(a.min(b));
            high = high.min(a.max(b));
            if low > high {
                return None;
            }
        }
    }
    Some(low)
}

const PHASES: [&str; 17] = [
    "0.0", "1.0", "1.1", "1.2", "2.0", "2.1", "3.0", "3.1", "3.2", "4.0", "4.5", "5.0", "5.5",
    "6.0", "6.5", "7.0", "7.5",
];

#[derive(Clone, Copy)]
struct Reading {
    stage: u8,
    dying: bool,
    recovery: u32,
    grace: u32,
    hole: bool,
    target: Option<u32>,
    chasing: bool,
    waiting: bool,
    distracted: bool,
}
impl Reading {
    fn line(self, distance: f64) -> String {
        let phase = PHASES.get(self.stage as usize).unwrap_or(&"?");
        let state = if self.dying {
            "正在崩解"
        } else if self.recovery > 0 {
            "暂时倒下"
        } else if self.grace > 0 {
            "召唤保护"
        } else if self.distracted {
            "分心中"
        } else if self.waiting {
            "分心等待"
        } else if self.chasing && self.target.is_some() {
            "加速追逐中"
        } else if self.target.is_some() {
            "普通跟随"
        } else {
            "未追踪"
        };
        let bomb = if logic::can_dismantle(self.stage, self.dying, self.recovery) {
            "可"
        } else {
            "不可"
        };
        let hole = if self.hole { " · 腹腔已开启" } else { "" };
        format!("相位 {phase} · {distance:.0} 格 · {state} · {bomb}使用超级炸弹{hole}")
    }
}
fn inspect(h: &dyn ServerHost, p: PlayerRef) -> Option<(Reading, f64)> {
    let player = p.entity();
    let (level, eye, rot) = (p.level(h)?, player.eye_position(h)?, player.rotation(h)?);
    let dir = direction(rot[0], rot[1])?;
    // Read just the adopted, bounded main storms; never enumerate all mobs.
    let states: Vec<_> = lock(&STORMS)
        .iter()
        .map(|(&id, s)| {
            (
                id,
                Reading {
                    stage: s.stage,
                    dying: s.dying,
                    recovery: s.recovery_ticks,
                    grace: s.resummon_grace,
                    hole: s.hole_open,
                    target: s.target_id,
                    chasing: s.chase.active(),
                    waiting: s.chase.waiting(),
                    distracted: s.chase.distracted(),
                },
            )
        })
        .collect();
    let mut hits = Vec::new();
    for (id, reading) in states {
        let Some(e) = h.entity(id) else { continue };
        if e.level(h) != Some(level)
            || e.is_alive(h) != Some(true)
            || e.kind(h)
                .is_none_or(|k| k.id(h) != "wither_storm:wither_storm")
        {
            continue;
        }
        let Some(distance) = e
            .bounding_box(h)
            .and_then(|bb| ray_entry(eye, dir, bb, RANGE))
        else {
            continue;
        };
        hits.push((distance, id, reading));
    }
    hits.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let (distance, _, reading) = hits.first().copied()?;
    // Respect terrain. An unloaded ray is unknown, not a clear line of sight;
    // do not force-load chunks or show the status of a storm behind a wall.
    if distance > 0.04 {
        let end = std::array::from_fn(|i| eye[i] + dir[i] * (distance - 0.02));
        let hit = level.clip(h, eye, end, ClipBlock::Collider, ClipFluid::None)?;
        if !hit.miss || hit.world_border {
            return None;
        }
    }
    Some((reading, distance))
}

pub fn tick(h: &mut dyn ServerHost, now: u64) {
    if now % 5 != 0 {
        return;
    }
    let players = h.players().server_players();
    let mut active = HashSet::new();
    let previous = std::mem::take(&mut *lock(&SCOPING));
    for p in players {
        let pe = p.entity();
        let Some(l) = h.living(pe) else { continue };
        let using = p.is_spectator(h) == Some(false)
            && pe.is_alive(h) == Some(true)
            && l.used_item_hand(h)
                .and_then(|hand| l.hand_item(h, hand))
                .is_some_and(|s| s.count() > 0 && s.item().id(h) == ITEM);
        if using {
            active.insert(p.uuid());
            if !previous.contains(&p.uuid()) {
                if let (Some(level), Some(at)) = (p.level(h), pe.position(h)) {
                    let _ = level.play_sound(
                        h,
                        "minecraft:item.spyglass.use",
                        at,
                        SoundSource::Players,
                        1.,
                        1.,
                    );
                }
            }
            let line = inspect(h, p)
                .map(|(r, d)| r.line(d))
                .unwrap_or_else(|| "相位仪：请瞄准凋零风暴主体".into());
            let _ = p.action_bar(h, Text::literal(line));
        } else if previous.contains(&p.uuid()) {
            if pe.is_alive(h) == Some(true) {
                if let (Some(level), Some(at)) = (p.level(h), pe.position(h)) {
                    let _ = level.play_sound(
                        h,
                        "minecraft:item.spyglass.stop_using",
                        at,
                        SoundSource::Players,
                        1.,
                        1.,
                    );
                }
            }
            let _ = p.action_bar(h, Text::literal(""));
        }
    }
    *lock(&SCOPING) = active;
}

/// At the crosshair layer, before hotbar / chat. Prefer the vanilla scope
/// asset when available in the GUI atlas, otherwise draw its opaque aperture.
pub fn draw_scope(draw: &mut dyn DrawContext) {
    let [w, h] = draw.size();
    if !w.is_finite() || !h.is_finite() || w <= 0. || h <= 0. {
        return;
    }
    let s = w.min(h);
    let x = (w - s) * 0.5;
    let y = (h - s) * 0.5;
    let black = 0xff000000;
    draw.fill([0., 0., w, y], black);
    draw.fill([0., y + s, w, h - y - s], black);
    draw.fill([0., y, x, s], black);
    draw.fill([x + s, y, w - x - s, s], black);
    if !draw.sprite(
        "misc/spyglass_scope",
        [0., 0., 256., 256.],
        [x, y, s, s],
        None,
    ) {
        // Circle inscribed in the square, clipped via four sets of wedges.
        let c = [w * 0.5, h * 0.5];
        let r = s * 0.5;
        for i in 0..32 {
            let point = |j: usize| {
                let a = j as f32 * std::f32::consts::TAU / 32.;
                let (sin, cos) = a.sin_cos();
                let k = 1. / sin.abs().max(cos.abs());
                (
                    [c[0] + r * cos, c[1] + r * sin],
                    [c[0] + r * cos * k, c[1] + r * sin * k],
                )
            };
            let (a, aa) = point(i);
            let (b, bb) = point(i + 1);
            draw.quad([a, aa, bb, b], black);
        }
    }
}

pub struct PhasometerPart;
#[mod_api::horizon_part]
impl ItemPart for PhasometerPart {
    fn use_duration(&self, _: &dyn Host, e: &mut UseDurationEvent<'_>) {
        e.duration = USE_TICKS;
    }
    fn use_animation(&self, _: &dyn ClientHost, e: &mut UseAnimationEvent<'_>) {
        *e.animation = UseAnimation::Spyglass;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    #[test]
    fn only_real_line_hit_not_nearest() {
        let eye = [0., 1., 0.];
        let dir = direction(0., 0.).unwrap();
        assert_eq!(
            ray_entry(eye, dir, [[-1., 0., 20.], [1., 3., 22.]], RANGE),
            Some(20.)
        );
        assert_eq!(
            ray_entry(eye, dir, [[2., 0., 2.], [3., 3., 4.]], RANGE),
            None
        );
        assert_eq!(
            ray_entry(eye, dir, [[-1., 0., -4.], [1., 3., -2.]], RANGE),
            None
        );
        assert_eq!(
            ray_entry(eye, dir, [[-1., 0., 1025.], [1., 3., 1030.]], RANGE),
            None
        );
        assert_eq!(
            ray_entry(eye, dir, [[-1., 0., -1.], [1., 3., 1.]], RANGE),
            Some(0.)
        );
        assert!(direction(f32::NAN, 0.).is_none());
        assert_eq!(
            ray_entry(eye, [0.; 3], [[-1., 0., -1.], [1., 3., 1.]], RANGE),
            None
        );
        assert!(
            ray_entry(
                [0.; 3],
                direction(90., 0.).unwrap(),
                [[-30., -1., -1.], [-20., 1., 1.]],
                RANGE
            )
            .is_some()
        );
        assert!(
            ray_entry(
                [0.; 3],
                direction(0., -45.).unwrap(),
                [[-1., 19., 19.], [1., 21., 21.]],
                RANGE
            )
            .is_some()
        );
    }
    #[derive(Default)]
    struct ScopeDraw {
        fills: Vec<[f32; 4]>,
        quads: usize,
        has_sprite: bool,
        size: [f32; 2],
    }
    impl DrawContext for ScopeDraw {
        fn size(&self) -> [f32; 2] {
            self.size
        }
        fn fill(&mut self, r: [f32; 4], color: u32) {
            assert_eq!(color, 0xff000000);
            assert!(r.iter().all(|v| v.is_finite() && *v >= 0.));
            let [x, y, w, h] = r;
            let [sw, sh] = self.size;
            assert!(x + w <= sw + 0.001 && y + h <= sh + 0.001);
            // The scope's centre must never be painted over by a side fill.
            assert!(!(sw / 2. > x && sw / 2. < x + w && sh / 2. > y && sh / 2. < y + h));
            self.fills.push(r);
        }
        fn sprite(&mut self, name: &str, src: [f32; 4], dst: [f32; 4], _: Option<u32>) -> bool {
            assert_eq!(name, "misc/spyglass_scope");
            assert_eq!(src, [0., 0., 256., 256.]);
            assert_eq!(dst[2], dst[3]);
            self.has_sprite
        }
        fn quad(&mut self, corners: [[f32; 2]; 4], color: u32) {
            assert_eq!(color, 0xff000000);
            assert!(corners.iter().flatten().all(|v| v.is_finite()));
            self.quads += 1;
        }
    }
    #[test]
    fn scope_uses_vanilla_sprite_or_unobscured_fallback() {
        for (size, has_sprite) in [
            ([320., 180.], false),
            ([180., 320.], true),
            ([200., 200.], false),
        ] {
            let mut d = ScopeDraw {
                size,
                has_sprite,
                ..Default::default()
            };
            draw_scope(&mut d);
            assert_eq!(d.fills.len(), 4);
            assert_eq!(d.quads, if has_sprite { 0 } else { 32 });
        }
        let mut d = ScopeDraw::default();
        draw_scope(&mut d);
        assert!(d.fills.is_empty());
    }
    #[test]
    fn read_phase_and_real_bomb_gate() {
        let mut r = Reading {
            stage: 12,
            dying: false,
            recovery: 0,
            grace: 0,
            hole: false,
            target: Some(42),
            chasing: false,
            waiting:false,
            distracted:false,
        };
        assert!(r.line(50.).contains("普通跟随"));
        r.waiting=true;
        assert!(r.line(50.).contains("分心等待"));
        r.waiting=false;r.distracted=true;
        assert!(r.line(50.).contains("分心中"));
        r.distracted=false;
        r.chasing=true;
        assert!(r.line(50.).contains("加速追逐"));
        assert!(r.line(50.).contains("5.5") && r.line(50.).contains("可使用超级炸弹"));
        r.recovery = 10;
        assert!(r.line(50.).contains("不可使用超级炸弹") && r.line(50.).contains("暂时倒下"));
        r.stage = 16;
        r.recovery = 0;
        r.hole = true;
        r.target = None;
        assert!(
            r.line(50.).contains("7.5")
                && r.line(50.).contains("腹腔已开启")
                && r.line(50.).contains("未追踪")
        );
        r.dying = true;
        assert!(r.line(50.).contains("正在崩解"));
    }
}
