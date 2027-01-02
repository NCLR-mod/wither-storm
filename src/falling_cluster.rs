//! Original CWSM 3.5 opt-in convertFallingBlocks, using live native falling
//! entity state, not a guessed terrain sample. This port's clusters are
//! consumed/visual carriers, never replacement terrain or item generators.
use super::*;
const MAX_ATTEMPTS_PER_TICK:u8=4;
#[derive(Default)]
struct Budget{tick:Option<u64>,attempts:u8}
impl Budget{
 fn take(&mut self,now:u64)->bool{
  if self.tick!=Some(now){self.tick=Some(now);self.attempts=0;}
  if self.attempts>=MAX_ATTEMPTS_PER_TICK{return false}
  self.attempts+=1;true
 }
}
static BUDGET:Mutex<Budget>=Mutex::new(Budget{tick:None,attempts:0});
pub(super) fn reset(){*lock(&BUDGET)=Budget::default();}

fn ordinary_name(name:&str)->bool{
 matches!(name,"minecraft:sand"|"minecraft:red_sand"|"minecraft:gravel"
 |"minecraft:white_concrete_powder"|"minecraft:orange_concrete_powder"
 |"minecraft:magenta_concrete_powder"|"minecraft:light_blue_concrete_powder"
 |"minecraft:yellow_concrete_powder"|"minecraft:lime_concrete_powder"
 |"minecraft:pink_concrete_powder"|"minecraft:gray_concrete_powder"
 |"minecraft:light_gray_concrete_powder"|"minecraft:cyan_concrete_powder"
 |"minecraft:purple_concrete_powder"|"minecraft:blue_concrete_powder"
 |"minecraft:brown_concrete_powder"|"minecraft:green_concrete_powder"
 |"minecraft:red_concrete_powder"|"minecraft:black_concrete_powder")
}
fn absent_or_false(n:&Compound,key:&str)->bool{
 matches!(comp_get(n,key),None|Some(Tag::Byte(0)))
}
/// Current engine writes BlockState as a simple string for property-less
/// blocks, or a compound. Refuse unsupported or special falling data rather
/// than silently replace a container, a no-drop block or a damaging anvil.
fn ordinary_falling_state(n:&Compound)->Option<String>{
 // Only fields emitted by the native Base::tag/falling_block_to_nbt
 // writer are accepted; unrecognized raw/mod data is never consumed.
 if n.iter().any(|(k,_)|!matches!(k.to_string_lossy().as_str(),
  "id"|"UUID"|"Pos"|"Motion"|"Rotation"|"OnGround"|"fall_distance"|"FallDistance"|
  "Fire"|"Air"|"Invulnerable"|"PortalCooldown"|"NoGravity"|"CustomNameVisible"|
  "Silent"|"Glowing"|"HasVisualFire"|"Tags"|"BlockState"|"Time"|"DropItem"|
  "HurtEntities"|"CancelDrop"|"FallHurtAmount"|"FallHurtMax")){return None}
 if !matches!(comp_get(n,"Time"),Some(Tag::Int(t)) if *t>0)
  || !matches!(comp_get(n,"DropItem"),Some(Tag::Byte(1))){return None}
 for key in ["OnGround","HurtEntities","CancelDrop","NoGravity","Invulnerable","CustomNameVisible","Silent","Glowing","HasVisualFire"]{
  if !absent_or_false(n,key){return None}
 }
 for key in ["TileEntityData","BlockEntityData","block_entity_data","CustomName","Passengers","Leash","CustomData","SomeUnrecognizedModData"]{
  if comp_get(n,key).is_some(){return None}
 }
 if let Some(tags)=comp_get(n,"Tags"){if !matches!(tags,Tag::List(v) if v.is_empty()){return None}}
 if !matches!(comp_get(n,"PortalCooldown"),None|Some(Tag::Int(0))){return None}
 let name=match comp_get(n,"BlockState")?{
  Tag::String(v)=>v.to_string_lossy(),
  Tag::Compound(c)=>{
   let (name,props)=match(comp_get(c,"Name"),comp_get(c,"id")){
    (Some(Tag::String(v)),None)=>(v,"Properties"),
    (None,Some(Tag::String(v))) =>(v,"properties"),
    _=>return None,
   };
   if c.iter().any(|(k,_)|!matches!(k.to_string_lossy().as_str(),"Name"|"id"|"Properties"|"properties")){return None}
   // All enabled species have no properties. Any non-empty or malformed
   // state map means the source is not a safe ordinary block for this port.
   for key in [props,if props=="Properties"{"properties"}else{"Properties"}] {
    if let Some(v)=comp_get(c,key){if !matches!(v,Tag::Compound(values) if values.is_empty()){return None}}
   }
   name.to_string_lossy()
  },
  _=>return None
 };
 ordinary_name(&name).then_some(name)
}

