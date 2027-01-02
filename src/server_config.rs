//! CWSM server-side gameplay toggles, loaded by NCLR's native config lifecycle.
//! Keep current gameplay defaults; never read files or parse text in a mob tick.
use mod_api::*;
use std::sync::Mutex;
const ID:&str="wither_storm";
pub const FILE:&str="wither_storm-server.toml";
const DEFAULT_TEXT:&str="# Wither Storm / NCLR server gameplay settings\n# Restore 50% of an eaten mob's maximum HP after a confirmed kill.\nhealFromChomp = true\n# Preserve wither sickness through player death (original default).\nkeepWitherSicknessOnDeath = true\n# Remove water and lava above Y 63 when the tractor beam reaches them.\ntractorBeamsRemoveFluids = true\n# Carrying a storm amulet overrides ordinary movement targeting.\namuletOverride = true\n# Permit attacking the Wither Storm heads.\ncanAttackHeads = true\n# Convert ordinary falling blocks caught in a real tractor beam to clusters (off by default, as in original 3.5).\nconvertFallingBlocks = false\n# Original CWSM flaming skull initial speed multiplier (0.5 to 8.0).\nflamingSkullSpeedModifier = 1.0\n# Per-head flaming-skull roar interval in seconds (1 to 100; minimum <= maximum).\nminimumRoarInterval = 20\nmaximumRoarInterval = 50\n# Block cluster motion multiplier (0.1 to 10.0).\nblockClusterPullSpeedModifier = 1.0\n# Allow individual ground clusters to spiral counterclockwise (legacy port default off).\ncanClustersSpiralCounterClockwise = false\n# Permit regular storm summoned Symbionts; does not disable required bowels boss.\ncanSummonSymbiont = true\n# Permit new Wither Sickness acquisition. Existing infections are not cured.\nwitherSicknessEnabled = true\n# Enable new beam block-cluster pickup (ground cluster sources unaffected).\ntractorBeamClusterPickUp = true\n# Additional beam cluster speed multiplier (combined motion capped 0.1 to 10).\ntractorBeamClusterSpeedModifier = 1.0\n# Prolonged travel by boat across water can distract the storm.\nboatingForTooLongDistractions = true\n# Continuous boating seconds (30 to 300).\nboatingForTooLongSeconds = 60\n# Base minutes before phase 7 bowels entrance opens after the ultimate target obtains a command block tool (1 to 30).\ntillShouldShowHole = 6\n# Allow automatic phase-seven entrance opening; mandatory final encounter and already-open entrances are preserved.\nshouldShowHole = true\n# Randomize entry into a completed, loaded bowels arena; fixed safe entry fallback.\nrandomBowelsEntrance = true\n# Start a chase after the ultimate target remains stationary.\nshouldChaseWhenTargetStopped = true\n# Count repeated departures from the stationary region.\ntargetRunawayAttempts = true\n# Allow new post-chase and boating distractions.\ntargettingDistractionsEnabled = true\n";
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct Rules{pub heal_from_chomp:bool,pub keep_sickness_on_death:bool,pub tractor_beams_remove_fluids:bool,pub amulet_override:bool,pub can_attack_heads:bool,pub convert_falling_blocks:bool,pub flaming_skull_speed_modifier:f32,pub min_roar_seconds:u8,pub max_roar_seconds:u8,pub block_cluster_pull_speed_modifier:f64,pub can_clusters_spiral_counter_clockwise:bool,pub can_summon_symbiont:bool,pub wither_sickness_enabled:bool,pub tractor_beam_cluster_pick_up:bool,pub tractor_beam_cluster_speed_modifier:f64,pub boating_for_too_long_distractions:bool,pub boating_for_too_long_seconds:u16,pub till_should_show_hole:u8,pub should_show_hole:bool,pub random_bowels_entrance:bool,pub chase_when_stopped:bool,pub runaway_attempts:bool,pub distractions_enabled:bool}
pub(crate) const DEFAULT:Rules=Rules{heal_from_chomp:true,keep_sickness_on_death:true,tractor_beams_remove_fluids:true,amulet_override:true,can_attack_heads:true,convert_falling_blocks:false,flaming_skull_speed_modifier:1.0,min_roar_seconds:20,max_roar_seconds:50,block_cluster_pull_speed_modifier:1.0,can_clusters_spiral_counter_clockwise:false,can_summon_symbiont:true,wither_sickness_enabled:true,tractor_beam_cluster_pick_up:true,tractor_beam_cluster_speed_modifier:1.0,boating_for_too_long_distractions:true,boating_for_too_long_seconds:60,till_should_show_hole:6,should_show_hole:true,random_bowels_entrance:true,chase_when_stopped:true,runaway_attempts:true,distractions_enabled:true};
// Read or replace the complete validated settings as one snapshot. The old
// bit-packed atomic cannot store both full-precision multipliers.
static RULES:Mutex<Rules>=Mutex::new(DEFAULT);
pub fn current()->Rules{*super::lock(&RULES)}
fn replace(r:Rules){*super::lock(&RULES)=r}
pub fn cluster_speed(r:Rules)->f64{
 let n=r.block_cluster_pull_speed_modifier;
 if n.is_finite()&&(0.1..=10.0).contains(&n){n}else{1.0}
}
pub fn beam_cluster_speed(r:Rules,head:bool)->f64{
 let base=cluster_speed(r);if !head{return base}
 let m=r.tractor_beam_cluster_speed_modifier;
 let m=if m.is_finite()&&(0.1..=10.).contains(&m){m}else{1.};
 (base*m).clamp(0.1,10.)
}
pub fn falling_cluster_enabled(r:Rules)->bool{r.tractor_beam_cluster_pick_up&&r.convert_falling_blocks}
pub fn reverse_cluster(r:Rules,carrier_uuid:u128,head:bool)->bool{
 !head&&r.can_clusters_spiral_counter_clockwise&&super::rnd64(carrier_uuid as u64^((carrier_uuid>>64) as u64))&1!=0
}
/// Preserve the legacy 400..999 tick distribution at the default pair.
/// Explicit custom settings select all ticks in the inclusive range.
pub fn roar_interval(r:Rules,seed:u64)->u16{
 let (min,max)=if (1..=100).contains(&r.min_roar_seconds)&&(r.min_roar_seconds..=100).contains(&r.max_roar_seconds){(r.min_roar_seconds,r.max_roar_seconds)}else{(20,50)};
 let lo=u16::from(min)*20;let hi=u16::from(max)*20;
 let width=if (min,max)==(20,50){hi-lo}else{hi-lo+1};
 lo+(seed%u64::from(width)) as u16
}
pub fn initial_roar_cooldowns(r:Rules,seed:u64)->[u16;3]{
 if (r.min_roar_seconds,r.max_roar_seconds)==(20,50){return [260,360,440]}
 std::array::from_fn(|i|roar_interval(r,super::rnd64(seed.wrapping_add(i as u64))))
}
/// Only an active, uninjured head can advance its attack timer.
pub fn advance_roar(r:Rules,cd:&mut u16,eligible:bool,seed:u64)->bool{
 if !eligible{return false}
 *cd=cd.saturating_sub(1);
 if *cd!=0{return false}
 *cd=roar_interval(r,seed);true
}
pub fn flaming_skull_speed(r:Rules,blue:bool)->f64{
 let multiplier=r.flaming_skull_speed_modifier;
 let multiplier=if multiplier.is_finite()&&(0.5..=8.0).contains(&multiplier){multiplier}else{1.0};
 (if blue{0.8}else{0.85})*f64::from(multiplier)
}
fn parse(text:&str)->Option<Rules>{
 // Explicitly support the small flat boolean/numeric TOML subset that this mod writes.
 // Reject duplicate, malformed and unknown entries rather than partially applying
 // a file or accidentally matching a value inside someone else's section.
 if text.len()>4096{return None}
 let mut r=DEFAULT;let mut seen=0u32;
 for raw in text.trim_start_matches('\u{feff}').lines(){
  let line=raw.split('#').next()?.trim();if line.is_empty(){continue}
  let (key,value)=line.split_once('=')?;
  if matches!(key.trim(),"flamingSkullSpeedModifier"|"blockClusterPullSpeedModifier"|"tractorBeamClusterSpeedModifier"){
   let cluster=key.trim()=="blockClusterPullSpeedModifier";let beam=key.trim()=="tractorBeamClusterSpeedModifier";let bit=if beam{16384}else if cluster{512}else{64};
   if seen&bit!=0{return None}
   let raw=value.trim();
   // Reject nonnumeric TOML values, NaN/inf, and out-of-range numbers.
   if raw.is_empty()||!raw.bytes().all(|c|c.is_ascii_digit()||matches!(c,b'.'|b'+'|b'-'|b'e'|b'E')){return None}
   let speed=raw.parse::<f64>().ok()?;
   if beam{if !(0.1..=10.0).contains(&speed){return None}r.tractor_beam_cluster_speed_modifier=speed;}else if cluster{if !(0.1..=10.0).contains(&speed){return None}r.block_cluster_pull_speed_modifier=speed;}else{if !(0.5..=8.0).contains(&speed){return None}r.flaming_skull_speed_modifier=speed as f32;}
   seen|=bit;continue
  }
  if matches!(key.trim(),"minimumRoarInterval"|"maximumRoarInterval"){
   let min=key.trim()=="minimumRoarInterval";let bit=if min{128}else{256};
   if seen&bit!=0{return None}
   let raw=value.trim();if raw.is_empty()||!raw.bytes().all(|c|c.is_ascii_digit()){return None}
   let seconds=raw.parse::<u8>().ok()?;if !(1..=100).contains(&seconds){return None}
   if min{r.min_roar_seconds=seconds}else{r.max_roar_seconds=seconds}
   seen|=bit;continue
  }
  if key.trim()=="boatingForTooLongSeconds"{
   let bit=65536;if seen&bit!=0{return None}
   let raw=value.trim();if raw.is_empty()||!raw.bytes().all(|c|c.is_ascii_digit()){return None}
   let seconds=raw.parse::<u16>().ok()?;if !(30..=300).contains(&seconds){return None}
   r.boating_for_too_long_seconds=seconds;seen|=bit;continue
  }
  if key.trim()=="tillShouldShowHole"{
   let bit=131072;if seen&bit!=0{return None}
   let raw=value.trim();if raw.is_empty()||!raw.bytes().all(|c|c.is_ascii_digit()){return None}
   let minutes=raw.parse::<u8>().ok()?;if !(1..=30).contains(&minutes){return None}
   r.till_should_show_hole=minutes;seen|=bit;continue
  }
  let v=match value.trim(){"true"=>true,"false"=>false,_=>return None};
  let bit=match key.trim(){"healFromChomp"=>{r.heal_from_chomp=v;1},"keepWitherSicknessOnDeath"=>{r.keep_sickness_on_death=v;2},"tractorBeamsRemoveFluids"=>{r.tractor_beams_remove_fluids=v;4},"amuletOverride"=>{r.amulet_override=v;8},"canAttackHeads"=>{r.can_attack_heads=v;16},"convertFallingBlocks"=>{r.convert_falling_blocks=v;32},"canClustersSpiralCounterClockwise"=>{r.can_clusters_spiral_counter_clockwise=v;1024},"canSummonSymbiont"=>{r.can_summon_symbiont=v;2048},"witherSicknessEnabled"=>{r.wither_sickness_enabled=v;4096},"tractorBeamClusterPickUp"=>{r.tractor_beam_cluster_pick_up=v;8192},"boatingForTooLongDistractions"=>{r.boating_for_too_long_distractions=v;32768},"shouldShowHole"=>{r.should_show_hole=v;262144},"randomBowelsEntrance"=>{r.random_bowels_entrance=v;524288},"shouldChaseWhenTargetStopped"=>{r.chase_when_stopped=v;1048576},"targetRunawayAttempts"=>{r.runaway_attempts=v;2097152},"targettingDistractionsEnabled"=>{r.distractions_enabled=v;4194304},_=>return None};
  if seen&bit!=0{return None}seen|=bit;
 }
 (r.min_roar_seconds<=r.max_roar_seconds).then_some(r)
}
pub fn register(event:&mut RegisterConfigsEvent<'_>){event.configs.push(Config::new(ID,ConfigKind::Server,DEFAULT_TEXT));}
#[derive(Clone,Copy)]enum Event{Load,Reload,Unload}
fn next(current:Rules,id:&str,kind:ConfigKind,file:&str,text:&str,event:Event)->Rules{
 if id!=ID||kind!=ConfigKind::Server||file!=FILE{return current}
 match event{Event::Load=>parse(text).unwrap_or(DEFAULT),Event::Reload=>parse(text).unwrap_or(current),Event::Unload=>DEFAULT}
}
fn apply(c:&ConfigFile,event:Event){
 if c.mod_id!=ID||c.kind!=ConfigKind::Server||c.file!=FILE{return}
 let before=current();let rules=next(before,&c.mod_id,c.kind,&c.file,&c.text,event);
 replace(rules);
 // A configuration lifecycle boundary invalidates continuous travel observations, not a saved distraction.
 for storm in super::lock(&super::STORMS).values_mut(){storm.chase.reset_boating();storm.chase.reset_rule_observations(before,rules);}
 if !rules.tractor_beam_cluster_pick_up||matches!(event,Event::Unload|Event::Load){super::cancel_beam_cluster_jobs();}
 if !rules.wither_sickness_enabled||matches!(event,Event::Unload|Event::Load){
  super::tractor_sickness::reset();
  super::sickened::invalidate_pending_acquisition();
 }
 if !rules.can_summon_symbiont||matches!(event,Event::Unload|Event::Load){super::cancel_symbiont_summon_schedule();}
 // Discard unfinished old rays immediately, including off/on reloads between ticks.
 if !rules.tractor_beams_remove_fluids||matches!(event,Event::Unload|Event::Load){
  super::cancel_fluid_jobs();
 }
}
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
  assert_eq!(parse("\u{feff} # test\nhealFromChomp = false # comment\r\nkeepWitherSicknessOnDeath = true"),Some(Rules{heal_from_chomp:false,keep_sickness_on_death:true,..DEFAULT}));
  assert_eq!(parse("keepWitherSicknessOnDeath=false"),Some(Rules{heal_from_chomp:true,keep_sickness_on_death:false,..DEFAULT}));
  for bad in ["healFromChomp=true\nhealFromChomp=false","healFromChomp=1","healFromChomp=\"false\"","[other]\nhealFromChomp=false","other=true","healFromChomp=false trailing"]{assert!(parse(bad).is_none(),"{bad}")}
  assert!(parse(&" ".repeat(4097)).is_none());
 }
 #[test]fn scoped_config_lifecycle_preserves_last_good_reload(){
  let off=Rules{heal_from_chomp:false,keep_sickness_on_death:false,..DEFAULT};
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
 #[test]fn original_tractor_fluid_switch_and_legacy_files(){
  let off=Rules{tractor_beams_remove_fluids:false,..DEFAULT};
  assert_eq!(parse("tractorBeamsRemoveFluids=false"),Some(off));
  assert_eq!(parse("healFromChomp=true\nkeepWitherSicknessOnDeath=true"),Some(DEFAULT));
  assert_eq!(next(DEFAULT,ID,ConfigKind::Server,FILE,"tractorBeamsRemoveFluids=false",Event::Reload),off);
  assert_eq!(next(off,ID,ConfigKind::Server,FILE,"tractorBeamsRemoveFluids=1",Event::Reload),off);
  assert_eq!(next(off,ID,ConfigKind::Server,FILE,"tractorBeamsRemoveFluids=true",Event::Reload),DEFAULT);
  assert!(parse("tractorBeamsRemoveFluids=false\ntractorBeamsRemoveFluids=true").is_none());
 }
 #[test]fn original_target_and_head_switches_are_independent_and_legacy_safe(){
  let legacy="healFromChomp=false\nkeepWitherSicknessOnDeath=false\ntractorBeamsRemoveFluids=false";
  assert_eq!(parse(legacy),Some(Rules{heal_from_chomp:false,keep_sickness_on_death:false,tractor_beams_remove_fluids:false,..DEFAULT}));
  let amulet=Rules{amulet_override:false,..DEFAULT};let heads=Rules{can_attack_heads:false,..DEFAULT};
  assert_eq!(parse("amuletOverride=false"),Some(amulet));assert_eq!(parse("canAttackHeads=false"),Some(heads));
  let both=Rules{amulet_override:false,can_attack_heads:false,..DEFAULT};
  assert_eq!(next(DEFAULT,ID,ConfigKind::Server,FILE,"amuletOverride=false\ncanAttackHeads=false",Event::Reload),both);
  for invalid in ["amuletOverride=0","canAttackHeads=false\ncanAttackHeads=true","canAttackHeads=invalid"]{
   assert!(parse(invalid).is_none());assert_eq!(next(both,ID,ConfigKind::Server,FILE,invalid,Event::Reload),both);
  }
  assert_eq!(next(both,ID,ConfigKind::Server,FILE,DEFAULT_TEXT,Event::Reload),DEFAULT);
  assert_eq!(next(both,ID,ConfigKind::Server,FILE,"",Event::Unload),DEFAULT);
 }
 #[test]fn falling_conversion_is_opt_in_and_independent(){
  assert!(!DEFAULT.convert_falling_blocks);
  let enabled=Rules{convert_falling_blocks:true,..DEFAULT};
  assert_eq!(parse("convertFallingBlocks=true"),Some(enabled));
  assert_eq!(parse("amuletOverride=false\ncanAttackHeads=false"),Some(Rules{amulet_override:false,can_attack_heads:false,..DEFAULT}));
  assert_eq!(next(DEFAULT,ID,ConfigKind::Server,FILE,"convertFallingBlocks=true",Event::Reload),enabled);
  assert_eq!(next(enabled,ID,ConfigKind::Server,FILE,"convertFallingBlocks=bad",Event::Reload),enabled);
  assert_eq!(next(enabled,ID,ConfigKind::Server,FILE,"convertFallingBlocks=false",Event::Reload),DEFAULT);
  assert_eq!(next(enabled,ID,ConfigKind::Server,FILE,"",Event::Unload),DEFAULT);
  assert!(parse("convertFallingBlocks=true\nconvertFallingBlocks=false").is_none());
 }
 #[test]fn original_flaming_skull_modifier_bounds_and_independent_reload(){
  assert_eq!(parse("healFromChomp=false").unwrap().flaming_skull_speed_modifier,1.0);
  let min=parse("flamingSkullSpeedModifier=0.5").unwrap();
  let max=parse("flamingSkullSpeedModifier=8").unwrap();
  assert_eq!(flaming_skull_speed(DEFAULT,false),0.85);
  assert_eq!(flaming_skull_speed(DEFAULT,true),0.8);
  assert_eq!(flaming_skull_speed(min,false),0.425);
  assert_eq!(flaming_skull_speed(max,true),6.4);
  for bad in ["0.499999999","8.00000001","NaN","inf","true",r#""2.0""#,"2.0.0","0","-1","1e100","1
flamingSkullSpeedModifier=2"]{
   let s=format!("flamingSkullSpeedModifier={bad}");assert!(parse(&s).is_none(),"{bad}");assert_eq!(next(max,ID,ConfigKind::Server,FILE,&s,Event::Reload),max);
  }
  let mixed=parse("flamingSkullSpeedModifier=2.5
canAttackHeads=false").unwrap();
  assert!(!mixed.can_attack_heads);assert_eq!(mixed.flaming_skull_speed_modifier,2.5);
  assert_eq!(next(max,ID,ConfigKind::Server,FILE,"",Event::Unload),DEFAULT);
 }
 #[test]fn roar_config_bounds_legacy_and_complete_snapshot(){
  assert_eq!(parse(DEFAULT_TEXT),Some(DEFAULT));
  assert_eq!(parse("flamingSkullSpeedModifier=2").unwrap().min_roar_seconds,20);
  let custom=parse("minimumRoarInterval=1\nmaximumRoarInterval=100\nflamingSkullSpeedModifier=2.5\ncanAttackHeads=false").unwrap();
  assert_eq!((custom.min_roar_seconds,custom.max_roar_seconds),(1,100));
  assert_eq!(next(DEFAULT,ID,ConfigKind::Server,FILE,"minimumRoarInterval=1\nmaximumRoarInterval=100\nflamingSkullSpeedModifier=2.5\ncanAttackHeads=false",Event::Reload),custom);
  for bad in ["minimumRoarInterval=0","maximumRoarInterval=101","minimumRoarInterval=60","maximumRoarInterval=19","minimumRoarInterval=5.5","minimumRoarInterval=true","minimumRoarInterval=20\nminimumRoarInterval=21","maximumRoarInterval=20\nmaximumRoarInterval=21"]{
   assert!(parse(bad).is_none(),"{bad}");assert_eq!(next(custom,ID,ConfigKind::Server,FILE,bad,Event::Reload),custom);
  }
  assert_eq!(next(custom,ID,ConfigKind::Server,FILE,"",Event::Unload),DEFAULT);
 }
 #[test]fn per_head_roar_interval_uses_real_tick_count_and_eligibility(){
  for seed in 0..1800{assert_eq!(roar_interval(DEFAULT,seed),400+(seed%600) as u16);}
  assert_eq!(initial_roar_cooldowns(DEFAULT,99),[260,360,440]);
  let fixed=parse("minimumRoarInterval=3\nmaximumRoarInterval=3").unwrap();
  assert_eq!(initial_roar_cooldowns(fixed,99),[60;3]);let mut head=[60,30,1];
  for t in 0..59{assert!(!advance_roar(fixed,&mut head[0],true,t));assert!(!advance_roar(fixed,&mut head[1],false,t));}
  assert!(advance_roar(fixed,&mut head[0],true,59));assert_eq!(head,[60,30,1]);
  assert!(advance_roar(fixed,&mut head[2],true,5));assert_eq!(head,[60,30,60]);
  let r=parse("minimumRoarInterval=1\nmaximumRoarInterval=100").unwrap();
  assert_eq!(roar_interval(r,0),20);assert_eq!(roar_interval(r,1980),2000);
 }
 #[test]fn cluster_rules_validated_and_legacy_safe(){
  assert_eq!(cluster_speed(DEFAULT),1.);
  assert_eq!(parse("blockClusterPullSpeedModifier=0.1").unwrap().block_cluster_pull_speed_modifier,0.1);
  assert_eq!(parse("blockClusterPullSpeedModifier=10").unwrap().block_cluster_pull_speed_modifier,10.);
  let c=parse("blockClusterPullSpeedModifier=3.1415926535\ncanClustersSpiralCounterClockwise=true\ncanSummonSymbiont=false\nflamingSkullSpeedModifier=2.5").unwrap();
  assert_eq!(cluster_speed(c),3.1415926535);assert_eq!(flaming_skull_speed(c,false),2.125);assert!(!c.can_summon_symbiont);
  let reversals=(1..100).filter(|u|reverse_cluster(c,*u,false)).count();assert!(reversals>20&&reversals<80);
  for u in 1..100{assert!(!reverse_cluster(DEFAULT,u,false));assert!(!reverse_cluster(c,u,true));}
  for bad in ["blockClusterPullSpeedModifier=0.09999999999","blockClusterPullSpeedModifier=10.00000001","blockClusterPullSpeedModifier=NaN","blockClusterPullSpeedModifier=inf","blockClusterPullSpeedModifier=true","blockClusterPullSpeedModifier=1\nblockClusterPullSpeedModifier=2","canClustersSpiralCounterClockwise=1","canSummonSymbiont=false\ncanSummonSymbiont=true"]{
   assert!(parse(bad).is_none(),"{bad}");assert_eq!(next(c,ID,ConfigKind::Server,FILE,bad,Event::Reload),c);
  }
  assert_eq!(next(c,ID,ConfigKind::Server,FILE,"",Event::Unload),DEFAULT);
  assert_eq!(parse("healFromChomp=true"),Some(DEFAULT));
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

