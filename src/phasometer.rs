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
const UPGRADED: &str = "IsUpgraded";
fn is_upgraded(stack:&ItemStack)->bool {
    let data=inventory_bomb_data(stack);
    matches!(comp_get(&data,UPGRADED),Some(Tag::Byte(1)|Tag::Short(1)|Tag::Int(1)|Tag::Long(1)))
}
/// Percentage of actual consumed units between the current major phase's
/// threshold and the next major phase. Phase 7 has its existing final torn
/// threshold; phase 5.5 is gated by the bomb, not a fictitious timer.
fn phase_progress(stage:u8,consumed:u64)->Option<(u8,u64,u64)> {
    let i=usize::from(stage);let phase=*STAGE_PHASE.get(i)?;
    if i==STAGE_REQ.len()-1 {return None}
    let start_index=STAGE_PHASE.iter().position(|&x|x==phase)?;
    let start=STAGE_REQ[start_index];
    let next=STAGE_PHASE.iter().position(|&x|x>phase).map(|i|STAGE_REQ[i]).unwrap_or(FINAL_REQ);
    let total=next.checked_sub(start).filter(|v|*v>0)?;
    let consumed=if i==12{consumed.min(STAGE_REQ[13]-1)}else{consumed};
    let progress=consumed.saturating_sub(start).min(total);
    Some((phase,progress,total))
}
fn progress_text(stage:u8,consumed:u64)->String {
    let Some((phase,n,d))=phase_progress(stage,consumed)else{return "最终相位".to_owned()};
    // Floor to tenths of a percent so the bomb-gated 99.999% never rounds to 100%.
    let tenths=(u128::from(n)*1000/u128::from(d))as u64;
    let label=if phase==7{"最终撕裂"}else{"下一相位"};
    let gate=if stage==12{"（需超级炸弹）"}else{""};
    format!("{label} {}.{}%{gate}",tenths/10,tenths%10)
}
/// Resolve the actual selected ultimate target, never an unrelated nearest
/// entity or a stale player ID in a different dimension.
fn ultimate_target_name(h:&dyn ServerHost,level:LevelRef,target:Option<u32>)->Option<String>{
    let id=target?;
    let p=level.online_players(h)?.into_iter().find(|p|p.entity().id()==id)?;
    let e=p.entity();
    if p.is_spectator(h)!=Some(false)||e.level(h)!=Some(level)||e.is_alive(h)!=Some(true){return None}
    e.name(h).filter(|n|!n.is_empty())
}
struct UpgradeRecipe { instrument:ItemKey,diamond:ItemKey,eye:ItemKey }
impl UpgradeRecipe {
    fn input<'a>(&self,g:&'a CraftingGrid)->Option<&'a ItemStack>{
        if g.width!=3||g.height!=3||g.cells.len()!=9{return None}
        let slots=[None,Some(self.eye),None,Some(self.diamond),Some(self.instrument),Some(self.diamond),None,Some(self.eye),None];
        for (cell,key) in g.cells.iter().zip(slots){match (cell,key){(None,None)=>{},(Some(s),Some(k)) if s.count()>0&&s.item()==k&&!s.provenance_flagged()=>{},_=>return None}}
        g.cells[4].as_ref().filter(|stack|!is_upgraded(stack))
    }
}
impl CraftingRecipeKind for UpgradeRecipe {
    type Value=();
    fn codec(&self)->Option<CraftingRecipeCodec<()>>{Some(CraftingRecipeCodec::wire())}
    fn decode(&self,json:&str)->Result<(),String>{let t=json.trim();if t.starts_with('{')&&t.ends_with('}')&&t[1..t.len()-1].trim().is_empty(){Ok(())}else{Err("phasometer upgrade expects an empty object".into())}}
    fn write(&self,_:&())->Result<String,String>{Ok("{}".into())}
    fn matches(&self,_:&(),g:CraftingGrid)->bool{self.input(&g).is_some()}
    fn assemble(&self,_:&(),g:CraftingGrid)->Option<ItemStack>{
        let mut stack=self.input(&g)?.clone();stack.set_count(1).ok()?;
        let mut data=inventory_bomb_data(&stack);data.insert(UPGRADED.into(),Tag::Byte(1));
        let mut patch=Compound::new();patch.insert("minecraft:custom_data".into(),Tag::Compound(data));stack.apply_components(&patch).ok()?;Some(stack)
    }
    fn remaining_items(&self,_:&(),g:CraftingGrid)->Option<Vec<Option<ItemStack>>>{self.input(&g)?;Some(vec![None;g.cells.len()])}
}
pub fn register_recipe(r:&mut dyn Registrar,instrument:ItemKey){
    let diamond=r.item_key("minecraft:diamond");let eye=r.item_key("minecraft:ender_eye");
    r.register_crafting_recipe_serializer("upgrade_phasometer",UpgradeRecipe{instrument,diamond,eye});
}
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
    consumed:u64,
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
                    consumed:s.consumed,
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
        let held=l.used_item_hand(h).and_then(|hand|l.hand_item(h,hand));
        let using = p.is_spectator(h) == Some(false)
            && pe.is_alive(h) == Some(true)
            && held.as_ref().is_some_and(|s|s.count()>0&&s.item().id(h)==ITEM);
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
            let upgraded=held.as_ref().is_some_and(is_upgraded);
            let line = inspect(h, p)
                .map(|(r,d)| {
                    let basic=r.line(d);
                    if !upgraded{return basic}
                    let target=if r.dying||r.recovery>0||r.grace>0{None}else{p.level(h).and_then(|level|ultimate_target_name(h,level,r.target))}.unwrap_or_else(||"无".into());
                    format!("{basic} · {} · 终极目标：{target}",progress_text(r.stage,r.consumed))
                })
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
    fn tooltip(&self,_:&dyn ClientHost,e:&mut TooltipEvent<'_>){
        let text=if is_upgraded(e.stack){"已升级：显示相位进度与终极目标"}else{"升级：工作台中心放相位计，上下末影之眼，左右钻石"};
        e.lines.push((Text::literal(text),if is_upgraded(e.stack){0xFF55FFFF}else{0xFFAAAAAA}));
    }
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
    fn upgraded_phase_progress_uses_real_major_thresholds_and_bomb_gate(){
        assert_eq!(phase_progress(0,50),Some((0,50,100)));
        assert_eq!(phase_progress(2,250),Some((1,150,300)));
        assert_eq!(phase_progress(10,106900),Some((4,88100,176200)));
        assert_eq!(phase_progress(12,u64::MAX),Some((5,156399,156400)));
        assert!(progress_text(12,u64::MAX).contains("99.9%"));
        assert_eq!(phase_progress(15,580800),Some((7,0,1544200)));
        assert_eq!(phase_progress(16,FINAL_REQ),None);
        assert_eq!(phase_progress(17,0),None);
    }
    #[test]
    fn shaped_upgrade_preserves_components_and_rejects_duplicates(){
        use mod_api::__private::parts_installation::item_key;
        let recipe=UpgradeRecipe{instrument:item_key(201),diamond:item_key(202),eye:item_key(203)};
        let mut original=ItemStack::new(recipe.instrument,1).unwrap();
        let mut data=Compound::new();data.insert("OtherData".into(),Tag::Int(73));let mut patch=Compound::new();patch.insert("minecraft:custom_data".into(),Tag::Compound(data.clone()));patch.insert("minecraft:repair_cost".into(),Tag::Int(9));original.apply_components(&patch).unwrap();
        let grid=|p:ItemStack|{let s=|k|ItemStack::new(k,2);CraftingGrid::new(3,3,vec![None,s(recipe.eye),None,s(recipe.diamond),Some(p),s(recipe.diamond),None,s(recipe.eye),None]).unwrap()};
        let g=grid(original.clone());assert!(recipe.matches(&(),g.clone()));
        let out=recipe.assemble(&(),g.clone()).unwrap();assert!(is_upgraded(&out));assert!(!is_upgraded(&original));assert_eq!(out.count(),1);
        data.insert(UPGRADED.into(),Tag::Byte(1));assert_eq!(inventory_bomb_data(&out),data);assert_eq!(comp_get(out.components().unwrap().as_nbt(),"minecraft:repair_cost"),Some(&Tag::Int(9)));
        assert_eq!(recipe.remaining_items(&(),g),Some(vec![None;9]));assert!(!recipe.matches(&(),grid(out)));
        let mut legacy=original.clone();let mut legacy_data=inventory_bomb_data(&legacy);legacy_data.insert(UPGRADED.into(),Tag::Int(1));let mut legacy_patch=Compound::new();legacy_patch.insert("minecraft:custom_data".into(),Tag::Compound(legacy_data));legacy.apply_components(&legacy_patch).unwrap();assert!(is_upgraded(&legacy));assert!(!recipe.matches(&(),grid(legacy)));
        let mut bad=grid(original.clone());bad.cells.swap(0,1);assert!(!recipe.matches(&(),bad));
        let mut extra=grid(original);extra.cells[8]=ItemStack::new(recipe.diamond,1);assert!(!recipe.matches(&(),extra));
    }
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
            consumed:0,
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