/// Checked, actual server beam path. A falling entity and its replacement
/// carrier are changed in one engine entity transaction. Failed source removal
/// aborts the real summon; no terrain write, no duplicate item, no guessed mass.
/// No global carrier state/packet is published before the root transaction commits.
pub(super) fn convert(h:&mut dyn ServerHost,l:LevelRef,owner:EntityRef,source:EntityRef,
 pos:[f64;3],head:i8,now:u64)->bool{
 let room={lock(&CLUSTERS).len()<MAX_CLUSTER_DISPLAYS};
 if !room || !server_config::falling_cluster_enabled(server_config::current()) || !matches!(h.transaction_lifecycle(),TransactionLifecycle::None) || !(0..=2).contains(&head)
  || owner.id()==source.id()
  || l.game_rule(h,"minecraft:mob_griefing")!=Ok(Some(GameRuleValue::Bool(true)))
  || !source.kind(h).is_some_and(|k|k.id(h)=="minecraft:falling_block")
  || source.level(h)!=Some(l) || owner.level(h)!=Some(l)
  || source.is_alive(h)!=Some(true) || owner.is_alive(h)!=Some(true){return false}
 let Some(bp)=logic::cluster_probe_cell(pos,l.height(h))else{return false};
 if !l.is_loaded(h,bp)||symbiont_arena::snapshot(h,l).point(pos,0.9)||!lock(&BUDGET).take(now){return false}
 let Some(src_uuid)=source.uuid(h)else{return false};
 let Some(owner_uuid)=owner.uuid(h)else{return false};
 let Some(data)=source.nbt(h)else{return false};
 let Some(name)=ordinary_falling_state(&data)else{return false};
 let mut state_data=Compound::new();state_data.insert("Name".into(),Tag::String(name.as_str().into()));
 let Some(state)=h.block_state_from_nbt(&state_data)else{return false};
 let metadata=h.block_states();
 if metadata.name(state.block()).ok().map(|n|n.to_string()).as_deref()!=Some(name.as_str()){return false}
 let mut props=false;
 if state.visit_properties(&metadata,|_,_|props=true).is_err()||props{return false}
 let Some(shape)=cluster_shape_from_states(h,pos,&[(bp,state)])else{return false};
 let radius=logic::cluster_shape::radius(&shape);
 let mut nbt=Compound::new();
 for k in ["NoAI","NoGravity","Silent","Invulnerable","PersistenceRequired"]{nbt.insert(k.into(),Tag::Byte(1));}
 nbt.insert("Tags".into(),Tag::List(vec![Tag::String("ws_cluster".into()),Tag::String("ws_cluster_visual".into())]));
 let result=h.transaction(|h,_tx|{
  if h.entity(source.id()).and_then(|e|e.uuid(h))!=Some(src_uuid)
   || h.entity(owner.id()).and_then(|e|e.uuid(h))!=Some(owner_uuid){return Err(())}
  let cid=h.summon(l.dimension_id(),FLIGHT_CLUSTER_TYPE,pos,nbt).ok_or(())?;
  let carrier=h.entity(cid).ok_or(())?;
  let carrier_uuid=carrier.uuid(h).ok_or(())?;
  if !carrier.kind(h).is_some_and(|k|k.id(h)==FLIGHT_CLUSTER_TYPE)
    || !carrier.tags(h).is_some_and(|t|t.iter().any(|x|x=="ws_cluster")){return Err(())}
  let wire=logic::cluster_shape::encode(cid,&shape).ok_or(())?;
  // New mod-owned visual carriers do not survive a crash or chunk unload.
  if !carrier.set_saved(h,false){return Err(())}
  let _=carrier.set_render_bounding_box(h,Some([[-radius;3],[radius;3]]));
  // Recheck source after native summon (host callbacks can run).
  if h.entity(source.id()).and_then(|e|e.uuid(h))!=Some(src_uuid)
    || source.level(h)!=Some(l) || source.position(h)!=Some(pos)
    || source.nbt(h).and_then(|n|ordinary_falling_state(&n)).as_deref()!=Some(name.as_str())
    || !source.discard(h){return Err(())}
  Ok::<_,()>((cid,carrier_uuid,wire))
 });
 let Ok((cid,carrier_uuid,wire))=result else{return false};
 // Only after the source really stops resolving may main caller count it.
 if h.entity(source.id()).and_then(|e|e.uuid(h))==Some(src_uuid){
  if let Some(e)=h.entity(cid).filter(|e|e.uuid(h)==Some(carrier_uuid)){let _=e.discard(h);}
  return false
 }
 // Another mod may legitimately remove a carrier in its join hook. That
 // must not make the already-consumed source appear again or count twice.
 if h.entity(cid).is_some_and(|e|e.uuid(h)==Some(carrier_uuid)){
  // Drop the capacity mutex before any host call or register_cluster.
  let room={lock(&CLUSTERS).len()<MAX_CLUSTER_DISPLAYS};
  if room && h.entity(owner.id()).is_some_and(|e|e.uuid(h)==Some(owner_uuid))
    && register_cluster(h,cid,owner.id(),0,head,radius,Some(state)){
   lock(&CLUSTER_SHAPE_WIRES).insert(cid,std::sync::Arc::new(wire.clone()));
   send_cluster_shape(h,l,&wire);
  }else if let Some(e)=h.entity(cid).filter(|e|e.uuid(h)==Some(carrier_uuid)){let _=e.discard(h);}
 }
 true
}

