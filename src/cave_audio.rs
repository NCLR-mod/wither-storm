//! The CWSM 3.3 Exploring Tweaks changelog documents that the storm cannot
//! be heard underground. Exact cave thresholds are not published: the port
//! uses loaded local sky light and the solid-floor heightmap, not absolute Y.
//! Mix only this client's storm effects, never other players or music.
use mod_api::*;
use std::sync::atomic::{AtomicBool, Ordering};

static UNDERGROUND: AtomicBool = AtomicBool::new(false);
const SAMPLE_INTERVAL:u64=5;
const MIN_COVER:i64=8;
const MAX_SKY:i32=3;

fn eye_block(eye:[f64;3])->Option<[i32;3]> {
    if !eye.iter().all(|v|v.is_finite()) || eye[0].abs()>30_000_000. ||
       eye[2].abs()>30_000_000. || eye[1].abs()>100_000. {return None}
    Some(eye.map(|v|v.floor() as i32))
}
fn underground(dim:&str, y:i32, sky:Option<i32>, surface:Option<i32>)->bool {
    dim=="minecraft:overworld" && sky.is_some_and(|v|(0..=MAX_SKY).contains(&v)) &&
        surface.is_some_and(|top|i64::from(top)-i64::from(y)>=MIN_COVER)
}
fn sample(host:&dyn ClientHost)->Option<bool> {
    let p=host.local_player()?;
    let level=p.level(host)?;
    if level.dimension_id()!="minecraft:overworld"{return Some(false)}
    let pos=eye_block(p.entity().eye_position(host)?)?;
    let sky=level.brightness(host,LightLayer::Sky,pos)?;
    if !(0..=MAX_SKY).contains(&sky){return Some(false)}
    // OceanFloor excludes water as cover, unlike a world-surface query.
    // Only one already-loaded column is sampled; no block or chunk scan.
    let top=host.client_surface_heights(&[(pos[0],pos[2])],Heightmap::OceanFloor)
        .ok()?.first().copied().flatten()?;
    Some(underground(level.dimension_id(),pos[1],Some(sky),Some(top)))
}
pub(crate) fn tick(host:&dyn ClientHost, now:u64){
    if now%SAMPLE_INTERVAL!=0{return}
    UNDERGROUND.store(sample(host).unwrap_or(false),Ordering::Relaxed);
}
pub(crate) fn reset(){UNDERGROUND.store(false,Ordering::Relaxed);}
fn storm_effect(id:&str)->bool{
    matches!(id,
      "wither_storm:wither_storm_roar"|"wither_storm:wither_storm_evolves"|
      "wither_storm:wither_storm_close_loop"|"wither_storm:wither_storm_distant_loop"|
      "wither_storm:wither_storm_far_loop"|"wither_storm:wither_storm_ambient"|
      "wither_storm:wither_storm_splits"|"wither_storm:wither_storm_reactivates"|
      "wither_storm:wither_storm_death"|"wither_storm:wither_storm_hurt"|
      "wither_storm:wither_storm_bite"|"wither_storm:wither_storm_tractor_beam"|
      "wither_storm:wither_storm_loop"|"wither_storm:wither_storm_shoot"|
      "wither_storm:wither_storm_thump"|"wither_storm:wither_storm_tremble"|
      "wither_storm:wither_storm_tractor_beam_activate")
}
fn apply(cave:bool,sound:&mut Option<SoundPlay>){
    if !cave{return}
    if let Some(s)=sound.as_mut(){
        if storm_effect(&s.identifier) && matches!(s.source,SoundSource::Hostile|SoundSource::Blocks) {
            // Gain affects both direct and reverb. Keep the sound instance
            // alive so native loop refresh can resume on exiting the cave.
            // Never replace another mod's sound or unmute its gain.
            s.effects.gain=0.;
        }
    }
}
pub(crate) fn play(event:&mut PlaySoundEvent<'_>){
    apply(UNDERGROUND.load(Ordering::Relaxed),event.sound);
}

#[cfg(test)]mod tests{
 use super::*;
 #[test]fn cave_uses_relative_cover_and_real_skylight_not_absolute_height(){
    let dim="minecraft:overworld";
    assert!(underground(dim,99,Some(0),Some(107)));
    assert!(underground(dim,-40,Some(3),Some(-32)));
    assert!(!underground(dim,-40,Some(15),Some(80)));
    assert!(!underground(dim,64,Some(0),Some(71)));
    assert!(!underground(dim,64,None,Some(100)));
    assert!(!underground(dim,64,Some(0),None));
    assert!(!underground("minecraft:the_nether",64,Some(0),Some(128)));
    assert!(!underground("wither_storm:bowels",0,Some(0),Some(100)));
    assert!(!underground(dim,0,Some(-1),Some(100)));
    assert_eq!(eye_block([-0.01,-0.1,0.99]),Some([-1,-1,0]));
    assert_eq!(eye_block([f64::NAN,0.,0.]),None);
 }
 #[test]fn only_actual_storm_effects_and_native_source_are_muted(){
    let mut s=SoundPlay::ui("wither_storm:wither_storm_roar");
    s.source=SoundSource::Hostile;s.effects.gain=0.6;s.effects.room=0.4;
    let original=s.clone();
    let mut v=Some(s);apply(false,&mut v);assert_eq!(v,Some(original.clone()));
    apply(true,&mut v);let mut expected=original.clone();expected.effects.gain=0.;
    assert_eq!(v,Some(expected));assert!(v.as_ref().unwrap().effects.valid());
    // Engine refresh starts from the live original, preserving preexisting gain.
    let mut v=Some(original.clone());apply(false,&mut v);assert_eq!(v,Some(original));
    for id in ["wither_storm:withered_symbiont_ambient","wither_storm:command_block_activates",
               "wither_storm:wither_storm_final_boss_theme","minecraft:entity.wither.hurt",
               "another:wither_storm_roar","wither_storm:wither_storm_roar_fake"]{
        let mut s=SoundPlay::ui(id);s.source=SoundSource::Hostile;
        let mut v=Some(s.clone());apply(true,&mut v);assert_eq!(v,Some(s));
    }
    let s=SoundPlay::ui("wither_storm:wither_storm_roar");
    let mut v=Some(s.clone());apply(true,&mut v);assert_eq!(v,Some(s));
    let mut none=None;apply(true,&mut none);assert!(none.is_none());
 }
}