#[cfg(test)]
mod sickness_rules_tests{
 use super::*;
 #[test]fn sickness_switch_default_and_reload(){
  assert!(DEFAULT.wither_sickness_enabled);
  assert_eq!(parse(DEFAULT_TEXT),Some(DEFAULT));
  assert!(parse("canSummonSymbiont=false").unwrap().wither_sickness_enabled);
  let off=Rules{wither_sickness_enabled:false,..DEFAULT};
  assert_eq!(parse("witherSicknessEnabled=false"),Some(off));
  assert_eq!(next(DEFAULT,ID,ConfigKind::Server,FILE,"witherSicknessEnabled=false",Event::Reload),off);
  for bad in ["witherSicknessEnabled=0","witherSicknessEnabled=false\nwitherSicknessEnabled=true"]{
   assert!(parse(bad).is_none());assert_eq!(next(off,ID,ConfigKind::Server,FILE,bad,Event::Reload),off);
  }
  assert_eq!(next(off,ID,ConfigKind::Server,FILE,"witherSicknessEnabled=true",Event::Reload),DEFAULT);
  assert_eq!(next(off,ID,ConfigKind::Server,FILE,"",Event::Unload),DEFAULT);
 }
}

#[cfg(test)]
mod beam_cluster_rules_tests{
 use super::*;
 #[test]fn beam_config_preserves_existing_defaults(){
  assert_eq!(parse(DEFAULT_TEXT),Some(DEFAULT));
  let old=parse("blockClusterPullSpeedModifier=3").unwrap();
  assert_eq!(beam_cluster_speed(old,true),3.);
  assert_eq!(beam_cluster_speed(old,false),3.);
  let r=parse("blockClusterPullSpeedModifier=2\ntractorBeamClusterSpeedModifier=3\ntractorBeamClusterPickUp=false\nconvertFallingBlocks=true").unwrap();
  assert_eq!(beam_cluster_speed(r,true),6.);assert_eq!(beam_cluster_speed(r,false),2.);
  assert!(!falling_cluster_enabled(r));assert!(falling_cluster_enabled(Rules{tractor_beam_cluster_pick_up:true,..r}));
  assert!(!next(DEFAULT,ID,ConfigKind::Server,FILE,"tractorBeamClusterPickUp=false",Event::Reload).tractor_beam_cluster_pick_up);
 }
 #[test]fn beam_config_strict_bounds_and_combined_cap(){
  for bad in ["tractorBeamClusterSpeedModifier=0.09","tractorBeamClusterSpeedModifier=10.1","tractorBeamClusterSpeedModifier=NaN","tractorBeamClusterPickUp=1","tractorBeamClusterPickUp=true\ntractorBeamClusterPickUp=false","tractorBeamClusterSpeedModifier=1\ntractorBeamClusterSpeedModifier=2"]{assert!(parse(bad).is_none(),"{bad}")}
  for (v,expected) in [(0.1,0.1),(10.,10.)]{let r=Rules{block_cluster_pull_speed_modifier:v,tractor_beam_cluster_speed_modifier:v,..DEFAULT};assert_eq!(beam_cluster_speed(r,true),expected);}
  let r=Rules{tractor_beam_cluster_speed_modifier:f64::NAN,..DEFAULT};assert_eq!(beam_cluster_speed(r,true),1.);
  let r=Rules{tractor_beam_cluster_speed_modifier:2.,..DEFAULT};
  let (delta,_)=super::super::logic::ClusterMotion::new().pull_with([0.;3],[0.,0.,100.],true,1,beam_cluster_speed(r,true),false).unwrap();
  assert_eq!(delta,[0.,0.,0.625]);
 }
}

