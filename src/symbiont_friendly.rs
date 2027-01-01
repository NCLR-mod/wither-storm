//! CWSM 3.5 issue #2015: another symbiont's arrows and attacks must not
//! injure a symbiont, including during its vulnerable phase.
//! Use the actual native hit owner/target, never a cached network-ID faction.
use mod_api::*;
use super::SYMBIONT_TYPE;

fn encode(uuid:&u128)->Result<Compound,AttachmentError>{
    if *uuid==0{return Err(AttachmentError::Encode)}
    Ok(Compound::from([("uuid".into(),Tag::String(format!("{uuid:032x}").as_str().into()))]))
}
fn decode(tag:&Compound)->Result<u128,AttachmentError>{
    match tag.get(&"uuid".into()){
        Some(Tag::String(s))=>u128::from_str_radix(&s.to_string_lossy(),16).ok().filter(|u|*u!=0).ok_or(AttachmentError::Decode),
        _=>Err(AttachmentError::Decode),
    }
}
static OWNER:AttachmentType<u128>=AttachmentType{
    namespace:"wither_storm",name:"symbiont_attack_owner_v1",default:||0,
    codec:Some(AttachmentCodec{encode,decode}),copy_on_death:false,sync:false,
};
pub(crate) fn mark(h:&mut dyn ServerHost,e:EntityRef){
    if !e.kind(h).is_some_and(|k|k.id(h)==SYMBIONT_TYPE){return}
    let Some(uuid)=e.known_uuid(h).filter(|u|*u!=0)else{return};
    super::symbiont_arena::observe(e.id(),uuid);
    let holder=Holder::Entity(e.id());
    if OWNER.get_existing(h,holder).ok().flatten()!=Some(uuid){let _=OWNER.set(h,holder,uuid);}
}
pub(crate) fn blocks_damage(h:&mut dyn LevelRandomHost,kind:&str,causing:i32,damage:&str)->bool{
    if kind!=SYMBIONT_TYPE||causing<=0||matches!(damage,"minecraft:out_of_world"|"minecraft:generic_kill"){return false}
    // DamageLevel's read-only holder is the actual borrowed causing entity.
    // Missing/removed/reused holders fail closed, no stale numeric-ID inference.
    OWNER.get_existing(h,Holder::Entity(causing as u32)).ok().flatten().is_some_and(|u|u!=0)
}
pub(crate) fn needs_impacts(active:usize)->bool{active>=2}
fn eligible_impact(cancelled:bool,kind:&str,target_kind:&str,owner:u32,target:Option<u32>)->bool{
    !cancelled&&owner!=0&&target.is_some_and(|id|id!=0)&&target_kind==SYMBIONT_TYPE&&
      matches!(kind,"minecraft:arrow"|"minecraft:small_fireball"|"minecraft:wither_skull"|"minecraft:shulker_bullet")
}
pub(crate) fn blocks_impact(h:&mut dyn ServerHost,event:&ProjectileImpactEvent<'_>)->bool{
    if !eligible_impact(event.cancelled,event.kind,event.entity_kind,event.owner,event.entity){return false}
    let Some(owner)=h.entity(event.owner)else{return false};
    if !owner.kind(h).is_some_and(|k|k.id(h)==SYMBIONT_TYPE)||owner.known_uuid(h).is_none()||
       !owner.level(h).is_some_and(|l|l.dimension_id()==event.dimension){return false}
    // The event may be lending one projectile; its owner is the native
    // current owner (not the historical shooter tag). If visible through the
    // host, verify that current owner again, respecting player deflections.
    if let Some(e)=h.entity(event.projectile){
        if !e.kind(h).is_some_and(|k|k.id(h)==event.kind)||
           h.projectile(e).and_then(|p|p.owner(h))!=Some(owner){return false}
    }
    if let Some(target)=event.entity.and_then(|id|h.entity(id)){
        if !target.kind(h).is_some_and(|k|k.id(h)==SYMBIONT_TYPE)||
           !target.level(h).is_some_and(|l|l.dimension_id()==event.dimension){return false}
    }
    true
}