#[cfg(test)]
mod tests{
 use super::*;
 fn ordinary(s:&str)->Compound{
  let mut n=Compound::new();
  n.insert("Time".into(),Tag::Int(3));n.insert("DropItem".into(),Tag::Byte(1));
  n.insert("BlockState".into(),Tag::String(s.into()));n
 }
 #[test]fn state_is_native_not_guessed(){
  for name in ["minecraft:sand","minecraft:red_sand","minecraft:gravel","minecraft:pink_concrete_powder"]{
   let mut n=ordinary(name);assert_eq!(ordinary_falling_state(&n).as_deref(),Some(name));
   let mut state=Compound::new();state.insert("Name".into(),Tag::String(name.into()));
   state.insert("Properties".into(),Tag::Compound(Compound::new()));n.insert("BlockState".into(),Tag::Compound(state));
   assert_eq!(ordinary_falling_state(&n).as_deref(),Some(name));
  }
  for name in ["minecraft:anvil","minecraft:dragon_egg","minecraft:chest","minecraft:stone","minecraft:fake_concrete_powder","other:sand"]{
   assert!(ordinary_falling_state(&ordinary(name)).is_none());
  }
  let mut state=Compound::new();state.insert("Name".into(),Tag::String("minecraft:sand".into()));
  let mut props=Compound::new();props.insert("facing".into(),Tag::String("north".into()));
  state.insert("Properties".into(),Tag::Compound(props));let mut n=ordinary("minecraft:sand");
  n.insert("BlockState".into(),Tag::Compound(state));assert!(ordinary_falling_state(&n).is_none());
 }
 #[test]fn refuse_damaging_protected_custom_and_unstarted_falling_blocks(){
  for key in ["OnGround","HurtEntities","CancelDrop","NoGravity","Invulnerable","CustomNameVisible","Silent","Glowing","HasVisualFire"]{
   let mut n=ordinary("minecraft:sand");n.insert(key.into(),Tag::Byte(1));assert!(ordinary_falling_state(&n).is_none(),"{key}");
  }
  for key in ["TileEntityData","BlockEntityData","block_entity_data","CustomName","Passengers","Leash","CustomData","SomeUnrecognizedModData"]{
   let mut n=ordinary("minecraft:sand");n.insert(key.into(),Tag::Compound(Compound::new()));assert!(ordinary_falling_state(&n).is_none(),"{key}");
  }
  let mut n=ordinary("minecraft:sand");n.insert("DropItem".into(),Tag::Byte(0));assert!(ordinary_falling_state(&n).is_none());
  let mut n=ordinary("minecraft:sand");n.insert("Time".into(),Tag::Int(0));assert!(ordinary_falling_state(&n).is_none());
  let mut n=ordinary("minecraft:sand");n.insert("Tags".into(),Tag::List(vec![Tag::String("claimed".into())]));assert!(ordinary_falling_state(&n).is_none());
  let mut n=ordinary("minecraft:sand");n.insert("Tags".into(),Tag::List(vec![]));assert!(ordinary_falling_state(&n).is_some());
  let mut n=ordinary("minecraft:sand");n.insert("PortalCooldown".into(),Tag::Int(4));assert!(ordinary_falling_state(&n).is_none());
 }
 #[test]fn global_attempt_budget_is_bounded_and_recovers_on_new_tick(){
  let mut b=Budget::default();for _ in 0..MAX_ATTEMPTS_PER_TICK{assert!(b.take(10))}
  for _ in 0..20{assert!(!b.take(10))}
  assert!(b.take(11));assert!(b.take(0));
 }
}
