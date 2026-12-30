//! Render only authoritative, actually active withered beacons and the same
//! color winners used by the server's effect calculation. No chunk forcing.
use mod_api::*;
use std::{collections::{HashMap,HashSet},sync::{LazyLock,Mutex,atomic::Ordering}};
use super::{BeaconNode,CLIENT_TICK,logic};
const CHANNEL:&str="wither_storm:beacon_visual_v1";
const MAX_NODES:usize=128;
const MAX_PACKET:usize=16_384;
const STALE:u64=120;
const RANGE:f64=2048.;
const ROOT_COLOR:u32=0xff9544d7;
const COLORS:[u32;4]=[0xffd9d9d4,0xffe53c35,0xff25acff,0xff67cf8a];
#[derive(Clone,Debug,PartialEq,Eq)]
struct Support{pos:[i32;3],color:u8}
#[derive(Clone,Debug,PartialEq,Eq)]
struct Root{pos:[i32;3],tier:u8,links:Vec<Support>}
#[derive(Clone,Debug,PartialEq,Eq)]
struct Snapshot{dim:String,seq:u64,roots:Vec<Root>}
static TOKEN:Mutex<Option<ToClient<String>>>=Mutex::new(None);
static SENT:LazyLock<Mutex<HashSet<String>>>=LazyLock::new(||Mutex::new(HashSet::new()));
static LOCAL:Mutex<Option<(Snapshot,u64)>>=Mutex::new(None);
fn lock<T>(m:&Mutex<T>)->std::sync::MutexGuard<'_,T>{m.lock().unwrap_or_else(|e|e.into_inner())}
fn valid_dim(d:&str)->bool{!d.is_empty()&&d.len()<=128&&Identifier::parse(d).is_ok()}
fn valid_pos(p:[i32;3])->bool{p[0].unsigned_abs()<=30_001_000&&p[2].unsigned_abs()<=30_001_000&&p[1].unsigned_abs()<=100_000}
fn encode(s:&Snapshot)->String{
 use std::fmt::Write;
 let mut out=format!("B1,{},{},{}",s.dim,s.seq,s.roots.len());
 for r in &s.roots{
  let [x,y,z]=r.pos;let _=write!(out,",{x},{y},{z},{},{}",r.tier,r.links.len());
  for l in &r.links{let [x,y,z]=l.pos;let _=write!(out,",{},{x},{y},{z}",l.color);}
 }
 out
}
fn next_pos<'a>(f:&mut impl Iterator<Item=&'a str>)->Option<[i32;3]>{
 let p=[f.next()?.parse().ok()?,f.next()?.parse().ok()?,f.next()?.parse().ok()?];valid_pos(p).then_some(p)
}
fn decode(s:&str)->Option<Snapshot>{
 if s.len()>MAX_PACKET{return None}
 let mut f=s.split(',');if f.next()?!="B1"{return None}
 let dim=f.next()?.to_owned();if !valid_dim(&dim){return None}
 let seq=f.next()?.parse::<u64>().ok()?;
 let count=f.next()?.parse::<usize>().ok()?;if count>MAX_NODES{return None}
 let mut roots=Vec::with_capacity(count);let mut used=HashSet::new();
 for _ in 0..count{
  let pos=next_pos(&mut f)?;if !used.insert(pos){return None}
  let tier=f.next()?.parse::<u8>().ok()?;if !(1..=4).contains(&tier){return None}
  let n=f.next()?.parse::<usize>().ok()?;if n>4{return None}
  let mut links=Vec::with_capacity(n);let mut colors=0u8;
  for _ in 0..n{
   let color=f.next()?.parse::<u8>().ok()?;if color>=4||colors&(1<<color)!=0{return None}
   colors|=1<<color;let p=next_pos(&mut f)?;
   if !used.insert(p)||logic::support_connection(pos,p).is_none(){return None}
   links.push(Support{pos:p,color});
  }
  if used.len()>MAX_NODES{return None}
  roots.push(Root{pos,tier,links});
 }
 if f.next().is_some(){return None}
 Some(Snapshot{dim,seq,roots})
}
pub(crate) fn server_reset(){lock(&SENT).clear();}
pub(crate) fn client_reset(){*lock(&LOCAL)=None;}
fn accept(local:&mut Option<(Snapshot,u64)>,s:Snapshot,now:u64)->bool{
 if local.as_ref().is_some_and(|(old,_)|old.dim==s.dim&&old.seq>=s.seq){return false}
 *local=Some((s,now));true
}
fn receive(msg:String,ctx:&mut dyn IPayloadContext)->Result<(),String>{
 let Some(s)=decode(&msg)else{return Ok(())};
 let Ok(p)=ctx.player()else{return Ok(())};
 let Ok(h)=ctx.client_host()else{return Ok(())};
 if p.level(h).is_none_or(|l|l.dimension_id()!=s.dim){return Ok(())}
 accept(&mut lock(&LOCAL),s,CLIENT_TICK.load(Ordering::Relaxed));Ok(())
}
pub(crate) fn register(r:&mut dyn Registrar){
 *lock(&TOKEN)=Some(r.payload_handlers().registrar("1").optional().play_to_client_typed::<String>(PayloadId(CHANNEL.into()),receive));
}
pub(crate) fn sync(host:&mut dyn ServerHost,now:u64,nodes:&[(BeaconNode,u8)],supports:&HashMap<(String,[i32;3],u8),(BeaconNode,BeaconNode,f64)>){
 let Some(token)=lock(&TOKEN).clone()else{return};
 let mut groups:HashMap<String,Vec<Root>>=HashMap::new();
 for &(n,tier) in nodes.iter().filter(|(n,_)|!n.support){
  let dim=n.level.dimension_id().to_owned();
  if !valid_dim(&dim)||!valid_pos(n.pos)||!(1..=4).contains(&tier){continue}
  let links=(0..4).filter_map(|color|{
   let (s,_,_)=supports.get(&(dim.clone(),n.pos,color))?;
   valid_pos(s.pos).then_some(Support{pos:s.pos,color})
  }).collect();
  groups.entry(dim).or_default().push(Root{pos:n.pos,tier,links});
 }
 let active=groups.keys().cloned().collect();
 let old=std::mem::replace(&mut *lock(&SENT),active);
 for dim in old{groups.entry(dim).or_default();}
 if groups.is_empty(){return}
 let mut packets=HashMap::new();
 for (dim,mut roots) in groups{
  roots.sort_by_key(|r|r.pos);
  let msg=encode(&Snapshot{dim:dim.clone(),seq:now,roots});
  if msg.len()<=MAX_PACKET{packets.insert(dim,msg);}
 }
 for p in host.players().server_players(){
  if let Some(level)=p.level(host){
   if let Some(msg)=packets.get(level.dimension_id()){let _=token.send(host,p,msg);}
  }
 }
}
fn active<'a>(local:&'a Option<(Snapshot,u64)>,dim:&str,now:u64)->Option<&'a [Root]>{
 let (s,seen)=local.as_ref()?;
 (s.dim==dim&&now>=*seen&&now-*seen<=STALE).then_some(s.roots.as_slice())
}
fn center(p:[i32;3])->[f64;3]{[p[0] as f64+0.5,p[1] as f64+1.,p[2] as f64+0.5]}
fn horizontal_distance(p:[i32;3],camera:[f64;3])->f64{
 (p[0] as f64+0.5-camera[0]).hypot(p[2] as f64+0.5-camera[2])
}
fn cross(a:[f64;3],b:[f64;3])->[f64;3]{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn link_quads(root:[i32;3],link:&Support)->Vec<WorldQuad>{
 if link.color>=4||logic::support_connection(root,link.pos).is_none(){return Vec::new()}
 let a=center(root);let b=center(link.pos);
 let d=std::array::from_fn::<_,3,_>(|i|b[i]-a[i]);
 let n=d[0].hypot(d[1]).hypot(d[2]);let h=d[0].hypot(d[2]);
 let axis=d.map(|v|v/n);let u=[-d[2]/h,0.,d[0]/h];let v=cross(axis,u);
 let rgb=COLORS[link.color as usize]&0xffffff;
 let mut quads=Vec::with_capacity(8);
 for (radius,alpha) in [(0.09,0xc0000000),(0.19,0x30000000)]{
  let corners=|c:[f64;3]| -> [[f64;3];4]{
   [(1.,1.),(-1.,1.),(-1.,-1.),(1.,-1.)].map(|(i,j)|std::array::from_fn(|k|c[k]+radius*(i*u[k]+j*v[k])))
  };
  let aa=corners(a);let bb=corners(b);
  for i in 0..4{let j=(i+1)%4;quads.push(WorldQuad::new([aa[i],aa[j],bb[j],bb[i]],alpha|rgb,WorldDepth::Tested));}
 }
 quads
}
pub(crate) fn render(host:&dyn ClientHost,view:&WorldRenderView,draw:&mut dyn WorldDrawContext){
 let now=CLIENT_TICK.load(Ordering::Relaxed);
 let Some(camera)=view.camera.iter().all(|v|v.is_finite()).then_some(view.camera)else{return};
 if !lock(&LOCAL).as_ref().is_some_and(|(s,t)|!s.roots.is_empty()&&now>=*t&&now-*t<=STALE){return}
 let Some(cam)=host.camera()else{return};
 let local=lock(&LOCAL);
 let Some(roots)=active(&local,&cam.dimension,now)else{return};
 // Nearest first so a shared render capacity limit doesn't starve local beacons.
 let mut visible:Vec<_>=roots.iter().map(|r|(r,horizontal_distance(r.pos,camera))).filter(|(_,d)|*d<=RANGE).collect();
 visible.sort_by(|a,b|a.1.total_cmp(&b.1).then(a.0.pos.cmp(&b.0.pos)));
 for (r,_) in visible{
  let _=draw.beam(&WorldBeam::new(center(r.pos),2048,ROOT_COLOR,WorldDepth::Tested));
  for l in &r.links{let q=link_quads(r.pos,l);if !q.is_empty(){let _=draw.quads(&q);}}
 }
}
#[cfg(test)]
mod tests{
 use super::*;
 fn sample()->Snapshot{Snapshot{dim:"minecraft:overworld".into(),seq:80,roots:vec![Root{pos:[0,64,0],tier:4,links:vec![Support{color:2,pos:[8,68,4]},Support{color:0,pos:[-2,64,5]}]}]}}
 #[test]fn packet_roundtrip_and_explicit_clear(){
  let s=sample();assert_eq!(decode(&encode(&s)),Some(s.clone()));
  let empty=Snapshot{roots:vec![],seq:160,..s.clone()};
  assert_eq!(decode(&encode(&empty)),Some(empty.clone()));
  let mut local=None;assert!(accept(&mut local,s.clone(),80));assert!(!accept(&mut local,s,81));
  assert!(active(&local,"minecraft:overworld",200).is_some());assert!(active(&local,"minecraft:overworld",201).is_none());
  assert!(active(&local,"minecraft:the_nether",90).is_none());
  assert!(accept(&mut local,empty,160));assert_eq!(active(&local,"minecraft:overworld",161),Some([].as_slice()));
 }
 #[test]fn packet_refuses_malformed_or_impossible_links(){
  let mut s=sample();s.roots[0].links[1].color=2;assert!(decode(&encode(&s)).is_none());
  let mut s=sample();s.roots[0].links[0].pos=[33,64,0];assert!(decode(&encode(&s)).is_none());
  let mut s=sample();s.roots[0].links[0].pos=[0,68,0];assert!(decode(&encode(&s)).is_none());
  let mut s=sample();s.roots[0].tier=0;assert!(decode(&encode(&s)).is_none());
  let mut s=sample();s.roots.push(s.roots[0].clone());assert!(decode(&encode(&s)).is_none());
  assert!(decode("B1,minecraft:overworld,80,129").is_none());
  assert!(decode("B1,minecraft:overworld,80,0,garbage").is_none());
  assert!(decode(&"a".repeat(MAX_PACKET+1)).is_none());
 }
 #[test]fn sloped_link_has_finite_cross_section_and_correct_color(){
  let s=sample();let root=&s.roots[0];let link=&root.links[0];let q=link_quads(root.pos,link);
  assert_eq!(q.len(),8);
  for x in q{
   assert_eq!(x.color&0xffffff,COLORS[2]&0xffffff);assert_eq!(x.depth,WorldDepth::Tested);
   for p in x.corners{assert!(p.iter().all(|x|x.is_finite()));}
   let a=center(root.pos);let b=center(link.pos);let d=std::array::from_fn::<_,3,_>(|i|b[i]-a[i]);
   for (p,origin) in [(x.corners[0],a),(x.corners[1],a),(x.corners[2],b),(x.corners[3],b)]{
    let dot=(0..3).map(|i|(p[i]-origin[i])*d[i]).sum::<f64>();assert!(dot.abs()<1e-9);
   }
  }
 }
}
