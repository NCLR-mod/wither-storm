//! CWSM server-side gameplay toggles, loaded by NCLR's native config lifecycle.
//! Keep current gameplay defaults; never read files or parse text in a mob tick.
use mod_api::*;
use std::sync::atomic::{AtomicU8,Ordering};
const ID:&str="wither_storm";
pub const FILE:&str="wither_storm-server.toml";
const DEFAULT_TEXT:&str="# Wither Storm / NCLR server gameplay settings\n# Restore 50% of an eaten mob's maximum HP after a confirmed kill.\nhealFromChomp = true\n# Preserve wither sickness through player death (original default).\nkeepWitherSicknessOnDeath = true\n";
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Rules{pub heal_from_chomp:bool,pub keep_sickness_on_death:bool}
const DEFAULT:Rules=Rules{heal_from_chomp:true,keep_sickness_on_death:true};
static RULES:AtomicU8=AtomicU8::new(3);
impl Rules{
 fn bits(self)->u8{self.heal_from_chomp as u8 | ((self.keep_sickness_on_death as u8)<<1)}
 fn from_bits(v:u8)->Self{Self{heal_from_chomp:v&1!=0,keep_sickness_on_death:v&2!=0}}
}
pub fn current()->Rules{Rules::from_bits(RULES.load(Ordering::Relaxed))}
fn replace(r:Rules){RULES.store(r.bits(),Ordering::Relaxed)}
fn parse(text:&str)->Option<Rules>{
 // Explicitly support the small flat boolean TOML subset that this mod writes.
 // Reject duplicate, malformed and unknown entries rather than partially applying
 // a file or accidentally matching a value inside someone else's section.
 if text.len()>4096{return None}
 let mut r=DEFAULT;let mut seen=0u8;
 for raw in text.trim_start_matches('\u{feff}').lines(){
  let line=raw.split('#').next()?.trim();if line.is_empty(){continue}
  let (key,value)=line.split_once('=')?;
  let v=match value.trim(){"true"=>true,"false"=>false,_=>return None};
  let bit=match key.trim(){"healFromChomp"=>{r.heal_from_chomp=v;1},"keepWitherSicknessOnDeath"=>{r.keep_sickness_on_death=v;2},_=>return None};
  if seen&bit!=0{return None}seen|=bit;
 }
 Some(r)
}
pub fn register(event:&mut RegisterConfigsEvent<'_>){event.configs.push(Config::new(ID,ConfigKind::Server,DEFAULT_TEXT));}
#[derive(Clone,Copy)]enum Event{Load,Reload,Unload}
fn next(current:Rules,id:&str,kind:ConfigKind,file:&str,text:&str,event:Event)->Rules{
 if id!=ID||kind!=ConfigKind::Server||file!=FILE{return current}
 match event{Event::Load=>parse(text).unwrap_or(DEFAULT),Event::Reload=>parse(text).unwrap_or(current),Event::Unload=>DEFAULT}
}
fn apply(c:&ConfigFile,event:Event){replace(next(current(),&c.mod_id,c.kind,&c.file,&c.text,event));}
pub fn loading(c:&ConfigFile){apply(c,Event::Load);}
pub fn reloading(c:&ConfigFile){apply(c,Event::Reload);}
pub fn unloading(c:&ConfigFile){apply(c,Event::Unload);}
pub fn chomp_health(r:Rules,cur:f32,max:f32,eaten_max:f32)->Option<f32>{
 if !r.heal_from_chomp||!cur.is_finite()||!max.is_finite()||!eaten_max.is_finite()||cur<=0.||max<=0.||eaten_max<=0.{return None}
 Some((cur+eaten_max*0.5).min(max))
}
/// Return the new persistent infection and whether native max health is restored.
/// No artificial immunity is granted on death. The default matches the old port.
pub fn death_sickness(r:Rules,mut s:super::logic::Sickness)->Option<(super::logic::Sickness,bool)>{
 if r.keep_sickness_on_death{
  if !s.active(){return None}
  s.loss=0;s.pulse=0;Some((s,true))
 }else if s.pending(){
  let restore=s.active()||s.loss>0;
  Some((super::logic::Sickness::new(s.base),restore))
 }else{None}
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn config_defaults_and_strict_booleans(){
  assert_eq!(parse(DEFAULT_TEXT),Some(DEFAULT));
  assert_eq!(parse("\u{feff} # test\nhealFromChomp = false # comment\r\nkeepWitherSicknessOnDeath = true"),Some(Rules{heal_from_chomp:false,keep_sickness_on_death:true}));
  assert_eq!(parse("keepWitherSicknessOnDeath=false"),Some(Rules{heal_from_chomp:true,keep_sickness_on_death:false}));
  for bad in ["healFromChomp=true\nhealFromChomp=false","healFromChomp=1","healFromChomp=\"false\"","[other]\nhealFromChomp=false","other=true","healFromChomp=false trailing"]{assert!(parse(bad).is_none(),"{bad}")}
  assert!(parse(&" ".repeat(4097)).is_none());for i in 0..4{assert_eq!(Rules::from_bits(i).bits(),i);}
 }
 #[test]fn scoped_config_lifecycle_preserves_last_good_reload(){
  let off=Rules{heal_from_chomp:false,keep_sickness_on_death:false};
  let both_off="healFromChomp=false\nkeepWitherSicknessOnDeath=false";
  assert_eq!(next(DEFAULT,ID,ConfigKind::Server,FILE,both_off,Event::Load),off);
  assert_eq!(next(off,ID,ConfigKind::Server,FILE,"healFromChomp=broken",Event::Reload),off);
  assert_eq!(next(off,ID,ConfigKind::Server,FILE,DEFAULT_TEXT,Event::Reload),DEFAULT);
  assert_eq!(next(off,ID,ConfigKind::Server,FILE,"bad",Event::Load),DEFAULT);
  assert_eq!(next(off,ID,ConfigKind::Server,FILE,"",Event::Unload),DEFAULT);
  for (id,kind,file) in [("other",ConfigKind::Server,FILE),(ID,ConfigKind::Client,FILE),(ID,ConfigKind::Common,FILE),(ID,ConfigKind::Server,"wither_storm-client.toml")]{
   assert_eq!(next(off,id,kind,file,DEFAULT_TEXT,Event::Load),off);
   assert_eq!(next(off,id,kind,file,DEFAULT_TEXT,Event::Reload),off);
   assert_eq!(next(off,id,kind,file,"",Event::Unload),off);
  }
  let c=Config::new(ID,ConfigKind::Server,DEFAULT_TEXT);assert_eq!((c.mod_id.as_str(),c.kind,c.file.as_str()),(ID,ConfigKind::Server,FILE));assert_eq!(parse(&c.default),Some(DEFAULT));
 }
 #[test]fn original_half_max_health_and_opt_out(){
  assert_eq!(chomp_health(DEFAULT,70.,100.,20.),Some(80.));assert_eq!(chomp_health(DEFAULT,95.,100.,20.),Some(100.));
  assert_eq!(chomp_health(Rules{heal_from_chomp:false,..DEFAULT},70.,100.,20.),None);
  for bad in [f32::NAN,f32::INFINITY,-1.,0.]{assert!(chomp_health(DEFAULT,70.,100.,bad).is_none());}
  assert!(chomp_health(DEFAULT,0.,100.,20.).is_none());
 }
 #[test]fn preserve_or_clear_infection_on_real_death(){
  let mut s=super::super::logic::Sickness::new(20.);s.exposure=600;s.incubation=720;s.loss=8;s.pulse=200;
  let (a,restore)=death_sickness(DEFAULT,s).unwrap();assert!(restore&&a.active());assert_eq!((a.loss,a.pulse,a.base),(0,0,20.));
  let off=Rules{keep_sickness_on_death:false,..DEFAULT};let(b,restore)=death_sickness(off,s).unwrap();assert!(restore&&!b.pending());assert_eq!(b.immunity,0);
  s.incubation=200;s.loss=0;assert!(death_sickness(DEFAULT,s).is_none());let(b,restore)=death_sickness(off,s).unwrap();assert!(!restore&&!b.pending());
  assert!(death_sickness(off,super::super::logic::Sickness::new(20.)).is_none());
 }
}