#[cfg(test)]
mod tests{
    use super::*;
    use std::collections::HashMap;
    #[derive(Default)]struct Scoped{maps:HashMap<u32,Attachments>}
    impl AttachmentHost for Scoped{
      fn attachments(&mut self,holder:Holder,_:AttachmentAccess)->Result<&mut Attachments,AttachmentError>{
       match holder{Holder::Entity(id)=>self.maps.get_mut(&id).ok_or(AttachmentError::MissingHolder),_=>Err(AttachmentError::MissingHolder)}
      }
    }
    impl LevelHost for Scoped{}
    impl LevelRandomHost for Scoped{fn attachments(&mut self)->&mut dyn AttachmentStore{self}}
    #[test]fn only_native_causing_holder_with_permit_blocks_friendly_damage(){
      let mut h=Scoped::default();h.maps.insert(7,Attachments::default());h.maps.insert(8,Attachments::default());
      assert!(!blocks_damage(&mut h,SYMBIONT_TYPE,7,"minecraft:arrow"));
      OWNER.set(&mut h,Holder::Entity(7),77).unwrap();
      for damage in ["minecraft:arrow","minecraft:mob_attack","minecraft:indirect_magic","minecraft:explosion","minecraft:wither_skull"]{
       assert!(blocks_damage(&mut h,SYMBIONT_TYPE,7,damage));assert!(!blocks_damage(&mut h,"minecraft:player",7,damage));
       assert!(!blocks_damage(&mut h,SYMBIONT_TYPE,8,damage));assert!(!blocks_damage(&mut h,SYMBIONT_TYPE,0,damage));
      }
      for damage in ["minecraft:out_of_world","minecraft:generic_kill"]{assert!(!blocks_damage(&mut h,SYMBIONT_TYPE,7,damage))}
      h.maps.insert(7,Attachments::default());assert!(!blocks_damage(&mut h,SYMBIONT_TYPE,7,"minecraft:arrow"));
      assert!(encode(&0).is_err());assert_eq!(decode(&encode(&77).unwrap()),Ok(77));assert!(decode(&Compound::new()).is_err());
    }

    // Match HitLevel: source holder is read-only while native damage is lent;
    // only level attachments may be written. Decode must not write back.
    struct Lent{source:Attachments,source_id:u32,level:Attachments}
    impl AttachmentHost for Lent{
      fn attachments(&mut self,holder:Holder,_:AttachmentAccess)->Result<&mut Attachments,AttachmentError>{
       if holder==Holder::Level{Ok(&mut self.level)}else{Err(AttachmentError::MissingHolder)}
      }
      fn read_only_attachments(&self,holder:Holder)->Option<&Attachments>{
       (holder==Holder::Entity(self.source_id)).then_some(&self.source)
      }
    }
    impl LevelHost for Lent{}
    impl LevelRandomHost for Lent{fn attachments(&mut self)->&mut dyn AttachmentStore{self}}
    #[test]fn actual_lent_causing_holder_is_read_only_and_survives_saved_decode(){
      let mut raw=Attachments::default();
      OWNER.set(&mut raw,Holder::Entity(77),0x1234).unwrap();
      let saved=raw.to_nbt();
      let mut h=Lent{source:Attachments::from_nbt(saved.clone()),source_id:77,level:Attachments::default()};
      assert!(blocks_damage(&mut h,SYMBIONT_TYPE,77,"minecraft:indirect_magic"));
      assert!(blocks_damage(&mut h,SYMBIONT_TYPE,77,"minecraft:arrow"));
      assert!(!blocks_damage(&mut h,SYMBIONT_TYPE,78,"minecraft:arrow"));
      assert_eq!(h.source.to_nbt(),saved);
      h.source=Attachments::default();
      assert!(!blocks_damage(&mut h,SYMBIONT_TYPE,77,"minecraft:arrow"));
    }
    #[test]fn only_actual_friendly_entity_impacts_are_candidates(){
      for kind in ["minecraft:arrow","minecraft:small_fireball","minecraft:wither_skull","minecraft:shulker_bullet"]{
       assert!(eligible_impact(false,kind,SYMBIONT_TYPE,7,Some(8)));
       assert!(!eligible_impact(true,kind,SYMBIONT_TYPE,7,Some(8)));
       assert!(!eligible_impact(false,kind,"minecraft:player",7,Some(8)));
       assert!(!eligible_impact(false,kind,SYMBIONT_TYPE,0,Some(8)));
       assert!(!eligible_impact(false,kind,SYMBIONT_TYPE,7,None));
      }
      assert!(!eligible_impact(false,"minecraft:ender_pearl",SYMBIONT_TYPE,7,Some(8)));
      assert!(!needs_impacts(0));assert!(!needs_impacts(1));assert!(needs_impacts(2));assert!(needs_impacts(3));
    }
}
