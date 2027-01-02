//! The CWSM 3.3 Exploring Tweaks changelog documents that the storm cannot
//! be heard underground. Exact cave thresholds are not published: the port
//! uses loaded local sky light and the solid-floor heightmap, not absolute Y.
//! Mix only this client's storm effects, never other players or music.
use mod_api::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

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
pub(crate) fn reset(){UNDERGROUND.store(false,Ordering::Relaxed);*lock(&RUMBLE)=Rumble::default();}
// Camera-only cave rumble. Original description requires underground + nearby
// live storm. Duration/radius/defaults are explicit port adaptations; no
// falling-block mutation, redstone changes or invented audio.
const CONFIG_FILE:&str="wither_storm-client.toml";
const CONFIG_TEXT:&str="# Cave rumble camera effect (port defaults)\ncaveRumbles = true\ncaveRumbleIntensity = 0.35\ncaveRumbleIntervalMin = 30\ncaveRumbleIntervalMax = 90\n# Original visual controls; all existing effects remain enabled by default.\nrenderDebrisCloud = true\nrenderDebrisRings = true\nhideDebrisRingsUntilSplit = false\nblockClusterRendering = true\ncameraShakeEffects = true\n";
#[derive(Clone,Copy,Debug,PartialEq)]struct RumbleRules{enabled:bool,intensity:f32,min:u16,max:u16,visual:VisualRules}
#[derive(Clone,Copy,Debug,PartialEq)]
pub(crate) struct VisualRules{pub(crate) cloud:bool,rings:bool,hide_until_split:bool,pub(crate) clusters:bool,pub(crate) camera_shake:bool}
const DEFAULT_VISUAL:VisualRules=VisualRules{cloud:true,rings:true,hide_until_split:false,clusters:true,camera_shake:true};
impl VisualRules{
 pub(crate) fn rings_enabled(self)->bool{self.rings}
 pub(crate) fn rings_for_phase(self,phase:u8)->bool{self.rings&&phase>=if self.hide_until_split{6}else{4}}
}
pub(crate) fn visual()->VisualRules{lock(&RULES).visual}
const DEFAULT_RULES:RumbleRules=RumbleRules{enabled:true,intensity:0.35,min:30,max:90,visual:DEFAULT_VISUAL};
static RULES:Mutex<RumbleRules>=Mutex::new(DEFAULT_RULES);
fn lock<T>(m:&Mutex<T>)->std::sync::MutexGuard<'_,T>{m.lock().unwrap_or_else(|p|p.into_inner())}
fn parse(text:&str)->Option<RumbleRules>{
 if text.len()>4096{return None}
 let mut r=DEFAULT_RULES;let mut seen=0u16;
 for raw in text.trim_start_matches('\u{feff}').lines(){
  let line=raw.split('#').next()?.trim();if line.is_empty(){continue}
  let(k,v)=line.split_once('=')?;let v=v.trim();
  let bit=match k.trim(){
   "caveRumbles"=>{r.enabled=match v{"true"=>true,"false"=>false,_=>return None};1},
   "caveRumbleIntensity"=>{if !v.bytes().all(|c|c.is_ascii_digit()||matches!(c,b'.'|b'+'|b'-'|b'e'|b'E')){return None}let n=v.parse::<f32>().ok()?;if !(0.0..=1.0).contains(&n){return None}r.intensity=n;2},
   "caveRumbleIntervalMin"|"caveRumbleIntervalMax"=>{let n=v.parse::<u16>().ok()?;if !(5..=1800).contains(&n)||!v.bytes().all(|c|c.is_ascii_digit()){return None}if k.trim()=="caveRumbleIntervalMin"{r.min=n;4}else{r.max=n;8}},
   "renderDebrisCloud"|"renderDebrisRings"|"hideDebrisRingsUntilSplit"|"blockClusterRendering"|"cameraShakeEffects"=>{
    let v=match v{"true"=>true,"false"=>false,_=>return None};
    match k.trim(){
     "renderDebrisCloud"=>{r.visual.cloud=v;16},
     "renderDebrisRings"=>{r.visual.rings=v;32},
     "hideDebrisRingsUntilSplit"=>{r.visual.hide_until_split=v;64},
     "blockClusterRendering"=>{r.visual.clusters=v;128},
     "cameraShakeEffects"=>{r.visual.camera_shake=v;256},
     _=>unreachable!(),
    }
   },
   _=>return None
  };
  if seen&bit!=0{return None}seen|=bit;
 }
 (r.min<=r.max).then_some(r)
}
pub(crate) fn register(event:&mut RegisterConfigsEvent<'_>){event.configs.push(Config::new("wither_storm",ConfigKind::Client,CONFIG_TEXT));}
pub(crate) fn config(c:&ConfigFile,reload:bool){
 if c.mod_id!="wither_storm"||c.kind!=ConfigKind::Client||c.file!=CONFIG_FILE{return}
 let mut rules=lock(&RULES);
 if let Some(r)=parse(&c.text){*rules=r}else if !reload{*rules=DEFAULT_RULES}else{return}
 drop(rules);*lock(&RUMBLE)=Rumble::default();
}
const RUMBLE_DURATION:u64=50;
const NEAR_DISTANCE:f64=200.;
#[derive(Clone,Copy,Debug,Default)]struct Rumble{due:Option<u64>,start:Option<u64>,strength:f32}
static RUMBLE:Mutex<Rumble>=Mutex::new(Rumble{due:None,start:None,strength:0.});
fn interval(r:RumbleRules,seed:u64)->u64{let lo=u64::from(r.min)*20;let hi=u64::from(r.max)*20;lo+super::rnd64(seed)%(hi-lo+1)}
fn proximity(from:[f64;3],storm:[f64;3])->f32{
 let d=(0..3).map(|i|(from[i]-storm[i]).powi(2)).sum::<f64>().sqrt();
 if !d.is_finite()||d>=NEAR_DISTANCE{return 0.}
 (1.-(d/NEAR_DISTANCE).powi(2)) as f32
}
impl Rumble{
 fn update(&mut self,now:u64,near:f32,r:RumbleRules){
  if !r.enabled||!r.visual.camera_shake||r.intensity<=0.||near<=0.||!near.is_finite(){*self=Self::default();return}
  self.strength=near*r.intensity;
  if self.start.is_some_and(|start|now.saturating_sub(start)>=RUMBLE_DURATION){self.start=None}
  match self.due{
   None=>self.due=Some(now.saturating_add(interval(r,now))),
   Some(due) if now>=due=>{self.start=Some(now);self.due=Some(now.saturating_add(interval(r,now)));},
   _=>{}
  }
 }
 fn amplitude(self,now:u64,partial:f32)->f32{
  let Some(start)=self.start else{return 0.};
  let age=now.saturating_sub(start) as f32+partial.clamp(0.,1.);
  if age>=RUMBLE_DURATION as f32{return 0.}
  let t=age/RUMBLE_DURATION as f32;
  (t*std::f32::consts::PI).sin().max(0.)*self.strength
 }
}
pub(crate) fn rumble_tick(host:&dyn ClientHost,now:u64){
 if now%SAMPLE_INTERVAL!=0{return}
 let rules=*lock(&RULES);
 let near=if UNDERGROUND.load(Ordering::Relaxed)&&rules.enabled&&rules.visual.camera_shake&&rules.intensity>0.{
  host.local_player().and_then(|p|{
   let dim=p.level(host)?.dimension_id().to_owned();
   if dim!="minecraft:overworld"{return None}
   let pos=p.entity().eye_position(host)?;
   let root=super::ambience::amulet_root(&dim,now,pos)?;
   Some(proximity(pos,root))
  }).unwrap_or(0.)
 }else{0.};
 lock(&RUMBLE).update(now,near,rules);
}
pub(crate) fn rumble_active()->bool{lock(&RUMBLE).start.is_some()}
pub(crate) fn shake(now:u64,partial:f32,event:&mut CameraShakeEvent<'_>){
 let partial=if partial.is_finite(){partial.clamp(0.,1.)}else{0.};
 let a=lock(&RUMBLE).amplitude(now,partial);
 if a<=0.{return}
 let t=(now%4096) as f32+partial;
 event.shake.yaw+=a*0.55*(t*1.31).sin();
 event.shake.pitch+=a*0.40*(t*1.83).sin();
 event.shake.roll+=a*0.17*(t*0.91).sin();
}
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
 #[test]fn rumble_config_validates_original_ranges_and_legacy_defaults(){
  assert_eq!(parse(CONFIG_TEXT),Some(DEFAULT_RULES));
  let custom=parse("caveRumbles=false\ncaveRumbleIntensity=1\ncaveRumbleIntervalMin=5\ncaveRumbleIntervalMax=1800").unwrap();
  assert_eq!(custom,RumbleRules{enabled:false,intensity:1.,min:5,max:1800,visual:DEFAULT_VISUAL});
  for bad in ["caveRumbleIntensity=NaN","caveRumbleIntensity=1.1","caveRumbleIntervalMin=4","caveRumbleIntervalMax=1801","caveRumbleIntervalMin=100","caveRumbles=false\ncaveRumbles=true","unknown=true"]{assert!(parse(bad).is_none(),"{bad}");}
 }
 #[test]fn original_visual_options_are_independent_and_keep_legacy_defaults(){
  assert_eq!(parse("caveRumbles=false").unwrap().visual,DEFAULT_VISUAL);
  let r=parse("renderDebrisCloud=false\nrenderDebrisRings=true\nhideDebrisRingsUntilSplit=true\nblockClusterRendering=false\ncameraShakeEffects=false").unwrap();
  assert!(!r.visual.cloud&&!r.visual.clusters&&!r.visual.camera_shake&&r.visual.rings_enabled());
  for phase in 0..=7{
   assert_eq!(DEFAULT_VISUAL.rings_for_phase(phase),phase>=4);
   assert_eq!(r.visual.rings_for_phase(phase),phase>=6);
   assert!(!VisualRules{rings:false,..r.visual}.rings_for_phase(phase));
  }
  for k in ["renderDebrisCloud","renderDebrisRings","hideDebrisRingsUntilSplit","blockClusterRendering","cameraShakeEffects"]{
   assert!(parse(&format!("{k}=0")).is_none());assert!(parse(&format!("{k}=true\n{k}=false")).is_none());
  }
  let mut q=Rumble::default();q.update(100,1.,r);assert!(q.due.is_none()&&q.start.is_none());
 }
 #[test]fn rumble_requires_near_storm_and_resets_when_leaving_cave(){
  let r=RumbleRules{enabled:true,intensity:1.,min:5,max:5,visual:DEFAULT_VISUAL};
  let mut q=Rumble::default();q.update(0,1.,r);assert_eq!(q.due,Some(100));
  q.update(95,1.,r);assert!(q.start.is_none());
  q.update(100,1.,r);assert_eq!(q.start,Some(100));assert_eq!(q.amplitude(100,0.),0.);
  assert!((q.amplitude(125,0.)-1.).abs()<0.001);
  assert_eq!(q.amplitude(150,0.),0.);q.update(125,0.,r);assert!(q.due.is_none()&&q.start.is_none());
  q.update(200,1.,r);assert_eq!(q.due,Some(300));
  q.update(300,1.,RumbleRules{enabled:false,..r});assert!(q.start.is_none()&&q.due.is_none());
  assert_eq!(proximity([0.;3],[0.;3]),1.);assert_eq!(proximity([0.;3],[200.,0.,0.]),0.);
  assert_eq!(proximity([0.;3],[f64::NAN,0.,0.]),0.);
 }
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
