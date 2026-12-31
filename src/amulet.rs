//! Independently implements the author's 3.2 amulet mechanics.
//! https://github.com/nonamecrackers2/crackers-wither-storm-mod/wiki/3.2-Changelog
use super::*;
use std::sync::atomic::Ordering;
const ITEM:&str="wither_storm:amulet";
const TINT:&str="wither_storm:amulet_pulse";
const COLORS:[(&str,u32);4]=[("青",0xFF35E3C7),("红",0xFFF04030),("绿",0xFF49E02C),("白",0xFFE4E4EE)];
#[derive(Clone,Debug,PartialEq,Eq,Default)]
struct Binding{uuid:u128,kind:String}
#[derive(Clone,Debug,PartialEq,Eq,Default)]
struct Settings{selected:usize,typed:bool,locked:bool,slots:[Option<Binding>;4]}
fn bool_tag(d:&Compound,k:&str)->bool{matches!(comp_get(d,k),Some(Tag::Byte(1)|Tag::Int(1)))}
fn string(d:&Compound,k:&str)->Option<String>{match comp_get(d,k)?{Tag::String(s)=>Some(s.to_string_lossy()),_=>None}}
fn decode(d:&Compound)->Settings{
 let mut out=Settings{typed:bool_tag(d,"TrackEntityTypes"),locked:bool_tag(d,"Locked"),..Settings::default()};
 let Some(Tag::Compound(v))=comp_get(d,"NclrAmulet")else{return out};
 if let Some(Tag::Int(i))=comp_get(v,"Selected"){out.selected=(*i).clamp(0,3)as usize;}
 for i in 0..4{if let Some(Tag::Compound(b))=comp_get(v,&format!("Slot{i}")){
  if let (Some(uuid),Some(kind))=(string(b,"Uuid").and_then(|s|u128::from_str_radix(&s,16).ok()),string(b,"Type")){
   if uuid!=0&&kind.len()<=128&&Identifier::parse(&kind).is_ok(){out.slots[i]=Some(Binding{uuid,kind});}
  }
 }}out
}
fn encode(mut d:Compound,s:&Settings)->Compound{
 let mut v=Compound::new();v.insert("Selected".into(),Tag::Int(s.selected as i32));
 for (i,b) in s.slots.iter().enumerate(){if let Some(b)=b{let mut c=Compound::new();c.insert("Uuid".into(),Tag::String(format!("{:032x}",b.uuid).as_str().into()));c.insert("Type".into(),Tag::String(b.kind.as_str().into()));v.insert(format!("Slot{i}").as_str().into(),Tag::Compound(c));}}
 d.insert("NclrAmulet".into(),Tag::Compound(v));d
}
fn change(stack:&mut ItemStack,settings:&Settings)->bool{
 let mut patch=Compound::new();patch.insert("minecraft:custom_data".into(),Tag::Compound(encode(inventory_bomb_data(stack),settings)));stack.apply_components(&patch).is_ok()
}
fn is_amulet(h:&dyn Host,s:&ItemStack)->bool{s.count()>0&&s.item().id(h)==ITEM}
fn distance(a:[f64;3],b:[f64;3])->f64{(0..3).map(|i|(a[i]-b[i]).powi(2)).sum::<f64>().sqrt()}
fn facing(from:[f64;3],yaw:f32,to:[f64;3])->bool{
 let dx=to[0]-from[0];let dz=to[2]-from[2];let len=dx.hypot(dz);if !len.is_finite()||!yaw.is_finite(){return false}if len<0.001{return true}
 let yaw=f64::from(yaw).to_radians();(-yaw.sin()*dx+yaw.cos()*dz)/len>=0.7071067811865476
}
#[derive(Clone)]struct Candidate{uuid:u128,kind:String,pos:[f64;3]}
fn nearest(candidates:&[Candidate],s:&Settings,i:usize,owner:u128,from:[f64;3])->Option<[f64;3]>{
 let b=s.slots[i].as_ref()?;candidates.iter().filter(|c|c.uuid!=owner&&if s.typed{c.kind==b.kind}else{c.uuid==b.uuid})
  .filter_map(|c|{let d=distance(c.pos,from);d.is_finite().then_some((d,c.pos))}).min_by(|a,b|a.0.total_cmp(&b.0)).map(|(_,p)|p)
}
struct Cache{seen:u64,dim:String,owner:u128,candidates:Vec<Candidate>,readings:Vec<(Settings,[Option<[f64;3]>;4])>}
static CACHE:Mutex<Option<Cache>>=Mutex::new(None);
pub fn reset(){*lock(&CACHE)=None;}
fn readings(h:&dyn ClientHost,s:&Settings,now:u64)->Option<([f64;3],f32,[Option<[f64;3]>;5])>{
 let p=h.local_player()?;let e=p.entity();let dim=p.level(h)?;let pos=e.position(h)?;let yaw=e.rotation(h)?[0];let owner=p.uuid();
 let mut points=[None;5];points[4]=ambience::amulet_root(dim.dimension_id(),now,pos);
 // Only query loaded entities when a bound color exists. Cache once per 10
 // client ticks, regardless of how many item render passes request the tint.
 if s.slots.iter().any(Option::is_some){let mut cache=lock(&CACHE);
  if cache.as_ref().is_none_or(|c|c.dim!=dim.dimension_id()||c.owner!=owner||now.saturating_sub(c.seen)>=10){
   let candidates=dim.all_entities(h).unwrap_or_default().into_iter().filter_map(|e|{
    if h.living(e).is_none()||e.is_alive(h)!=Some(true){return None}let uuid=e.known_uuid(h)?;if uuid==owner{return None}
    Some(Candidate{uuid,kind:e.kind(h)?.id(h),pos:e.position(h)?})
   }).take(4096).collect();*cache=Some(Cache{seen:now,dim:dim.dimension_id().into(),owner,candidates,readings:Vec::new()});
  }
  if let Some(c)=cache.as_mut(){ let found=if let Some((_,p))=c.readings.iter().find(|(k,_)|k==s){*p}else{let p=std::array::from_fn(|i|nearest(&c.candidates,s,i,owner,pos));if c.readings.len()>=8{c.readings.remove(0);}c.readings.push((s.clone(),p));p};points[..4].copy_from_slice(&found); }
 }
 Some((pos,yaw,points))
}
fn current_tick()->u64{CLIENT_TICK.load(Ordering::Relaxed)}
fn pulse(pos:[f64;3],yaw:f32,target:Option<[f64;3]>,now:u64)->u32{
 if !target.is_some_and(|t|facing(pos,yaw,t)){return 0xFFFFFFFF}
 let phase=(now%20)as f64*std::f64::consts::TAU/20.;let n=(155.+100.*(phase.cos()*0.5+0.5)).round()as u32;
 0xFF000000|(n<<16)|(n<<8)|n
}
pub fn tint(h:&dyn ClientHost,event:&mut ItemTintSourceEvent<'_>){
 if event.source!=TINT{return}let Some(Tag::Int(i))=event.config.get("color")else{return};if !(0..=4).contains(i){return}
 let now=current_tick();let s=decode(&inventory_bomb_data(event.stack));
 if let Some((pos,yaw,points))=readings(h,&s,now){event.color=pulse(pos,yaw,points[*i as usize],now);}
}
pub fn register_tint(event:&mut RegisterItemTintSourcesEvent<'_>){event.sources.push(TINT.into());}
#[derive(Default)]pub struct Part;
#[mod_api::horizon_part]
impl ItemPart for Part{
 fn use_item(&self,host:HostSide<'_>,event:&mut UseItemEvent<'_>)->Option<InteractionResult>{
  let HostSide::Server(h)=host else{return Some(InteractionResult::Success)};
  let p=h.player(event.player)?;if p.is_spectator(h)!=Some(false){return Some(InteractionResult::Fail)}
  let living=h.living(p.entity())?;let mut stack=living.hand_item(h,event.hand)?;if !is_amulet(h,&stack){return None}
  let mut s=decode(&inventory_bomb_data(&stack));
  if p.entity().is_shift_key_down(h)==Some(true){s.selected=(s.selected+1)%4;if change(&mut stack,&s)&&living.set_hand_item(h,event.hand,Some(stack))==Ok(true){let _=p.action_bar(h,Text::literal(format!("护身符：{}色",COLORS[s.selected].0)));}return Some(InteractionResult::Success)}
  super::track_nearest(HostSide::Server(h),event,"护身符追踪")
 }
 fn tooltip(&self,h:&dyn ClientHost,event:&mut TooltipEvent<'_>){
  let s=decode(&inventory_bomb_data(event.stack));let read=readings(h,&s,current_tick());
  let distance_at=|i:usize|read.as_ref().and_then(|(pos,_,pts)|pts[i].map(|t|format!("{:.0} 格",distance(*pos,t)))).unwrap_or_else(||"未探测到".into());
  event.lines.push((Text::literal(format!("凋灵风暴：{}",distance_at(4))),0xFF258EFF));
  for (i,b) in s.slots.iter().enumerate(){let label=if let Some(b)=b{format!("{}：{} / {}",COLORS[i].0,b.kind,distance_at(i))}else{format!("{}：未绑定",COLORS[i].0)};event.lines.push((Text::literal(if s.selected==i{format!("▸ {label}")}else{label}),COLORS[i].1));}
  if s.typed{event.lines.push((Text::literal("类型追踪：寻找最近的同类型生物"),0xFFAAAAAA));}
  if s.locked{event.lines.push((Text::literal("已锁定"),0xFFAAAAAA));}
  event.lines.push((Text::literal("潜行右键切换颜色，右键生物绑定"),0xFFAAAAAA));
 }
}
pub fn bind(side:HostSide<'_>,event:&mut EntityInteractEvent<'_>)->Option<InteractionResult>{
 let stack=event.stack.as_ref()?;
 match side{
 HostSide::Client(h)=>{if !is_amulet(h,stack){return None}Some(InteractionResult::Success)}
 HostSide::Server(h)=>{
  if !is_amulet(h,stack){return None}let p=h.players().acting_player()?;if p.is_spectator(h)!=Some(false){return Some(InteractionResult::Consume)}
  let target=h.entity(u32::try_from(event.entity).ok()?)?;if h.living(target).is_none()||target.is_alive(h)!=Some(true)||target==p.entity(){return Some(InteractionResult::Consume)}
  let Some(uuid)=target.uuid(h)else{return Some(InteractionResult::Consume)};let Some(kind)=target.kind(h).map(|k|k.id(h))else{return Some(InteractionResult::Consume)};
  let Some(living)=h.living(p.entity())else{return Some(InteractionResult::Consume)};let Some(mut stack)=living.hand_item(h,event.hand)else{return Some(InteractionResult::Consume)};
  if !is_amulet(h,&stack){return Some(InteractionResult::Consume)}let mut s=decode(&inventory_bomb_data(&stack));if s.locked{let _=p.action_bar(h,Text::literal("护身符已锁定"));return Some(InteractionResult::Consume)}
  s.slots[s.selected]=Some(Binding{uuid,kind:kind.clone()});if change(&mut stack,&s)&&living.set_hand_item(h,event.hand,Some(stack))==Ok(true){let _=p.action_bar(h,Text::literal(format!("{}色已绑定：{kind}",COLORS[s.selected].0)));if let (Some(l),Some(pos))=(p.level(h),p.entity().position(h)){play_sound(h,l,"wither_storm:amulet_bind",pos,0.8,1.4);}}
  Some(InteractionResult::Success)
 }
 }
}
#[cfg(test)]mod tests{use super::*;
 #[test]fn four_slots_roundtrip_preserves_upgrade_and_unknown_data(){let mut d=Compound::new();d.insert("TrackEntityTypes".into(),Tag::Byte(1));d.insert("other".into(),Tag::Int(372));let mut s=decode(&d);for i in 0..4{s.slots[i]=Some(Binding{uuid:100+i as u128,kind:"minecraft:pig".into()});}s.selected=3;let result=encode(d,&s);assert_eq!(decode(&result),s);assert!(matches!(comp_get(&result,"other"),Some(Tag::Int(372))));}
 #[test]fn typed_nearest_excludes_holder_and_uuid_mode_tracks_exact(){let c=vec![Candidate{uuid:1,kind:"minecraft:player".into(),pos:[0.,0.,0.]},Candidate{uuid:2,kind:"minecraft:player".into(),pos:[5.,0.,0.]},Candidate{uuid:3,kind:"minecraft:player".into(),pos:[10.,0.,0.]}];let mut s=Settings::default();s.slots[0]=Some(Binding{uuid:3,kind:"minecraft:player".into()});assert_eq!(nearest(&c,&s,0,1,[0.;3]),Some([10.,0.,0.]));s.typed=true;assert_eq!(nearest(&c,&s,0,1,[0.;3]),Some([5.,0.,0.]));assert_eq!(nearest(&c,&s,1,1,[0.;3]),None);}
 #[test]fn blue_faces_correct_direction_and_phase_pulse(){assert!(facing([0.;3],0.,[0.,0.,10.]));assert!(!facing([0.;3],0.,[0.,0.,-10.]));assert!(facing([0.;3],90.,[-20.,0.,0.]));assert_ne!(pulse([0.;3],0.,Some([0.,0.,10.]),10),0xFFFFFFFF);assert_eq!(pulse([0.;3],0.,Some([0.,0.,-10.]),10),0xFFFFFFFF);}
}