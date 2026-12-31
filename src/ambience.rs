//! Sky ambience is only a client visual. The server reports its real root
//! storms, their mass progress and positions independently of entity render
//! tracking; this restores the author's documented phase 5 -> 5.5 transition.
//! No weather/time/light-level writes or changes to model/beam density.
use std::collections::{HashMap,HashSet};
use std::sync::{LazyLock,Mutex};
use mod_api::*;
use super::{STAGE_REQ,STORMS,MAX_STORMS,STAGE_COUNT,FRAGMENT_SYNC,CLIENT_TICK};
use std::sync::atomic::Ordering;

const CHANNEL:&str="wither_storm:ambience_v1";
const UPDATE_PERIOD:u64=10;
const STALE_AFTER:u64=45;
const FULL_DISTANCE:f64=200.;
const CLEAR_DISTANCE:f64=400.;
const MAX_BLEND:f32=0.85;
const ROOT_TYPE:&str="wither_storm:wither_storm";
const MAX_PACKET:usize=768;
static TOKEN:Mutex<Option<ToClient<String>>>=Mutex::new(None);
static SENT_DIMS:LazyLock<Mutex<HashSet<String>>>=LazyLock::new(||Mutex::new(HashSet::new()));
#[derive(Clone,Copy,Debug,PartialEq)]
struct Root{id:u32,uuid:u128,stage:u8,consumed:u64,pos:[f64;3],dying:bool}
#[derive(Clone,Debug,PartialEq)]
struct Snapshot{dim:String,seq:u64,roots:Vec<Root>}
fn lock<T>(m:&Mutex<T>)->std::sync::MutexGuard<'_,T>{m.lock().unwrap_or_else(|e|e.into_inner())}
fn valid_pos(p:[f64;3])->bool{p.iter().all(|v|v.is_finite())&&p[0].abs()<=30_001_000.&&p[2].abs()<=30_001_000.&&p[1].abs()<=100_000.}
fn valid_dim(d:&str)->bool{!d.is_empty()&&d.len()<=128&&Identifier::parse(d).is_ok()}
fn encode(s:&Snapshot)->String{
 use std::fmt::Write;
 let mut text=format!("A1,{},{},{}",s.dim,s.seq,s.roots.len());
 for r in &s.roots{let _=write!(&mut text,",{},{:032x},{},{},{:.3},{:.3},{:.3},{}",r.id,r.uuid,r.stage,r.consumed,r.pos[0],r.pos[1],r.pos[2],u8::from(r.dying));}
 text
}
fn decode(s:&str)->Option<Snapshot>{
 if s.len()>MAX_PACKET{return None}
 let mut f=s.split(',');if f.next()?!="A1"{return None}
 let dim=f.next()?.to_owned();if !valid_dim(&dim){return None}
 let seq=f.next()?.parse::<u64>().ok()?;
 let count=f.next()?.parse::<usize>().ok()?;if count>MAX_STORMS{return None}
 let mut roots=Vec::with_capacity(count);let mut ids=HashSet::new();let mut uuids=HashSet::new();
 for _ in 0..count{
  let id=f.next()?.parse::<u32>().ok()?;let hex=f.next()?;
  if hex.len()!=32||id==0{return None}
  let uuid=u128::from_str_radix(hex,16).ok()?;if uuid==0||!ids.insert(id)||!uuids.insert(uuid){return None}
  let stage=f.next()?.parse::<u8>().ok()?;if stage>=STAGE_COUNT{return None}
  let consumed=f.next()?.parse::<u64>().ok()?;
  let pos=[f.next()?.parse::<f64>().ok()?,f.next()?.parse::<f64>().ok()?,f.next()?.parse::<f64>().ok()?];if !valid_pos(pos){return None}
  let dying=match f.next()?{"0"=>false,"1"=>true,_=>return None};
  roots.push(Root{id,uuid,stage,consumed,pos,dying});
 }
 if f.next().is_some(){return None}
 Some(Snapshot{dim,seq,roots})
}
// Stage 11 is phase 5.0, stage 12 phase 5.5: use actual server mass progress
// in that interval, not a fixed 0.5. Dismantled/recovering still belongs to
// phase 6. A real victory collapse stops the effect and fades it out.
fn phase_progress(stage:u8,consumed:u64)->f32{
 match stage{0..=10=>0.,11=>{
  let lo=STAGE_REQ[11];let hi=STAGE_REQ[12];
  (consumed.saturating_sub(lo)as f64/(hi-lo)as f64).clamp(0.,1.)as f32
 },12..=16=>1.,_=>0.}
}
fn local_strength(stage:u8,consumed:u64,dying:bool,dist:f64)->f32{
 if dying||!dist.is_finite()||dist<0.{return 0.}
 let within=(1.-(dist-FULL_DISTANCE)/(CLEAR_DISTANCE-FULL_DISTANCE)).clamp(0.,1.)as f32;
 MAX_BLEND*phase_progress(stage,consumed)*within
}
fn distance(a:[f64;3],b:[f64;3])->f64{(0..3).map(|i|(a[i]-b[i]).powi(2)).sum::<f64>().sqrt()}
fn strongest(roots:&[Root],camera:[f64;3])->f32{
 if !valid_pos(camera){return 0.}
 roots.iter().map(|r|local_strength(r.stage,r.consumed,r.dying,distance(camera,r.pos))).fold(0.,f32::max)
}
#[derive(Clone,Copy,Debug,Default)]
struct Blend{previous:f32,current:f32}
impl Blend{
 fn step(&mut self,target:f32){
  let t=if target.is_finite(){target.clamp(0.,MAX_BLEND)}else{0.};
  self.previous=self.current;
  let divisor=if t>0.{25.}else{100.};
  self.current+=(t-self.current)/divisor;
  if (t-self.current).abs()<0.001{self.current=t;}
 }
 fn at(self,partial:f32)->f32{
  let p=if partial.is_finite(){partial.clamp(0.,1.)}else{1.};
  (self.previous+(self.current-self.previous)*p).clamp(0.,MAX_BLEND)
 }
}
#[derive(Default)]
struct Local{
 latest:Option<(Snapshot,u64)>,
 dim:String,
 blend:Blend,
}
impl Local{
 fn accept(&mut self,s:Snapshot,now:u64)->bool{
  if self.latest.as_ref().is_some_and(|(old,_)|old.dim==s.dim&&old.seq>=s.seq){return false}
  self.latest=Some((s,now));true
 }
 // Some(0) means authoritative but empty, expired, or from another
 // dimension. Do not fall back to retained ghost entities in that case.
 fn authority(&self,dim:&str,now:u64,camera:[f64;3])->Option<f32>{
  let (s,seen)=self.latest.as_ref()?;
  if s.dim!=dim||now.saturating_sub(*seen)>STALE_AFTER{return Some(0.)}
  Some(strongest(&s.roots,camera))
 }
 fn enter(&mut self,dim:&str){
  if self.dim!=dim{self.dim=dim.to_owned();self.blend=Blend::default();}
 }
}
static LOCAL:LazyLock<Mutex<Local>>=LazyLock::new(||Mutex::new(Local::default()));
pub(crate) fn client_reset(){*lock(&LOCAL)=Local::default();}
pub(crate) fn server_reset(){lock(&SENT_DIMS).clear();}
// The original ring is hundreds of blocks wide: the camera can be inside a
// ring while the root itself is not in the client's entity tracking set.
// Reuse the already authoritative dimension-scoped position snapshot, with
// no new network packets and no fake root entities.
#[derive(Clone,Copy,Debug,PartialEq)]
pub(crate) struct RingRoot{pub id:u32,pub uuid:u128,pub stage:u8,pub pos:[f64;3]}
const RING_FALLBACK_RANGE:f64=1024.;
fn ring_roots_at(local:&Local,dim:&str,now:u64,camera:[f64;3])->Vec<RingRoot>{
 if !valid_pos(camera){return Vec::new()}
 let Some((s,seen))=local.latest.as_ref()else{return Vec::new()};
 if s.dim!=dim||now<*seen||now-*seen>STALE_AFTER{return Vec::new()}
 s.roots.iter().filter(|r| !r.dying&&r.stage<STAGE_COUNT&&super::STAGE_PHASE[r.stage as usize]>=4&&
   distance(r.pos,camera)<=RING_FALLBACK_RANGE)
   .map(|r|RingRoot{id:r.id,uuid:r.uuid,stage:r.stage,pos:r.pos}).collect()
}
pub(crate) fn ring_roots(dim:&str,now:u64,camera:[f64;3])->Vec<RingRoot>{
 ring_roots_at(&lock(&LOCAL),dim,now,camera)
}
/// The amulet reads the authoritative nearest live storm even outside render distance.
pub(crate) fn amulet_root(dim:&str,now:u64,from:[f64;3])->Option<[f64;3]>{
 if !valid_pos(from){return None}let local=lock(&LOCAL);let (s,seen)=local.latest.as_ref()?;
 if s.dim!=dim||now<*seen||now-*seen>STALE_AFTER{return None}
 s.roots.iter().filter(|r|!r.dying).min_by(|a,b|distance(a.pos,from).total_cmp(&distance(b.pos,from))).map(|r|r.pos)
}
pub(crate) fn needs_camera(now:u64)->bool{
 lock(&LOCAL).latest.as_ref().is_some_and(|(s,t)|!s.roots.is_empty()&&now.saturating_sub(*t)<=STALE_AFTER)
}
fn receive(msg:String,ctx:&mut dyn IPayloadContext)->Result<(),String>{
 let Some(s)=decode(&msg)else{return Ok(())};
 let Ok(p)=ctx.player()else{return Ok(())};let Ok(h)=ctx.client_host()else{return Ok(())};
 // Never let a delayed packet from an old dimension tint this one.
 if p.level(h).is_none_or(|l|l.dimension_id()!=s.dim){return Ok(())}
 let now=CLIENT_TICK.load(Ordering::Relaxed);
 lock(&LOCAL).accept(s,now);Ok(())
}
pub(crate) fn register(r:&mut dyn Registrar){
 let token=r.payload_handlers().registrar("1").optional().play_to_client_typed::<String>(PayloadId(CHANNEL.into()),receive);
 *lock(&TOKEN)=Some(token);
}
pub(crate) fn sync(host:&mut dyn ServerHost,now:u64){
 if now%UPDATE_PERIOD!=0{return}
 let Some(token)=lock(&TOKEN).clone()else{return};
 let rows:Vec<_>=lock(&STORMS).iter().map(|(&id,s)|(id,s.dimension.clone(),s.stage,s.consumed,s.dying)).take(MAX_STORMS).collect();
 let mut groups:HashMap<String,Vec<Root>>=HashMap::new();
 for (id,dim,stage,consumed,dying) in rows{
  if !valid_dim(&dim)||stage>=STAGE_COUNT{continue}
  let Some(e)=host.entity(id)else{continue};
  if e.kind(host).is_none_or(|k|k.id(host)!=ROOT_TYPE)||e.level(host).is_none_or(|l|l.dimension_id()!=dim){continue}
  if e.tags(host).is_none_or(|tags|!tags.iter().any(|t|t=="wither_storm")||tags.iter().any(|t|t==super::FRAGMENT_MARK)){continue}
  let (Some(uuid),Some(pos))=(e.uuid(host),e.position(host))else{continue};
  if uuid==0||!valid_pos(pos){continue}
  groups.entry(dim).or_default().push(Root{id,uuid,stage,consumed,pos,dying});
 }
 let active:HashSet<_>=groups.keys().cloned().collect();
 let old={let mut dims=lock(&SENT_DIMS);std::mem::replace(&mut *dims,active)};
 // A root disappears from this dimension: send one explicit empty
 // snapshot, then stay silent. A lost clear also expires on the peer.
 for dim in old{groups.entry(dim).or_default();}
 if groups.is_empty(){return}
 let mut packets=HashMap::new();
 for (dim,mut roots) in groups{
  roots.sort_by_key(|r|r.uuid);
  let text=encode(&Snapshot{dim:dim.clone(),seq:now,roots});
  if text.len()<=MAX_PACKET{packets.insert(dim,text);}
 }
 for player in host.players().server_players(){
  let Some(level)=player.level(host)else{continue};
  if let Some(msg)=packets.get(level.dimension_id()){let _=token.send(host,player,msg);}
 }
}
/// Old peer fallback uses only locally resolved root entities, not fragments
/// or stale ids. New snapshots have exact progress even beyond render range.
pub(crate) fn tick(host:&dyn ClientHost,camera:Option<&Camera>,legacy:&[(u32,u8,u8,u64)],now:u64){
 let Some(camera)=camera else{lock(&LOCAL).blend.step(0.);return};
 if !valid_dim(&camera.dimension)||!valid_pos(camera.position){lock(&LOCAL).blend.step(0.);return}
 let authoritative={
  let mut l=lock(&LOCAL);l.enter(&camera.dimension);
  l.authority(&camera.dimension,now,camera.position)
 };
 let target=if let Some(a)=authoritative{a}else{
  let mut out=0.0f32;
  for &(id,stage,flags,last) in legacy{
   if flags&(2|FRAGMENT_SYNC)!=0||stage>=STAGE_COUNT||now.saturating_sub(last)>100{continue}
   let Some(e)=host.entity(id)else{continue};
   if e.kind(host).is_none_or(|k|k.id(host)!=ROOT_TYPE)||e.level(host).is_none_or(|l|l.dimension_id()!=camera.dimension){continue}
   let Some(pos)=e.position(host).filter(|p|valid_pos(*p))else{continue};
   // Legacy sync has a stage but no consumed count. It can reproduce the
   // endpoint (5.5/full), not invent an intermediate phase 5 progress.
   out=out.max(local_strength(stage,STAGE_REQ[stage as usize],false,distance(camera.position,pos)));
  }
  out
 };
 lock(&LOCAL).blend.step(target);
}
pub(crate) fn blend(partial:f32)->f32{lock(&LOCAL).blend.at(partial)}
// Dark targets are warm ash colours chosen to echo the existing fog palette,
// modulated by the already computed sky/cloud/fog brightness. This keeps
// night/weather/dimension effects (black stays black) unlike an unconditional
// RGB replacement. No claim of identical undocumented original RGB defaults.
pub(crate) const SKY:[f32;3]=[0.24,0.15,0.13];
pub(crate) const CLOUD:[f32;3]=[0.22,0.14,0.13];
pub(crate) const FOG:[f32;3]=[133./255.,69./255.,62./255.];
pub(crate) fn tint(rgb:[f32;3],palette:[f32;3],strength:f32)->[f32;3]{
 if strength<=0.||!strength.is_finite()||rgb.iter().any(|v|!v.is_finite()||!(0.0..=1.0).contains(v)){return rgb}
 let a=strength.clamp(0.,MAX_BLEND);
 let bright=rgb.into_iter().fold(0.,f32::max);
 std::array::from_fn(|i|(rgb[i]+(palette[i]*bright-rgb[i])*a).clamp(0.,1.))
}
pub(crate) fn tint_cloud(color:[f32;4],strength:f32)->[f32;4]{
 let rgb=tint([color[0],color[1],color[2]],CLOUD,strength);
 [rgb[0],rgb[1],rgb[2],color[3]]
}
#[cfg(test)]mod tests{
 use super::*;
 fn root(id:u32,stage:u8,consumed:u64,x:f64)->Root{Root{id,uuid:u128::from(id),stage,consumed,pos:[x,60.,0.],dying:false}}
 #[test]fn real_phase_5_to_5_5_progress_and_fade(){
  let lo=STAGE_REQ[11];let hi=STAGE_REQ[12];let half=(lo+hi)/2;
  assert_eq!(phase_progress(10,hi),0.);assert_eq!(phase_progress(11,lo),0.);assert_eq!(phase_progress(11,half),0.5);
  assert_eq!(phase_progress(11,hi),1.);assert_eq!(phase_progress(12,hi),1.);assert_eq!(phase_progress(16,0),1.);
  assert_eq!(local_strength(12,hi,false,0.),MAX_BLEND);assert_eq!(local_strength(12,hi,false,200.),MAX_BLEND);
  assert!((local_strength(12,hi,false,300.)-MAX_BLEND*0.5).abs()<0.0001);
  assert_eq!(local_strength(12,hi,false,400.),0.);assert_eq!(local_strength(16,hi,true,0.),0.);
  assert_eq!(local_strength(16,hi,false,f64::NAN),0.);
 }
 #[test]fn strongest_local_root_does_not_flicker_or_use_far_root(){
  let a=root(1,16,2_125_000,1000.);let b=root(2,11,(STAGE_REQ[11]+STAGE_REQ[12])/2,10.);
  let camera=[0.,60.,0.];assert!((strongest(&[a,b],camera)-MAX_BLEND/2.).abs()<1e-6);
  assert_eq!(strongest(&[a,b],camera),strongest(&[b,a],camera));
 }
 #[test]fn snapshot_exact_fields_bounds_dimension_and_stale_clear(){
  let s=Snapshot{dim:"minecraft:overworld".into(),seq:20,roots:vec![root(4,11,222222,100.125),root(2,12,273200,-200.)]};
  assert_eq!(decode(&encode(&s)),Some(s.clone()));
  assert!(decode(&encode(&s).replace("222222","NaN")).is_none());
  assert!(decode(&encode(&s).replace("100.125","NaN")).is_none());
  assert!(decode(&encode(&s).replace(",2,00000000000000000000000000000002,",",4,00000000000000000000000000000002,")).is_none());
  assert!(decode("A1,invalid dimension,10,0").is_none());assert!(decode("A1,minecraft:overworld,10,3").is_none());
  let mut l=Local::default();assert!(l.accept(s.clone(),1));assert!(!l.accept(s,2));
  assert!(l.authority("minecraft:overworld",2,[0.,60.,0.]).unwrap()>0.);
  assert_eq!(l.authority("minecraft:the_nether",2,[0.,60.,0.]),Some(0.));
  assert_eq!(l.authority("minecraft:overworld",47,[0.,60.,0.]),Some(0.));
  assert!(l.accept(Snapshot{dim:"minecraft:overworld".into(),seq:21,roots:vec![]},48));
  assert_eq!(l.authority("minecraft:overworld",48,[0.,60.,0.]),Some(0.));
 }
 #[test]fn ring_snapshots_survive_tracking_loss_but_not_stale_clear_or_dimension(){
  let mut l=Local::default();let a=root(4,15,2_125_000,220.);let b=root(7,0,0,20.);
  let s=Snapshot{dim:"minecraft:overworld".into(),seq:20,roots:vec![a,b]};
  assert!(l.accept(s,1));
  let rings=ring_roots_at(&l,"minecraft:overworld",2,[0.,60.,0.]);
  assert_eq!(rings,vec![RingRoot{id:a.id,uuid:a.uuid,stage:a.stage,pos:a.pos}]);
  assert!(ring_roots_at(&l,"minecraft:the_nether",2,[0.,60.,0.]).is_empty());
  assert!(ring_roots_at(&l,"minecraft:overworld",47,[0.,60.,0.]).is_empty());
  assert!(ring_roots_at(&l,"minecraft:overworld",2,[2000.,60.,0.]).is_empty());
  assert!(l.accept(Snapshot{dim:"minecraft:overworld".into(),seq:21,roots:vec![]},5));
  assert!(ring_roots_at(&l,"minecraft:overworld",6,[0.,60.,0.]).is_empty());
  let mut dying=a;dying.dying=true;
  assert!(l.accept(Snapshot{dim:"minecraft:overworld".into(),seq:22,roots:vec![dying]},7));
  assert!(ring_roots_at(&l,"minecraft:overworld",8,[0.,60.,0.]).is_empty());
 }
 #[test]fn dimension_change_immediately_resets_visual_blend(){
  let mut l=Local::default();l.enter("minecraft:overworld");for _ in 0..100{l.blend.step(MAX_BLEND);}assert!(l.blend.current>0.8);
  l.enter("minecraft:the_nether");assert_eq!(l.blend.at(1.),0.);assert_eq!(l.blend.at(0.),0.);
 }
 #[test]fn interpolated_color_preserves_night_and_recovery(){
  let mut b=Blend::default();b.step(MAX_BLEND);assert_eq!(b.at(0.),0.);assert!(b.at(0.5)>0.&&b.at(1.)>b.at(0.5));
  for _ in 0..400{b.step(MAX_BLEND);}assert_eq!(b.current,MAX_BLEND);
  let before=b.current;b.step(0.);assert!(b.current<before&&b.current>0.);
  for _ in 0..1000{b.step(0.);}assert_eq!(b.current,0.);
  assert_eq!(tint([0.;3],SKY,MAX_BLEND),[0.;3]);assert_eq!(tint([0.6,0.7,1.],SKY,0.),[0.6,0.7,1.]);
  let s=tint([0.6,0.7,1.],SKY,MAX_BLEND);assert!(s.iter().all(|v|*v>=0.&&*v<=0.6));
  let n=tint([0.01,0.01,0.02],FOG,MAX_BLEND);assert!(n.iter().all(|v|*v<=0.02));
  assert_eq!(tint_cloud([1.,0.9,0.8,0.37],MAX_BLEND)[3],0.37);assert_eq!(tint_cloud([0.5,0.4,0.3,0.],MAX_BLEND)[3],0.);
 }
}
