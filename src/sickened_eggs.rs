use mod_api::*;

const EGGS: [(&str, &str, &str, f64, f64); 18] = [
    ("bee", "bee", "蜜蜂", 0.7, 0.6),
    ("cat", "cat", "猫", 0.6, 0.7),
    ("chicken", "chicken", "鸡", 0.4, 0.7),
    ("cow", "cow", "牛", 0.9, 1.4),
    ("creeper", "creeper", "苦力怕", 0.6, 1.7),
    ("iron_golem", "iron_golem", "铁傀儡", 1.4, 2.7),
    ("mushroom_cow", "mooshroom", "哞菇", 0.9, 1.4),
    ("parrot", "parrot", "鹦鹉", 0.5, 0.9),
    ("phantom", "phantom", "幻翼", 0.9, 0.5),
    ("pig", "pig", "猪", 0.9, 0.9),
    ("pillager", "pillager", "掠夺者", 0.6, 1.95),
    ("skeleton", "skeleton", "骷髅", 0.6, 1.99),
    ("snow_golem", "snow_golem", "雪傀儡", 0.7, 1.9),
    ("spider", "spider", "蜘蛛", 1.4, 0.9),
    ("villager", "villager", "村民", 0.6, 1.95),
    ("vindicator", "vindicator", "卫道士", 0.6, 1.95),
    ("wolf", "wolf", "狼", 0.6, 0.85),
    ("zombie", "zombie", "僵尸", 0.6, 1.95),
];

fn item_id(kind: &str) -> String { format!("wither_storm:sickened_{kind}_spawn_egg") }
fn target(pos: [i32; 3], face: [i32; 3]) -> Option<[f64; 3]> {
    if !face.iter().all(|n| (-1..=1).contains(n)) || face.iter().map(|n| n.abs()).sum::<i32>() != 1 {
        return None;
    }
    Some([
        pos[0].checked_add(face[0])? as f64 + 0.5,
        pos[1].checked_add(face[1])? as f64,
        pos[2].checked_add(face[2])? as f64 + 0.5,
    ])
}
fn bounds(at: [f64; 3], width: f64, height: f64) -> [f64; 6] {
    let half = width / 2.0;
    [at[0]-half, at[1], at[2]-half, at[0]+half, at[1]+height, at[2]+half]
}
fn tag_data(name: &str) -> Compound {
    Compound::from([
        ("Tags".into(), Tag::List(vec![Tag::String(super::SICKENED_TAG.into())])),
        ("PersistenceRequired".into(), Tag::Byte(1)),
        ("CustomName".into(), super::text_component(&format!("患病的{name}"))),
    ])
}
#[derive(Clone, Copy)]
struct Egg(usize);
#[mod_api::horizon_part]
impl ItemPart for Egg {
    fn use_on(&self, side: HostSide<'_>, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(h) = side else { return Some(InteractionResult::Consume) };
        let (key, kind, name, width, height) = EGGS[self.0];
        let fail = Some(InteractionResult::Fail);
        if event.stack.item().id(h) != item_id(key) { return fail }
        let Some(p) = h.player(event.player) else { return fail };
        if p.is_spectator(h) != Some(false) || p.entity().is_alive(h) != Some(true) { return fail }
        let Some(level) = p.level(h) else { return fail };
        let Some(at) = target(event.pos, event.face) else { return fail };
        let bb = bounds(at, width, height);
        // Check every occupied block before native collision query, so no chunk is forced open.
        if !bb.iter().all(|x| x.is_finite() && *x > i32::MIN as f64 && *x < i32::MAX as f64) { return fail }
        for x in bb[0].floor() as i32..=bb[3].ceil() as i32-1 {
            for y in bb[1].floor() as i32..=bb[4].ceil() as i32-1 {
                for z in bb[2].floor() as i32..=bb[5].ceil() as i32-1 {
                    if !level.is_loaded(h, [x,y,z]) { return fail }
                }
            }
        }
        if level.has_collisions(h, bb) != Some(false) { return fail }
        let Some(creative) = p.has_infinite_materials(h) else { return fail };
        let place = ItemPlace::Strict(Box::new(ItemPlace::PlayerHand{player:p.uuid(),hand:event.hand}));
        let resource = ItemResource::of(event.stack);
        let ok = h.transaction(|h,tx| {
            if !creative && place.extract(h,tx,&resource,1) != 1 { return Err(()) }
            let id = h.summon(level.dimension_id(), &format!("minecraft:{kind}"), at, tag_data(name)).ok_or(())?;
            let e = h.entity(id).ok_or(())?;
            if !e.tags(h).is_some_and(|t| super::sickened::field(&t)) {
                let _ = e.discard(h);
                return Err(())
            }
            super::sickened::refresh_spawned_environment(h,e);
            Ok::<(),()>(())
        }).is_ok();
        Some(if ok { InteractionResult::SuccessServer } else { InteractionResult::Fail })
    }
}
pub(crate) fn register(r: &mut dyn Registrar) {
    for (i, (key, ..)) in EGGS.iter().enumerate() {
        let id = r.item_key(&item_id(key));
        r.item_part(id, Egg(i));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn all_original_eggs_use_supported_sickened_species() {
        let mut ids = std::collections::HashSet::new();
        for (key, kind, name, width, height) in EGGS {
            assert!(ids.insert(item_id(key)));
            assert!(super::super::logic::sickened_kind(&format!("minecraft:{kind}")));
            assert!(!name.is_empty() && width > 0.0 && height > 0.0);
        }
        assert_eq!(EGGS.len(),18);
        assert!(EGGS.iter().any(|v|v.0=="mushroom_cow" && v.1=="mooshroom"));
        assert!(EGGS.iter().any(|v|v.0=="snow_golem"));
    }
    #[test] fn sickened_spawn_nbt_matches_existing_conversion_path() {
        let nbt=tag_data("雪傀儡");
        assert_eq!(nbt.get(&"Tags".into()),Some(&Tag::List(vec![Tag::String(super::super::SICKENED_TAG.into())])));
        assert_eq!(nbt.get(&"PersistenceRequired".into()),Some(&Tag::Byte(1)));
        assert_eq!(nbt.get(&"CustomName".into()),Some(&super::super::text_component("患病的雪傀儡")));
    }
    #[test] fn faces_and_clearance_reject_invalid_and_overflowing_positions() {
        assert_eq!(target([-1,64,-2],[0,1,0]),Some([-0.5,65.0,-1.5]));
        assert_eq!(target([1,64,2],[-1,0,0]),Some([0.5,64.0,2.5]));
        for face in [[0,0,0],[1,1,0],[2,0,0],[i32::MIN,0,0]] {assert!(target([0,0,0],face).is_none())}
        assert!(target([i32::MAX,0,0],[1,0,0]).is_none());
        assert_eq!(bounds([0.5,64.0,0.5],1.0,2.0),[0.0,64.0,0.0,1.0,66.0,1.0]);
    }
}
