//! Original CWSM 3.3: players receive Hero of the Village for defeating
//! the Wither Storm near a village. Source does not give numeric parameters;
//! use native village membership and the vanilla raid radius/effect duration.
use super::*;
const RADIUS:f64=96.;
const DURATION:i32=48_000;
const AMPLIFIER:i32=0;
struct Pending { uuid:u128,dim:String,at:[f64;3],tick:u64,players:Vec<u128> }
static PENDING:LazyLock<Mutex<HashMap<u32,Pending>>>=LazyLock::new(||Mutex::new(HashMap::new()));
fn near(a:[f64;3],b:[f64;3])->bool {
    a.iter().chain(b.iter()).all(|v|v.is_finite()) &&
    a.iter().zip(b).map(|(x,y)|(x-y).powi(2)).sum::<f64>()<=RADIUS*RADIUS
}
fn valid_core(status:Option<logic::VictoryStatus>)->bool {
    status==Some(logic::VictoryStatus::CoreDestroyed)
}
fn matches_post(d:&Pending,tick:u64,kind:&str)->bool{
    d.tick==tick&&kind=="minecraft:out_of_world"
}
fn recipient(host:&dyn ServerHost,p:PlayerRef,dim:&str,at:[f64;3])->Option<u128>{
    let e=p.entity();
    if p.is_spectator(host)!=Some(false) ||
       !host.living(e).and_then(|l|l.health(host)).is_some_and(|hp|hp.is_finite()&&hp>0.) ||
       !e.level(host).is_some_and(|l|l.dimension_id()==dim) ||
       !e.position(host).is_some_and(|pos|near(pos,at)){return None}
    (p.uuid()!=0).then_some(p.uuid())
}
pub fn prepare(host:&mut dyn ServerHost,e:EntityRef,level:LevelRef,pos:[f64;3],ground:Option<i32>,now:u64){
    cancel(e.id());
    let Some(uuid)=e.uuid(host).filter(|u|*u!=0)else{return};
    if !valid_core(victory_status(uuid))||level.dimension_id()!="minecraft:overworld"{return}
    let Some(ground)=ground else{return};
    if !pos.iter().all(|v|v.is_finite()){return}
    let at=[pos[0],f64::from(ground)+1.,pos[2]];
    // No block scans, chunk tickets or guessed structures. Engine uses the occupied
    // village POI sections, including the ordinary one-section neighborhood.
    let block=at.map(|v|v.floor() as i32);
    if !level.is_loaded(host,block)||level.is_village(host,block)!=Ok(true){return}
    let dim=level.dimension_id().to_owned();
    let mut players=Vec::new();
    for p in host.players().server_players(){
        if let Some(u)=recipient(host,p,&dim,at){if !players.contains(&u){players.push(u)}}
    }
    if !players.is_empty(){lock(&PENDING).insert(e.id(),Pending{uuid,dim,at,tick:now,players});}
}
pub fn finish(host:&mut dyn ServerHost,event:&LivingDeathPostEvent<'_>,now:u64){
    let Some(d)=lock(&PENDING).remove(&event.entity)else{return};
    if !matches_post(&d,now,event.damage_type)||victory_status(d.uuid)!=Some(logic::VictoryStatus::Retired){return}
    if let Some(e)=host.entity(event.entity){
        if e.uuid(host)!=Some(d.uuid)||!e.level(host).is_some_and(|l|l.dimension_id()==d.dim){return}
    }
    let Some(key)=host.effect_key("minecraft:hero_of_the_village")else{return};
    let players=host.players().server_players().to_vec();
    for p in players{
        if recipient(host,p,&d.dim,d.at).is_some_and(|u|d.players.contains(&u)){
            if let Some(l)=host.living(p.entity()){
                let _=l.add_effect(host,&ActiveEffect::new(key,DURATION,AMPLIFIER,false,true,true));
            }
        }
    }
}
pub fn cancel(id:u32){lock(&PENDING).remove(&id);}
pub fn prune(now:u64){lock(&PENDING).retain(|_,d|d.tick==now);}
pub fn clear(){lock(&PENDING).clear();}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn original_victory_only_and_native_raid_radius(){
  assert!(valid_core(Some(logic::VictoryStatus::CoreDestroyed)));
  assert!(!valid_core(None));assert!(!valid_core(Some(logic::VictoryStatus::Retired)));
  assert!(near([0.,64.,0.],[96.,64.,0.]));assert!(!near([0.,64.,0.],[96.01,64.,0.]));
  assert!(!near([0.,64.,0.],[0.,160.1,0.]));assert!(!near([f64::NAN,0.,0.],[0.;3]));
  assert_eq!(DURATION,48_000);assert_eq!(AMPLIFIER,0);
 }
 #[test]fn only_same_tick_internal_final_death_post(){
  let p=Pending{uuid:1,dim:"minecraft:overworld".into(),at:[0.;3],tick:8,players:vec![2]};
  assert!(matches_post(&p,8,"minecraft:out_of_world"));assert!(!matches_post(&p,9,"minecraft:out_of_world"));
  assert!(!matches_post(&p,8,"minecraft:generic_kill"));assert!(!matches_post(&p,8,"minecraft:player_attack"));
 }
}