#[cfg(test)]
mod boating_tests{
 use super::*;
 #[test]fn original_boating_config_defaults_and_strict_bounds(){
  assert_eq!(parse(DEFAULT_TEXT),Some(DEFAULT));
  assert!(DEFAULT.boating_for_too_long_distractions);
  assert_eq!(DEFAULT.boating_for_too_long_seconds,60);
  assert_eq!(parse("boatingForTooLongSeconds=30").unwrap().boating_for_too_long_seconds,30);
  assert_eq!(parse("boatingForTooLongSeconds=300").unwrap().boating_for_too_long_seconds,300);
  let off=parse("boatingForTooLongDistractions=false\nboatingForTooLongSeconds=45").unwrap();
  assert!(!off.boating_for_too_long_distractions);assert_eq!(off.boating_for_too_long_seconds,45);
  for bad in ["boatingForTooLongDistractions=1","boatingForTooLongSeconds=29","boatingForTooLongSeconds=301","boatingForTooLongSeconds=30.5","boatingForTooLongSeconds=30\nboatingForTooLongSeconds=60","boatingForTooLongDistractions=true\nboatingForTooLongDistractions=false"]{
   assert!(parse(bad).is_none(),"{bad}");assert_eq!(next(off,ID,ConfigKind::Server,FILE,bad,Event::Reload),off);
  }
  assert_eq!(next(off,ID,ConfigKind::Server,FILE,"",Event::Unload),DEFAULT);
 }
}

