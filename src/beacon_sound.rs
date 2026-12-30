//! Connect existing shipped Withered Beacon sound events to the authoritative
//! active beacon/unique support link state. The public 2.2 changelog describes
//! active roots and connected supports, but does not specify sound cadence.
//! The 240-tick ambient interval avoids repeating the 5.80s OGG over itself;
//! 9.10s power-up clips also get at least one full interval before ambient.
use super::*;
const AMBIENT_INTERVAL:u64=240;
type Key=(String,[i32;3]);
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Kind { Root(u8), Support{root:[i32;3],color:u8} }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Cue { Activate, Deactivate, Ambient, PowerUp }
impl Cue {
 fn sound(self)->&'static str { match self {
  Self::Activate=>"wither_storm:withered_beacon_activate",
  Self::Deactivate=>"wither_storm:withered_beacon_deactivate",
  Self::Ambient=>"wither_storm:withered_beacon_ambient",
  Self::PowerUp=>"wither_storm:withered_beacon_power_up",
 }}
}
#[derive(Clone,Copy)]
struct State{node:BeaconNode,kind:Kind,next_ambient:u64}
static ACTIVE:LazyLock<Mutex<HashMap<Key,State>>>=LazyLock::new(||Mutex::new(HashMap::new()));
pub(crate) fn reset(){lock(&ACTIVE).clear();}
fn step(old:Option<(Kind,u64)>,kind:Kind,now:u64)->(Option<Cue>,u64){
 let Some((prior,next))=old else{
  return (Some(match kind{Kind::Root(_)=>Cue::Activate,Kind::Support{..}=>Cue::PowerUp}),now.saturating_add(AMBIENT_INTERVAL))
 };
 let powered=match (prior,kind){
  (Kind::Root(a),Kind::Root(b))=>b>a,
  (a,b)=>a!=b,
 };
 if powered{return (Some(Cue::PowerUp),now.saturating_add(AMBIENT_INTERVAL))}
 if matches!(kind,Kind::Root(_))&&now>=next{return (Some(Cue::Ambient),now.saturating_add(AMBIENT_INTERVAL))}
 (None,next)
}
fn observed_foundation(h:&dyn ServerHost,n:BeaconNode,r:i32)->bool{
 // A chunk boundary must not look like a real block removal. Four corners
 // cover every intersected chunk for a foundation width <=9 blocks.
 [-r,r].into_iter().all(|dx|[-r,r].into_iter().all(|dz|
  n.pos[0].checked_add(dx).zip(n.pos[2].checked_add(dz)).is_some_and(|(x,z)|
   n.level.is_loaded(h,[x,n.pos[1],z]))))
}
fn audible_loss(h:&dyn ServerHost,s:State,current:&HashMap<Key,(BeaconNode,Kind)>)->bool{
 let n=s.node;
 // No deactivation noise for a normal unload or observation expiry.
 match s.kind{
  Kind::Root(t)=>observed_foundation(h,n,i32::from(t))&&actual_beacon_layer(h,n).is_none(),
  Kind::Support{root,..}=>{
   let root_node=BeaconNode{pos:root,support:false,..n};
   if !observed_foundation(h,n,1)||!observed_foundation(h,root_node,1){return false}
   if actual_beacon_layer(h,n).is_none()||actual_beacon_layer(h,root_node).is_none(){return true}
   // Still valid supports can lose to another verified nearer color winner.
   current.values().any(|(m,k)|m.level==n.level&&matches!(k,Kind::Support{root:r,color:c}
    if *r==root&&matches!(s.kind,Kind::Support{color:oc,..} if oc==*c)))
  }
 }
}
pub(crate) fn sync(h:&mut dyn ServerHost,now:u64,nodes:&[(BeaconNode,u8)],supports:&HashMap<(String,[i32;3],u8),(BeaconNode,BeaconNode,f64)>){
 let mut current:HashMap<Key,(BeaconNode,Kind)>=HashMap::new();
 for &(n,tier) in nodes.iter().filter(|(n,_)|!n.support){
  // Do not invent a new active tier when its own foundation isn't loaded.
  if observed_foundation(h,n,i32::from(tier)){
   current.insert((n.level.dimension_id().to_owned(),n.pos),(n,Kind::Root(tier)));
  }
 }
 for ((dim,root,color),&(n,_,_)) in supports{
  if current.contains_key(&(dim.clone(),*root))&&observed_foundation(h,n,1){
   current.insert((dim.clone(),n.pos),(n,Kind::Support{root:*root,color:*color}));
  }
 }
 let mut active=lock(&ACTIVE);
 let mut previous=std::mem::take(&mut *active);
 let mut events=Vec::new();
 for (key,&(node,kind)) in &current{
  let old=previous.remove(key).filter(|s|s.node.level==node.level);
  let (cue,next_ambient)=step(old.map(|s|(s.kind,s.next_ambient)),kind,now);
  active.insert(key.clone(),State{node,kind,next_ambient});
  if let Some(c)=cue{events.push((node,c));}
 }
 for (_,s) in previous{if audible_loss(h,s,&current){events.push((s.node,Cue::Deactivate));}}
 drop(active);
 for (node,cue) in events{
  play_block_sound(h,node.level,cue.sound(),beacon_center(node.pos),if cue==Cue::Ambient{0.7}else{1.0},1.0);
 }
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn root_activation_powerup_and_ambient_are_not_retriggered(){
  let (a,next)=step(None,Kind::Root(1),80);assert_eq!((a,next),(Some(Cue::Activate),320));
  assert_eq!(step(Some((Kind::Root(1),next)),Kind::Root(1),160),(None,320));
  let (c,next)=step(Some((Kind::Root(1),next)),Kind::Root(2),240);
  assert_eq!((c,next),(Some(Cue::PowerUp),480));
  assert_eq!(step(Some((Kind::Root(2),next)),Kind::Root(1),320),(None,480));
  assert_eq!(step(Some((Kind::Root(1),next)),Kind::Root(1),480),(Some(Cue::Ambient),720));
 }
 #[test]fn support_connection_changes_only_once_and_never_loops_ambient(){
  let a=Kind::Support{root:[0,64,0],color:1};
  let b=Kind::Support{root:[4,64,0],color:1};
  assert_eq!(step(None,a,80),(Some(Cue::PowerUp),320));
  assert_eq!(step(Some((a,320)),a,800),(None,320));
  assert_eq!(step(Some((a,320)),b,880),(Some(Cue::PowerUp),1120));
  assert_eq!(step(Some((b,1120)),b,960),(None,1120));
  assert_eq!(Cue::Deactivate.sound(),"wither_storm:withered_beacon_deactivate");
 }
}
