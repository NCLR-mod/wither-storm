//! Source CWSM 2.2: using three wither skulls on the withered beacon
//! resummons phase 4.0 after clusters converge on a command block.
//! https://github.com/nonamecrackers2/crackers-wither-storm-mod/wiki/2.2-Changelog
//! https://crackerswitherstormmod.wiki.gg/wiki/Wither_Storm
//! The exact cinematic keyframes are not public. Native block displays are
//! a bounded visual adaptation; no terrain is removed during the ceremony.
//! Hold a stack of 3 until completion (creative may use one). No skulls
//! are escrowed/consumed during the animation: fail/unload/reload is safe.
use super::*;
const SKULL:&str="minecraft:wither_skeleton_skull";
const VISUAL:&str="ws_beacon_ritual_visual";
const DURATION:u64=100;
const MAX_VISUAL:usize=16;
#[derive(Clone,Copy)]struct Visual{e:EntityRef,uuid:u128}
#[derive(Clone,Copy)]struct Flight{visual:Visual,from:[f64;3],born:u64}
struct Ritual{level:LevelRef,be:BlockEntityRef,pos:[i32;3],owner:u128,hand:Hand,start:u64,core:Visual,flights:Vec<Flight>,wave:u8}
static RITUALS:LazyLock<Mutex<HashMap<(String,[i32;3]),Ritual>>>=LazyLock::new(||Mutex::new(HashMap::new()));
fn core_pos(p:[i32;3])->[f64;3]{[p[0]as f64+0.5,p[1]as f64+24.,p[2]as f64+0.5]}
fn spawn_pos(p:[i32;3])->[f64;3]{[p[0]as f64+0.5,p[1]as f64+8.,p[2]as f64+0.5]}
fn display_pos(p:[f64;3])->[f64;3]{p.map(|v|v-0.5)}
fn live(h:&mut dyn ServerHost,v:Visual)->bool{
 h.entity(v.e.id())==Some(v.e)&&v.e.uuid(h)==Some(v.uuid)&&v.e.kind(h).is_some_and(|k|k.id(h)=="minecraft:block_display")
}
fn discard(h:&mut dyn ServerHost,v:Visual){if live(h,v){let _=v.e.discard(h);}}
fn clear_visuals(h:&mut dyn ServerHost,r:&Ritual){discard(h,r.core);for f in &r.flights{discard(h,f.visual);}}
pub fn clear(h:&mut dyn ServerHost){let all=std::mem::take(&mut *lock(&RITUALS));for (_,r) in all{clear_visuals(h,&r);}}
pub fn clean_orphan(h:&mut dyn ServerHost,e:EntityRef,tags:&[String])->bool{
 if !tags.iter().any(|t|t==VISUAL)||!e.kind(h).is_some_and(|k|k.id(h)=="minecraft:block_display"){return false}
 let uuid=e.uuid(h);
 let active=lock(&RITUALS).values().any(|r|r.core.e==e&&Some(r.core.uuid)==uuid||r.flights.iter().any(|f|f.visual.e==e&&Some(f.visual.uuid)==uuid));
 if !active{let _=e.discard(h);}true
}
fn visual(h:&mut dyn ServerHost,l:LevelRef,p:[f64;3],block:&str)->Option<Visual>{
 if h.block_key(block).is_none()||!l.is_loaded(h,p.map(|v|v.floor()as i32)){return None}
 let mut n=Compound::new();let mut state=Compound::new();
 state.insert("Name".into(),Tag::String(block.into()));state.insert("Properties".into(),Tag::Compound(Compound::new()));
 n.insert("block_state".into(),Tag::Compound(state));n.insert("teleport_duration".into(),Tag::Int(2));
 n.insert("Tags".into(),Tag::List(vec![Tag::String(VISUAL.into())]));
 n.insert("brightness".into(),Tag::Compound([("sky".into(),Tag::Int(12)),("block".into(),Tag::Int(12))].into()));
 let id=h.summon(l.dimension_id(),"minecraft:block_display",display_pos(p),n)?;
 let e=h.entity(id)?;let Some(uuid)=e.uuid(h)else{let _=e.discard(h);return None};
 Some(Visual{e,uuid})
}
fn valid_space(h:&dyn ServerHost,l:LevelRef,p:[f64;3])->bool{
 let q=p.map(|v|v.floor()as i32);
 l.is_loaded(h,q)&&l.block(h,q).is_some_and(|k|matches!(k.id(h).as_str(),"minecraft:air"|"minecraft:cave_air"|"minecraft:void_air"))
 &&l.world_border(h).is_some_and(|b|p[0]>=b[0]&&p[2]>=b[1]&&p[0]<b[2]&&p[2]<b[3])
}
fn allowed(h:&dyn ServerHost,l:LevelRef,be:BlockEntityRef,p:[i32;3])->bool{
 h.block_entity(l,p)==Some(be)&&actual_beacon_layer(h,BeaconNode{level:l,pos:p,support:false,seen:0}).is_some()
 &&l.difficulty(h).is_some_and(|v|v!="peaceful"&&v!="minecraft:peaceful")
 &&valid_space(h,l,core_pos(p))&&valid_space(h,l,spawn_pos(p))
}
fn payment(h:&dyn ServerHost,p:PlayerRef,hand:Hand)->Option<(LivingRef,ItemStack,bool)>{
 let l=h.living(p.entity())?;
 let stack=l.hand_item(h,hand)?;let creative=p.is_creative(h)==Some(true);
 (stack.item().id(h)==SKULL&&(creative&&stack.count()>0||!creative&&stack.count()>=3)).then_some((l,stack,creative))
}
fn near(h:&dyn ServerHost,p:PlayerRef,l:LevelRef,pos:[i32;3])->bool{
 p.is_spectator(h)==Some(false)&&p.is_fake(h)==Some(false)&&p.level(h)==Some(l)&&p.entity().is_alive(h)==Some(true)&&
 p.entity().position(h).is_some_and(|v|logic::in_range(v,beacon_center(pos),16.))
}
fn msg(h:&mut dyn ServerHost,p:PlayerRef,s:&str){let _=p.action_bar(h,Text::literal(s));}
pub fn use_skulls(h:&mut dyn ServerHost,e:&mut UseItemOnEvent<'_>)->Option<InteractionResult>{
 if !e.click.stack.is_some_and(|s|s.item().id(h)==SKULL){return None}
 let p=h.player(e.click.player)?;let l=p.level(h)?;let pos=e.click.pos;
 if !near(h,p,l,pos)||payment(h,p,e.click.hand).is_none(){msg(h,p,"需要手持三个凋灵骷髅头颅。");return Some(InteractionResult::SuccessServer)}
 let Some(be)=h.block_entity(l,pos)else{return Some(InteractionResult::Fail)};
 if !allowed(h,l,be,pos){msg(h,p,"需要有效凋灵信标、非和平难度及上方空间。");return Some(InteractionResult::SuccessServer)}
 adopt_storms(h);
 let key=(l.dimension_id().to_string(),pos);
 if lock(&RITUALS).contains_key(&key){msg(h,p,"信标召回仪式正在进行。");return Some(InteractionResult::SuccessServer)}
 if lock(&STORMS).len()+lock(&RITUALS).len()>=MAX_STORMS{msg(h,p,"当前风暴数量已达上限。");return Some(InteractionResult::SuccessServer)}
 let Some(core)=visual(h,l,core_pos(pos),"minecraft:command_block")else{msg(h,p,"无法开始仪式，头颅未消耗。");return Some(InteractionResult::SuccessServer)};
 let start=*lock(&TICK_COUNTER);
 lock(&RITUALS).insert(key,Ritual{level:l,be,pos,owner:p.uuid(),hand:e.click.hand,start,core,flights:vec![],wave:0});
 play_sound(h,l,"wither_storm:command_block_activates",core_pos(pos),4.,0.7);
 msg(h,p,"召回仪式开始，请保持手持三个头颅；成功才消耗。");
 Some(InteractionResult::SuccessServer)
}
fn flight_position(from:[f64;3],to:[f64;3],age:u64)->[f64;3]{
 let t=(age as f64/30.).clamp(0.,1.);let t=t*t*(3.-2.*t);
 std::array::from_fn(|i|from[i]+(to[i]-from[i])*t)
}
fn spawn_storm(h:&mut dyn ServerHost,r:&Ritual,p:PlayerRef)->bool{
 if lock(&STORMS).len()>=MAX_STORMS||!near(h,p,r.level,r.pos)||!allowed(h,r.level,r.be,r.pos){return false}
 let Some((living,before,creative))=payment(h,p,r.hand)else{return false};
 let mut n=Compound::new();
 n.insert("CustomName".into(),text_component("凋零风暴"));
 let grace=format!("{}{}",logic::RESUMMON_GRACE_TAG,logic::RESUMMON_GRACE_TICKS);
 let consumed=format!("ws_c_{}",STAGE_REQ[9]);
 n.insert("Tags".into(),Tag::List(vec![Tag::String("wither_storm".into()),Tag::String("ws_stage_9".into()),Tag::String(consumed.as_str().into()),Tag::String(grace.as_str().into())]));
 for k in ["NoAI","NoGravity","PersistenceRequired","Silent"]{n.insert(k.into(),Tag::Byte(1));}
 n.insert("Invulnerable".into(),Tag::Byte(0));n.insert("Health".into(),Tag::Float(LATE_HEALTH.to_bits()));
 let attr:Compound=[("id".into(),Tag::String("minecraft:max_health".into())),("base".into(),Tag::Double((LATE_HEALTH as f64).to_bits())),("modifiers".into(),Tag::List(vec![]))].into();
 n.insert("Attributes".into(),Tag::List(vec![Tag::Compound(attr)]));
 let Some(id)=h.summon(r.level.dimension_id(),"wither_storm:wither_storm",spawn_pos(r.pos),n)else{return false};
 let Some(e)=h.entity(id)else{return false};
 let Some(storm)=h.living(e)else{let _=e.discard(h);return false};
 if e.level(h)!=Some(r.level)||e.tags(h).is_none_or(|v|!v.iter().any(|t|t==&grace)){
  let _=e.discard(h);return false
 }
 let _=storm.set_attribute_base(h,"minecraft:max_health",LATE_HEALTH as f64);
 let _=storm.set_health(h,LATE_HEALTH);
 if !storm.health(h).is_some_and(|hp|hp.is_finite()&&hp>=LATE_HEALTH-1.){let _=e.discard(h);return false}
 let _=e.set_render_bounding_box(h,Some(logic::storm_render_bounds()));
 if !creative{
  let after=if before.count()==3{None}else{let mut s=before.clone();if s.set_count(before.count()-3).is_err(){let _=e.discard(h);return false}Some(s)};
  if living.hand_item(h,r.hand).as_ref()!=Some(&before)||living.set_hand_item(h,r.hand,after)!=Ok(true){
   let _=e.discard(h);return false
  }
 }
 // Adopt the tagged phase/grace using the normal save-resume path after
 // returning the ritual map; the next server tick has the actual state.
 play_sound(h,r.level,"wither_storm:wither_storm_roar",core_pos(r.pos),5.,0.65);
 msg(h,p,"凋零风暴已召回到4.0阶段，180秒内不会主动攻击玩家。");
 true
}
pub fn tick(h:&mut dyn ServerHost,now:u64){
 let all=std::mem::take(&mut *lock(&RITUALS));if all.is_empty(){return}
 let mut keep=HashMap::new();let mut spawned=false;
 for (k,mut r) in all{
  let p=h.player(r.owner);
  // The beacon identity and player/space are checked every loaded tick.
  // Re-scan the actual pyramid only once a second and again before spawning.
  let active=beacon_block(BeaconNode{level:r.level,pos:r.pos,support:false,seen:now},h)
   &&h.block_entity(r.level,r.pos)==Some(r.be)
   &&(now.saturating_sub(r.start)%20!=0||allowed(h,r.level,r.be,r.pos));
  let valid=active&&p.is_some_and(|p|near(h,p,r.level,r.pos)&&payment(h,p,r.hand).is_some())&&live(h,r.core);
  if !valid||now<r.start{
   clear_visuals(h,&r);if let Some(p)=p{msg(h,p,"召回仪式中断，头颅未消耗。");}continue
  }
  let age=now-r.start;let center=core_pos(r.pos);
  if age>=DURATION{
   // A second completed ceremony in the same tick is checked after the
   // first has been adopted below; keep it pending for the next tick.
   if spawned{keep.insert(k,r);continue}
   clear_visuals(h,&r);
   if let Some(p)=p{
    if spawn_storm(h,&r,p){spawned=true}else{msg(h,p,"召回失败，头颅未消耗。");}
   }continue
  }
  if age>=u64::from(r.wave)*12&&r.wave<6{
   for i in 0..3{
    if r.flights.len()>=MAX_VISUAL{break}
    let a=(f64::from(r.wave)*1.9+i as f64*0.48).rem_euclid(std::f64::consts::TAU);
    let from=[center[0]+a.cos()*10.,center[1]-9.+i as f64*0.7,center[2]+a.sin()*10.];
    let material=["wither_storm:tainted_cobblestone","wither_storm:tainted_dirt","wither_storm:tainted_flesh_block"][i];
    if let Some(v)=visual(h,r.level,from,material){r.flights.push(Flight{visual:v,from,born:now});}
   }
   play_block_sound(h,r.level,"wither_storm:block_cluster_shake",center,2.0,0.8);r.wave+=1;
  }
  r.flights.retain(|f|{
   let elapsed=now.saturating_sub(f.born);
   if !live(h,f.visual){return false}
   if elapsed>=30{discard(h,f.visual);return false}
   let to=flight_position(f.from,center,elapsed);
   if !f.visual.e.teleport_to(h,display_pos(to),None){discard(h,f.visual);return false}
   true
  });
  if age%10==0{send_particles(h,r.level,0,center,[0.65;3],0.1,12);}
  keep.insert(k,r);
 }
 *lock(&RITUALS)=keep;
 if spawned{adopt_storms(h);}
}
#[test]fn ritual_cluster_flight_and_source_grace(){
 let a=[10.,0.,3.];let b=[0.,8.,1.];
 assert_eq!(flight_position(a,b,0),a);assert_eq!(flight_position(a,b,30),b);
 assert_eq!(flight_position(a,b,15),[5.,4.,2.]);
 assert_eq!(super::STAGE_PHASE[9],4);assert_eq!(logic::RESUMMON_GRACE_TICKS,3600);
}