#[cfg(test)]
mod bowels_timer_tests{
 use super::*;
 #[test]fn original_hole_minutes_default_bounds_and_last_good_reload(){
  assert_eq!(parse(DEFAULT_TEXT),Some(DEFAULT));assert_eq!(DEFAULT.till_should_show_hole,6);
  assert_eq!(parse("boatingForTooLongSeconds=30").unwrap().till_should_show_hole,6);
  for n in [1,6,30]{
   let text=format!("tillShouldShowHole={n}");
   let expected=Rules{till_should_show_hole:n,..DEFAULT};
   assert_eq!(parse(&text),Some(expected));
   assert_eq!(next(DEFAULT,ID,ConfigKind::Server,FILE,&text,Event::Reload),expected);
  }
  let selected=Rules{till_should_show_hole:30,..DEFAULT};
  for invalid in ["tillShouldShowHole=0","tillShouldShowHole=31","tillShouldShowHole=6.5","tillShouldShowHole=true","tillShouldShowHole=6\ntillShouldShowHole=6"]{
   assert!(parse(invalid).is_none());assert_eq!(next(selected,ID,ConfigKind::Server,FILE,invalid,Event::Reload),selected);
  }
  assert_eq!(next(selected,ID,ConfigKind::Server,FILE,"",Event::Unload),DEFAULT);
 }
}

#[cfg(test)]
mod bowels_switch_tests{
 use super::*;
 #[test]fn independent_bowels_config_switches_and_legacy_defaults(){
  assert!(DEFAULT.should_show_hole&&DEFAULT.random_bowels_entrance);
  assert_eq!(parse(DEFAULT_TEXT),Some(DEFAULT));
  assert_eq!(parse("tillShouldShowHole=6"),Some(DEFAULT));
  let hole_off=Rules{should_show_hole:false,..DEFAULT};
  let random_off=Rules{random_bowels_entrance:false,..DEFAULT};
  assert_eq!(parse("shouldShowHole=false"),Some(hole_off));
  assert_eq!(parse("randomBowelsEntrance=false"),Some(random_off));
  assert_eq!(parse("shouldShowHole=false\nrandomBowelsEntrance=false"),Some(Rules{should_show_hole:false,random_bowels_entrance:false,..DEFAULT}));
  for bad in ["shouldShowHole=1","randomBowelsEntrance=1","shouldShowHole=false\nshouldShowHole=true","randomBowelsEntrance=true\nrandomBowelsEntrance=false"]{
   assert!(parse(bad).is_none());
  }
  assert_eq!(next(hole_off,ID,ConfigKind::Server,FILE,"randomBowelsEntrance=false",Event::Reload),random_off);
  assert_eq!(next(random_off,ID,ConfigKind::Server,FILE,"randomBowelsEntrance=bad",Event::Reload),random_off);
  assert_eq!(next(random_off,ID,ConfigKind::Server,FILE,"",Event::Unload),DEFAULT);
 }
}

#[cfg(test)]
mod chase_switch_tests {
 use super::*;
 #[test]fn original_chase_switches_config_defaults_and_validation(){
  assert_eq!(parse(DEFAULT_TEXT),Some(DEFAULT));
  for (key,off) in [("shouldChaseWhenTargetStopped",Rules{chase_when_stopped:false,..DEFAULT}),("targetRunawayAttempts",Rules{runaway_attempts:false,..DEFAULT}),("targettingDistractionsEnabled",Rules{distractions_enabled:false,..DEFAULT})]{
   let text=format!("{key}=false");assert_eq!(parse(&text),Some(off));
   for invalid in [format!("{key}=1"),format!("{key}=false\n{key}=true")]{assert_eq!(next(off,ID,ConfigKind::Server,FILE,&invalid,Event::Reload),off);assert!(parse(&invalid).is_none());}
   assert_eq!(next(off,ID,ConfigKind::Server,FILE,"",Event::Unload),DEFAULT);
  }
 }
}
