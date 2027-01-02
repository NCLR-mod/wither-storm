#[path="cluster_shape.rs"]
pub mod cluster_shape;
// Pure gameplay helpers, also runnable with rustc --test src/logic.rs.
/// Persistent checkpoint for the existing symbiont encounter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SymCheckpoint {
    pub stage: u8, pub stage_ticks: u32, pub spells_used: u8, pub spell_cd: u16,
    pub casting: u8, pub cast_left: u16, pub summon_cd: u16, pub summon_left: u8,
    pub half_limit: bool,
}
impl SymCheckpoint {
    pub fn encode(self) -> String {
        format!("{}_{}_{}_{}_{}_{}_{}_{}_{}", self.stage, self.stage_ticks, self.spells_used,
            self.spell_cd, self.casting, self.cast_left, self.summon_cd, self.summon_left, self.half_limit as u8)
    }
    pub fn decode(s: &str) -> Option<Self> {
        let f: Vec<_> = s.split('_').collect();
        if f.len() != 9 { return None; }
        let c = Self { stage: f[0].parse().ok()?, stage_ticks: f[1].parse().ok()?,
            spells_used: f[2].parse().ok()?, spell_cd: f[3].parse().ok()?, casting: f[4].parse().ok()?,
            cast_left: f[5].parse().ok()?, summon_cd: f[6].parse().ok()?, summon_left: f[7].parse().ok()?,
            half_limit: match f[8] {"0"=>false,"1"=>true,_=>return None} };
        if c.stage > 2 || c.stage_ticks > 4800 || c.spells_used > 6 || c.spell_cd > 400 ||
            c.casting > 10 || c.cast_left > 240 || c.summon_cd > 14 || c.summon_left > 4 ||
            (c.stage != 0 && c.casting != 0) { return None; }
        Some(c)
    }
}
pub fn sym_should_transition(spells_used: u8, casting: u8) -> bool {
    spells_used >= 6 && casting == 0
}
/// Bounded landing-driven smash chain. A failed jump or unloaded floor
/// cannot cause remote damage. Timings/radii are NCLR adaptations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SymSmash {
 pub remaining:u8, pub age:u8, pub airborne:bool, pub previous_y:f64,
 pub start:[f64;3], pub second:bool, pub rest:u8,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SmashStep { Wait, Impact, Relaunch, Cancel }
impl SymSmash {
 pub fn new(start:[f64;3],second:bool)->Self {
  Self{remaining:if second{3}else{2},age:0,airborne:false,previous_y:start[1],start,second,rest:0}
 }
 pub fn begin_jump(&mut self,pos:[f64;3]){
  self.age=0;self.airborne=false;self.previous_y=pos[1];self.start=pos;self.rest=0;
 }
 pub fn tick(&mut self,pos:[f64;3],grounded:bool)->SmashStep{
  if self.remaining==0||pos.iter().any(|v|!v.is_finite()){return SmashStep::Cancel}
  if self.rest>0 {self.rest-=1;return if self.rest==0{SmashStep::Relaunch}else{SmashStep::Wait}}
  self.age=self.age.saturating_add(1);
  let descending=pos[1]<=self.previous_y+0.015;
  self.previous_y=pos[1];
  if !grounded&&pos[1]>self.start[1]+0.16 {self.airborne=true;}
  if self.age>42||!in_range(self.start,pos,24.0){return SmashStep::Cancel}
  if self.age>=4&&self.airborne&&grounded&&descending {
   self.remaining-=1;
   self.rest=if self.remaining>0{12}else{0};
   return SmashStep::Impact
  }
  SmashStep::Wait
 }
 pub fn radius(&self)->f64{if self.second{6.0}else{4.0}}
}
pub fn sym_smash_hits(center:[f64;3],p:[f64;3],radius:f64)->bool{
 center.iter().chain(p.iter()).all(|v|v.is_finite()) && (p[1]-center[1]).abs()<=2.5 &&
 (p[0]-center[0]).powi(2)+(p[2]-center[2]).powi(2)<=radius*radius
}
#[test]
fn sym_smash_requires_landing_and_counts_once(){
 let mut s=SymSmash::new([0.,60.,0.],true);
 for _ in 0..3{assert_eq!(s.tick([0.,61.,0.],false),SmashStep::Wait);}
 assert_eq!(s.tick([3.,60.,0.],true),SmashStep::Impact); assert_eq!(s.remaining,2);
 for _ in 0..11{assert_eq!(s.tick([3.,60.,0.],true),SmashStep::Wait);}
 assert_eq!(s.tick([3.,60.,0.],true),SmashStep::Relaunch);
 s.begin_jump([3.,60.,0.]);for _ in 0..42{assert_eq!(s.tick([3.,60.,0.],true),SmashStep::Wait);}
 assert_eq!(s.tick([3.,60.,0.],true),SmashStep::Cancel);
 assert!(sym_smash_hits([0.;3],[5.,2.,0.],6.));
 assert!(!sym_smash_hits([0.;3],[5.,2.,0.],4.));
 assert!(!sym_smash_hits([0.;3],[0.,4.,0.],6.));
 assert!(!sym_smash_hits([0.;3],[f64::NAN,0.,0.],6.));
}
#[test]
fn sym_smash_early_chain_finishes_and_teleport_cancels(){
 let mut s=SymSmash::new([0.,60.,0.],false);
 assert_eq!(s.radius(),4.0);
 for n in 0..2 {
  for _ in 0..3{assert_eq!(s.tick([0.,61.,0.],false),SmashStep::Wait);}
  assert_eq!(s.tick([0.,60.,0.],true),SmashStep::Impact);
  assert_eq!(s.remaining,1-n);
  if n==0{for _ in 0..11{assert_eq!(s.tick([0.,60.,0.],true),SmashStep::Wait);}assert_eq!(s.tick([0.,60.,0.],true),SmashStep::Relaunch);s.begin_jump([0.,60.,0.]);}
 }
 assert_eq!(s.tick([0.,60.,0.],true),SmashStep::Cancel);
 let mut s=SymSmash::new([0.;3],true);assert_eq!(s.tick([30.,0.,0.],true),SmashStep::Cancel);
}
/// The public 3.5 changelog specifies separate weighted phase pools,
/// but not exact values. These are bounded NCLR adaptation weights.
pub fn sym_second_phase(non_boss:bool,hp:f32,max:f32)->bool{
 !non_boss&&hp.is_finite()&&max.is_finite()&&max>0.&&hp>0.&&hp<=max*0.5
}
pub fn sym_add_kind(second:bool,illager_only:bool,roll:u64)->&'static str{
 if illager_only{return if roll%3==0{"minecraft:vindicator"}else{"minecraft:pillager"}}
 const EARLY:&[(&str,u64)]=&[("minecraft:zombie",5),("minecraft:skeleton",4),("minecraft:spider",2)];
 const LATE:&[(&str,u64)]=&[("minecraft:zombie",3),("minecraft:skeleton",3),("minecraft:spider",2),("minecraft:pillager",3),("minecraft:vindicator",2)];
 let pool=if second{LATE}else{EARLY};let total=pool.iter().map(|x|x.1).sum::<u64>();
 let mut r=roll%total;for &(kind,weight) in pool{if r<weight{return kind}r-=weight;}
 pool[0].0
}
pub fn sym_fang_illager(seed:u64)->bool{seed%4==0}
fn sym_rand(seed:u64)->u64{
 let mut z=seed.wrapping_add(0x9e3779b97f4a7c15);z=(z^(z>>30)).wrapping_mul(0xbf58476d1ce4e5b9);z=(z^(z>>27)).wrapping_mul(0x94d049bb133111eb);z^(z>>31)
}
fn sym_unit(seed:u64)->f64{(sym_rand(seed)>>11) as f64/(1u64<<53)as f64}
/// Bounded random positions and real native warmups; central fang is
/// telegraphed like a vanilla fang rather than damaging the target instantly.
pub fn sym_fang_pattern(center:[f64;3],second:bool,seed:u64)->Vec<([f64;3],i32)>{
 if center.iter().any(|x|!x.is_finite()){return Vec::new()}
 let mut out=vec![(center,0)];
 for i in 1..if second{7}else{5}{
  let k=seed.wrapping_add(i*17);let angle=sym_unit(k)*std::f64::consts::TAU;let r=1.4+sym_unit(k.wrapping_add(1))*1.8;
  let p=[center[0]+angle.cos()*r,center[1],center[2]+angle.sin()*r];
  if out.iter().all(|(q,_)|p[0].floor()!=q[0].floor()||p[2].floor()!=q[2].floor()){
   out.push((p,2+(sym_rand(k.wrapping_add(2))%7) as i32));
  }
 }
 out
}
/// Chaotic arrows use bounded positions and speeds. No hidden instant damage.
pub fn sym_arrow_pattern(boss:[f64;3],target:[f64;3],second:bool,seed:u64)->Vec<([f64;3],[f64;3],f64)>{
 if boss.iter().chain(target.iter()).any(|v|!v.is_finite()){return Vec::new()}
 (0..if second{12}else{8}).map(|i|{
  let k=seed.wrapping_add(i*31);let a=sym_unit(k)*std::f64::consts::TAU;let r=1.5+sym_unit(k.wrapping_add(1))*1.5;
  let from=[boss[0]+a.cos()*r,boss[1]+1.8+sym_unit(k.wrapping_add(2))*1.8,boss[2]+a.sin()*r];
  let aim=[target[0]+(sym_unit(k.wrapping_add(3))-0.5)*3.2,target[1]+0.4+sym_unit(k.wrapping_add(4))*1.5,target[2]+(sym_unit(k.wrapping_add(5))-0.5)*3.2];
  (from,aim,1.3+sym_unit(k.wrapping_add(6))*0.7)
 }).collect()
}
/// The published 3.5 changelog describes a spiral and extra phase-two bullets,
/// but not exact counts. This bounded ring is a visible charge and launch
/// formation; subsequent collision and homing are the native bullet's own.
pub fn sym_shulker_ring(boss:[f64;3],second:bool,age:u16,seed:u64)->Vec<([f64;3],[f64;3],i8,i32)>{
 if boss.iter().any(|x|!x.is_finite()){return Vec::new()}
 let n=if second{6}else{4};let t=(age.min(80) as f64)/80.;
 let rotation=sym_unit(seed)*std::f64::consts::TAU+t*2.*std::f64::consts::TAU;
 let radius=1.35+t*1.05;
 (0..n).map(|i|{
  let a=rotation+i as f64*std::f64::consts::TAU/n as f64;
  let p=[boss[0]+radius*a.cos(),boss[1]+1.7+0.8*t+0.35*(a*2.).sin(),boss[2]+radius*a.sin()];
  let delta=[-a.sin()*0.15,0.025,a.cos()*0.15];
  // Direction 2=N,3=S,4=W,5=E. Native bullet turns toward UUID target.
  let dir=if delta[0].abs()>delta[2].abs(){if delta[0]>0.{5}else{4}}else if delta[2]>0.{3}else{2};
  (p,delta,dir,10+(i%2)*10)
 }).collect()
}
#[test]fn sym_shulker_native_launch_formation(){
 let a=sym_shulker_ring([0.,64.,0.],false,0,9);
 let b=sym_shulker_ring([0.,64.,0.],true,80,9);
 assert_eq!((a.len(),b.len()),(4,6));
 assert_ne!(a,sym_shulker_ring([0.,64.,0.],false,20,9));
 for (p,v,d,s) in b{
  assert!(p.iter().chain(v.iter()).all(|x|x.is_finite()));
  assert!((p[0].hypot(p[2])-2.4).abs()<1e-9);
  assert!((v[0].hypot(v[2])-0.15).abs()<1e-9);
  assert!((2..=5).contains(&d)&&matches!(s,10|20));
 }
 assert!(sym_shulker_ring([f64::NAN,0.,0.],true,80,9).is_empty());
}
/// Bounded physical orbit step. Native targetless shulker bullets apply 0.04
/// gravity each tick; compensate only while the runtime controller is active.
pub fn sym_orbit_velocity(from:[f64;3],to:[f64;3])->Option<[f64;3]>{
 if !from.iter().chain(to.iter()).all(|v|v.is_finite()){return None}
 let d:[f64;3]=std::array::from_fn(|i|to[i]-from[i]);
 let n=(d.iter().map(|x|x*x).sum::<f64>()).sqrt();
 if n>3.0{return None}
 let scale=if n>0.65{0.65/n}else{1.};
 Some([d[0]*scale,d[1]*scale+0.04,d[2]*scale])
}
/// Native impact can be reported after the shot has already been removed.
/// Accept only the most recent armed swept segment, never distant block hits.
pub fn sym_orbit_contact(from:[f64;3],velocity:[f64;3],hit:[f64;3])->bool{
 if !from.iter().chain(velocity.iter()).chain(hit.iter()).all(|v|v.is_finite()){return false}
 let delta=[velocity[0],velocity[1]-0.04,velocity[2]];
 let off:[f64;3]=std::array::from_fn(|i|hit[i]-from[i]);
 let n=delta.iter().map(|x|x*x).sum::<f64>();
 let t=if n>1e-9{(0..3).map(|i|off[i]*delta[i]).sum::<f64>()/n}else{0.};
 if !(-0.2..=1.2).contains(&t){return false}
 (0..3).map(|i|(off[i]-delta[i]*t.clamp(0.,1.)).powi(2)).sum::<f64>()<=0.45*0.45
}
pub fn sym_orbit_breakable(id:&str,hardness:Option<f32>,resistance:Option<f32>,block_entity:Option<bool>)->bool{
 !id.starts_with("wither_storm:")&&!repair_can_fill(id)&&
 !matches!(id,"minecraft:bedrock"|"minecraft:barrier"|"minecraft:command_block"|"minecraft:chain_command_block"|"minecraft:repeating_command_block"|"minecraft:structure_block"|"minecraft:jigsaw"|"minecraft:end_portal"|"minecraft:end_portal_frame"|"minecraft:nether_portal"|"minecraft:end_gateway"|"minecraft:water"|"minecraft:lava")&&
 hardness.is_some_and(|v|v.is_finite()&&v>=0.)&&resistance.is_some_and(|v|v.is_finite()&&v>=0.&&v<1200.)&&block_entity==Some(false)
}
#[test]fn sym_real_orbit_contact_and_protection(){
 let v=sym_orbit_velocity([0.;3],[2.,0.,0.]).unwrap();assert_eq!(v,[0.65,0.04,0.]);
 assert!(sym_orbit_contact([0.;3],v,[0.4,0.,0.]));
 assert!(!sym_orbit_contact([0.;3],v,[4.,0.,0.]));
 assert!(!sym_orbit_contact([0.;3],v,[0.4,1.,0.]));
 assert!(sym_orbit_velocity([0.;3],[4.,0.,0.]).is_none());
 assert!(sym_orbit_velocity([f64::NAN;3],[0.;3]).is_none());
 assert!(sym_orbit_breakable("minecraft:stone",Some(1.5),Some(6.),Some(false)));
 for id in ["minecraft:bedrock","minecraft:command_block","minecraft:end_portal_frame","wither_storm:formidibomb","minecraft:water"]{
  assert!(!sym_orbit_breakable(id,Some(1.),Some(1.),Some(false)));
 }
 assert!(!sym_orbit_breakable("minecraft:chest",Some(2.),Some(3.),Some(true)));
 assert!(!sym_orbit_breakable("minecraft:obsidian",Some(50.),Some(1200.),Some(false)));
 assert!(!sym_orbit_breakable("minecraft:stone",None,Some(6.),Some(false)));
}
pub fn sym_owner_tag(uuid: u128) -> String { format!("ws_sym_owner_{uuid:032x}") }
/// Existing boss carrier uses 100 HP split into four successful hits.
pub fn core_wave_for_health(hp: f32) -> u8 {
    if !hp.is_finite() || hp <= 0.0 { return 0; }
    if hp <= 25.0 { 3 } else if hp <= 50.0 { 2 } else if hp <= 75.0 { 1 } else { 0 }
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CoreCheckpoint {
    pub wave: u8, pub ticks: u16, pub spawned: u8,
    pub symbiote_spawned: bool, pub symbiote_defeated: bool, pub ready: bool,
    pub defeated_guards: u8, pub defeated_defenses:u8,
}
impl CoreCheckpoint {
    pub fn initial() -> Self { Self { ready:true, ..Self::default() } }
    pub fn begin(&mut self, target: u8) {
        if self.ready && target > self.wave && target <= 3 {
            self.wave=target;self.ticks=0;self.spawned=0;self.ready=false;self.defeated_guards=0;self.defeated_defenses=0;
        }
    }
    pub fn encode(self)->String{
        format!("{}_{}_{}_{}_{}_{}_{}_{}",self.wave,self.ticks,self.spawned,self.symbiote_spawned as u8,self.symbiote_defeated as u8,self.ready as u8,self.defeated_guards,self.defeated_defenses)
    }
    pub fn decode(s:&str)->Option<Self>{
        let v:Vec<_>=s.split('_').collect();
        if !(6..=8).contains(&v.len()){return None}
        let b=|s:&str|match s {"0"=>Some(false),"1"=>Some(true),_=>None};
        let c=Self{wave:v[0].parse().ok()?,ticks:v[1].parse().ok()?,spawned:v[2].parse().ok()?,
            symbiote_spawned:b(v[3])?,symbiote_defeated:b(v[4])?,ready:b(v[5])?,
            // Preserve a completed final wave from older saves without forcing a replay.
            defeated_guards:if v.len()>=7{v[6].parse().ok()?}else if v[0]=="3"&&v[5]=="1"{7}else{0},
            defeated_defenses:if v.len()==8{v[7].parse().ok()?}else{0}};
        if c.wave>3||c.ticks>120||c.spawned>16||c.symbiote_defeated&&!c.symbiote_spawned||
            c.wave==0&&!c.ready||c.wave==2&&c.ready&&!c.symbiote_defeated||c.defeated_guards>7||
            c.wave!=3&&c.defeated_guards!=0||c.wave==3&&c.ready&&c.defeated_guards!=7||c.defeated_defenses>3||(!(1..=2).contains(&c.wave)&&c.defeated_defenses!=0){return None}
        Some(c)
    }
}
// CWSM 3.5 documents passive Command Block summons, not exact rates.
 // Conservative port bounds: one attempt per 200 ticks, no extra waves,
 // six loaded owner mobs total, including previously spawned wave mobs.
pub const CORE_PASSIVE_CAP:usize=6;
pub fn core_passive_due(now:u64,owner:u128,checkpoint:CoreCheckpoint,hp:f32)->bool{
    owner!=0&&checkpoint.ready&&checkpoint.wave<=3&&hp.is_finite()&&hp>0.
        &&now%200==(owner as u64)%200
}
pub fn core_passive_room(loaded_count:usize)->bool{loaded_count<CORE_PASSIVE_CAP}
pub fn core_passive_kind(seed:u64)->&'static str{
    ["minecraft:zombie","minecraft:skeleton","minecraft:spider","minecraft:creeper"][(seed%4) as usize]
}
pub fn core_passive_player_near(center:[f64;3],p:[f64;3])->bool{
    center.iter().chain(p.iter()).all(|v|v.is_finite())&&arena_at(center)==arena_at(p)&&in_range(center,p,44.)
}
pub fn core_passive_spacing(sp:[f64;3],players:&[[f64;3]],occupied:&[[f64;3]])->bool{
    sp.iter().all(|v|v.is_finite())&&!players.is_empty()
        &&players.iter().all(|p|p.iter().all(|v|v.is_finite())&&!in_range(sp,*p,5.))
        &&occupied.iter().all(|p|p.iter().all(|v|v.is_finite())&&!in_range(sp,*p,2.))
}
pub const CORE_GUARD_COUNT:u8=3;
impl CoreCheckpoint {
    pub fn guard_defeated(&self,slot:u8)->bool { slot<CORE_GUARD_COUNT && self.defeated_guards&(1<<slot)!=0 }
    pub fn defeat_guard(&mut self,slot:u8) {
        if self.wave==3&&slot<CORE_GUARD_COUNT{self.defeated_guards|=1<<slot;}
    }
    pub fn defense_defeated(&self,slot:u8)->bool{slot<2&&self.defeated_defenses&(1<<slot)!=0}
    pub fn defeat_defense(&mut self,slot:u8){if (1..=2).contains(&self.wave)&&slot<2{self.defeated_defenses|=1<<slot;}}
    pub fn wave_can_finish(&self)->bool{
        match self.wave{1=>true,2=>self.symbiote_defeated,3=>self.defeated_guards==7,_=>false}
    }
}
pub fn core_next_height(y:f64,base:f64,ready:bool)->f64{
    if !y.is_finite()||!base.is_finite(){return base}
    let target=base+if ready{0.0}else{2.0};
    y+(target-y).clamp(-0.22,0.22)
}
pub fn core_guard_position(slot:u8)->Option<[f64;3]>{
    if slot>=CORE_GUARD_COUNT{return None}
    // Fixed ring for the existing single-arena layout.
    let a=slot as f64*std::f64::consts::TAU/CORE_GUARD_COUNT as f64;
    Some([8.5+a.cos()*11.0,128.0,8.5+a.sin()*11.0])
}
pub fn core_owner_tag(uuid:u128)->String{format!("ws_core_owner_{uuid:032x}")}
/// A small entry region around the existing main-head anchor, not the whole body.
pub fn bowels_entry_near(anchor:[f64;3],p:[f64;3])->bool{
    in_range(anchor,p,4.5)
}
pub fn pearl_entry_confirmed(impact:[f64;3],position:[f64;3],now:u64,expires:u64)->bool{
    now<=expires&&in_range(impact,position,5.5)
}
/// Return only after the owning encounter is defeated or has been absent for a grace period.
pub fn bowels_should_return(released:bool,owner_loaded:bool,missing_ticks:u64)->bool{
    released||(!owner_loaded&&missing_ticks>=200)
}
/// Convert finite world coordinates using Euclidean division, including negative chunks.
pub fn valid_chunk(c:[i32;2])->bool {c.iter().all(|&v|(-1_874_998..=1_874_998).contains(&v))}
pub fn chunk_for_position(p:[f64;3])->Option<[i32;2]>{
    if !p.iter().all(|v|v.is_finite())||p[0].abs()>29_999_968.||p[2].abs()>29_999_968.{return None}
    let c=[(p[0].floor() as i32).div_euclid(16),(p[2].floor() as i32).div_euclid(16)];
    valid_chunk(c).then_some(c)
}
pub fn chunk_neighborhood(c:[i32;2])->Vec<[i32;2]>{
    (-1..=1).flat_map(|x|(-1..=1).map(move|z|[c[0].saturating_add(x),c[1].saturating_add(z)]))
        .filter(|p|valid_chunk(*p)).collect()
}
/// Stable, sparsely spaced arena grid. Origin is reserved for legacy saves.
pub fn valid_arena(a:[i32;2])->bool{
    a.iter().all(|v|*v>=0&&*v<=262144&&*v%256==0)
}
pub fn arena_for_uuid(uuid:u128)->[i32;2]{
    let mut v=(uuid as u64)^((uuid>>64) as u64).rotate_left(31);
    v=v.wrapping_add(0x9e3779b97f4a7c15);
    v=(v^(v>>30)).wrapping_mul(0xbf58476d1ce4e5b9);
    v=(v^(v>>27)).wrapping_mul(0x94d049bb133111eb);
    v^=v>>31;
    [((v&1023) as i32+1)*256,(((v>>10)&1023) as i32+1)*256]
}
pub fn next_arena(a:[i32;2])->[i32;2]{
    if a[0]<262144{[a[0]+256,a[1].max(256)]}else{[256,if a[1]<262144{a[1]+256}else{256}]}
}
pub fn arena_at(p:[f64;3])->[i32;2]{
    if !p.iter().all(|v|v.is_finite()){return [0,0]}
    let a=[(p[0]/256.).round() as i32,(p[2]/256.).round() as i32].map(|v|v.saturating_mul(256));
    if valid_arena(a){a}else{[0,0]}
}
/// Non-air blocks are never replaced by the automatic migration.
pub fn repair_can_fill(id:&str)->bool{matches!(id,"minecraft:air"|"minecraft:cave_air"|"minecraft:void_air")}
/// Keep the last planned state for every coordinate, but retain priority order of its first occurrence.
pub fn dedup_last<T:Copy>(blocks:Vec<([i32;3],T)>)->Vec<([i32;3],T)>{
    let mut indices=std::collections::HashMap::new();
    let mut out:Vec<([i32;3],T)>=Vec::new();
    for (pos,k) in blocks{
        if let Some(&i)=indices.get(&pos){out[i]=(pos,k)}else{indices.insert(pos,out.len());out.push((pos,k));}
    }
    out
}
/// The charge duration decreases with Quick Charge, capped at its normal maximum.
pub fn pearl_charge_ticks(level:u32)->i32{25-5*level.min(3) as i32}

/// Fixed attack geometry captured at the warning, not retargeted on impact.
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct DefenseAim{pub center:[f64;3],pub dir:[f64;2],pub distance:f64,pub wave:u8}
pub fn defense_aim(center:[f64;3],target:[f64;3],wave:u8)->Option<DefenseAim>{
    if !(1..=2).contains(&wave)||!center.iter().chain(target.iter()).all(|v|v.is_finite()){return None}
    let d=[target[0]-center[0],target[2]-center[2]];let len=hypot2(d[0],d[1]);
    if len>10.0||target[1]<center[1]-2.||target[1]>center[1]+4.{return None}
    let dir=if len<0.001{[0.,1.]}else{[d[0]/len,d[1]/len]};
    Some(DefenseAim{center,dir,distance:if wave==1{7.}else{len.clamp(1.,7.)},wave})
}
impl DefenseAim{
    pub fn point(self,d:f64)->[f64;3]{[self.center[0]+self.dir[0]*d,self.center[1],self.center[2]+self.dir[1]*d]}
    pub fn push(self,p:[f64;3])->Option<[f64;3]>{
        if !p.iter().all(|v|v.is_finite())||p[1]<self.center[1]-2.||p[1]>self.center[1]+3.{return None}
        let dx=p[0]-self.center[0];let dz=p[2]-self.center[2];
        let forward=dx*self.dir[0]+dz*self.dir[1];
        let side=(dx*self.dir[1]-dz*self.dir[0]).abs();
        let hit=if self.wave==1{(-0.5..=self.distance).contains(&forward)&&side<=1.6}
            else{hypot2(forward-self.distance,side)<=2.8};
        if !hit{return None}
        let len=hypot2(dx,dz);let dir=if len<0.001{self.dir}else{[dx/len,dz/len]};
        Some([dir[0]*0.9,0.42,dir[1]*0.9])
    }
}

/// The same six-joint curve supplies the drawing endpoints and the centres of the
/// server-side touchable segments. Forward coordinates are relative to entity yaw.
pub const DEFENDER_SEGMENTS:usize=6;
pub const DEFENDER_PART_HEIGHT:f64=1.35;
pub fn defender_strike_pitch(distance:f64)->f32{
    (20.+distance.clamp(0.,7.)/7.*45.) as f32
}
pub fn defender_pose_pitch(elapsed:u64,distance:f64)->f32{
    match elapsed{
        0..=14=>-25.*((elapsed+4) as f32/12.).min(1.),
        15..=24=>defender_strike_pitch(distance)*(25-elapsed) as f32/10.,
        _=>0.,
    }
}
pub fn defender_curve(pitch:f32)->[[f64;2];DEFENDER_SEGMENTS+1]{
    let p=if pitch.is_finite(){pitch.clamp(-25.,65.) as f64}else{0.};
    let (control,end)=if p<0.{
        let q=-p/25.;([-0.65*q,1.8],[-1.25*q,3.5+0.5*q])
    }else{
        let f=((p-20.)/45.).clamp(0.,1.);let bend=(p/20.).clamp(0.,1.);
        let reach=7.*f;
        ([0.55*reach,1.8*(1.-bend)+0.5*bend+2.*f],[reach,3.5-2.7*bend])
    };
    let times=[0.,1./6.,1./3.,0.5,2./3.,5./6.,1.];
    times.map(|t|{
        let u=1.-t;
        [2.*u*t*control[0]+t*t*end[0],0.15+2.*u*t*control[1]+t*t*end[1]]
    })
}
pub fn defender_part_centers(origin:[f64;3],yaw:f32,pitch:f32)->[[f64;3];DEFENDER_SEGMENTS]{
    let curve=defender_curve(pitch);let angle=(yaw as f64).to_radians();
    std::array::from_fn(|i|{
        let forward=(curve[i][0]+curve[i+1][0])*0.5;
        let height=(curve[i][1]+curve[i+1][1])*0.5;
        [origin[0]-angle.sin()*forward,origin[1]+(height-DEFENDER_PART_HEIGHT*0.5).max(0.),origin[2]+angle.cos()*forward]
    })
}
/// The outgoing sweep intersects the same approximated boxes the server uses for
/// incoming hits; a player outside/above all of them cannot be hit by the sweep.
pub fn defender_parts_intersect(centers:[[f64;3];DEFENDER_SEGMENTS],bounds:[[f64;3];2])->bool{
    if !bounds.iter().flatten().all(|v|v.is_finite())||(0..3).any(|i|bounds[0][i]>bounds[1][i]){return false}
    centers.iter().any(|c|{
        let min=[c[0]-0.75,c[1],c[2]-0.75];let max=[c[0]+0.75,c[1]+DEFENDER_PART_HEIGHT,c[2]+0.75];
        (0..3).all(|i|bounds[1][i]>=min[i]&&bounds[0][i]<=max[i])
    })
}
/// A helper and the root can both be touched by the same sweep or explosion. Record
/// the greatest segment damage, never the sum, and defer to a normal hit on the root.
#[derive(Clone,Copy,Debug,Default,PartialEq)]
pub struct DefenderHit{pub amount:f32,pub direct:i32,pub causing:i32,pub root_hit:bool}
impl DefenderHit{
    pub fn record(&mut self,amount:f32,direct:i32,causing:i32,root_hit:bool){
        if !amount.is_finite()||amount<=0.{return}
        self.root_hit|=root_hit;
        if amount>self.amount{self.amount=amount;self.direct=direct;self.causing=causing;}
    }
    pub fn forwarded(self)->Option<f32>{(!self.root_hit&&self.amount>0.&&self.amount.is_finite()).then_some(self.amount)}
}
pub fn defender_part_tag(root:u128,index:usize)->String{format!("ws_defense_part_{root:032x}_{index}")}
pub fn parse_defender_part_tag(tag:&str)->Option<(u128,usize)>{
    let (uuid,index)=tag.strip_prefix("ws_defense_part_")?.split_once('_')?;
    if uuid.len()!=32{return None}
    let root=u128::from_str_radix(uuid,16).ok()?;let index=index.parse::<usize>().ok()?;
    (root!=0&&index<DEFENDER_SEGMENTS).then_some((root,index))
}

/// Layout 1 is the old fixed arena; layouts 2 and 3 share the seeded shell.
/// Layout 3 adds its own peripheral formations without changing saved layouts 1/2.
pub fn arena_column(arena:[i32;2],layout:u8,x:i32,z:i32)->Option<(f64,i32)>{
    let (rx,rz,phase)=if matches!(layout,2|3){
        let h=arena_seed(arena,0);
        (26.+(h%6) as f64,26.+((h>>8)%6) as f64,((h>>16)%360) as f64*std::f64::consts::PI/180.)
    }else{(28.,28.,0.)};
    let dx=(x-8) as f64/rx;let dz=(z-16) as f64/rz;
    let mut d=(dx*dx+dz*dz).sqrt();
    if matches!(layout,2|3){let a=dz.atan2(dx);d/=1.+0.05*(3.*a+phase).sin()+0.025*(5.*a-phase).cos();}
    if d>1.{return None}
    let top=140+(6.*(1.-d*d).max(0.).sqrt()).round() as i32;
    Some((d,top))
}
fn arena_seed(arena:[i32;2],i:u32)->u32{
    let mut a=(arena[0] as u32).wrapping_mul(0x9e3779b9)^(arena[1] as u32).rotate_left(17)^i.wrapping_mul(0x85ebca6b);
    a^=a>>16;a=a.wrapping_mul(0x7feb352d);a^=a>>15;a=a.wrapping_mul(0x846ca68b);a^(a>>16)
}
pub fn arena_feature_offset(arena:[i32;2],layout:u8,index:u32)->[i32;2]{
    if !matches!(layout,2|3){return [0,0]}
    let h=arena_seed(arena,index+1);[(h%5) as i32-2,((h>>8)%5) as i32-2]
}
/// The two reserved markers are below the flat dimension's native flesh surface.
/// Never replace a foreign block, including containers and player construction.
pub fn arena_marker_can_set(id:&str)->bool{
    repair_can_fill(id)||id=="wither_storm:hardened_flesh_block"
}
pub fn arena_layout_from_tag(tags:&[String])->u8{
    if tags.iter().any(|t|t=="ws_layout_3"){3}else if tags.iter().any(|t|t=="ws_layout_2"){2}else{1}
}
pub fn arena_layout_version(value:i32)->u8{match value{2=>2,3=>3,_=>1}}
/// Original deterministic peripheral formations for newly allocated encounters only.
/// Keep the approach, core ring, and entry square clear, with walkable gaps around cover.
pub fn arena_cover_blocks(arena:[i32;2],layout:u8)->Vec<([i32;3],u8)>{
    if layout!=3{return Vec::new()}
    let mut blocks=Vec::new();
    for (i,(x,z)) in [(-8i32,14i32),(24,14),(-7,26),(23,26),(0,34),(16,34),(8,36)].into_iter().enumerate(){
        let [dx,dz]=arena_feature_offset(arena,layout,30+i as u32);
        let (x,z)=(x+dx,z+dz);
        let seed=arena_seed(arena,60+i as u32);
        let height=2+(seed%3) as i32;
        let sx=if x<8{-1}else{1};
        let safe=|x:i32,z:i32|{
            arena_column(arena,layout,x,z).is_some_and(|(d,top)|d<0.78&&top>=136)
                && hypot2((x-8) as f64,(z-8) as f64)>=14.
                && hypot2((x-8) as f64,(z-26) as f64)>=5.
                && !((x-8).abs()<=3&&(6..=30).contains(&z))
        };
        if !safe(x,z)||!safe(x+sx,z)||!safe(x,z+1){continue}
        for y in 128..128+height{blocks.push(([x,y,z],if y%2==0{0}else{1}));}
        for y in 128..128+height-1{blocks.push(([x+sx,y,z],2));}
        blocks.push(([x,128,z+1],0));
        // Low lighting/visual landmarks without altering the legacy podium or inventing assets.
        if i%2==0{blocks.push(([x,128+height,z],4));}
        else{blocks.push(([x+sx,128+height-1,z],5));}
    }
    dedup_last(blocks).into_iter().collect()
}
/// Try the original point first. Alternative ring positions keep a blocked spawn from
/// permanently stopping a wave. All candidate positions still need host collision checks.
pub fn core_spawn_candidates(center:[f64;3],angle:f64,radius:f64)->Vec<[i32;2]>{
    if !center.iter().all(|v|v.is_finite())||!angle.is_finite()||!radius.is_finite(){return Vec::new()}
    let mut out=Vec::new();
    let mut add=|a:f64,r:f64|{
        let p=[(center[0]+a.cos()*r).floor() as i32,(center[2]+a.sin()*r).floor() as i32];
        if !out.contains(&p){out.push(p);}
    };
    add(angle,radius);
    for r in [radius.max(8.),10.,12.]{
        for n in [0,1,-1,2,-2,3,-3,4]{add(angle+n as f64*std::f64::consts::FRAC_PI_4,r);}
    }
    out
}
/// Only confirmed absence counts. An unsuccessful scan or unloaded encounter resets
/// the grace period; a persisted defeat never requests a replacement.
pub fn core_symbiont_recovery(missing:u16,spawned:bool,defeated:bool,confirmed_absent:bool)->(u16,bool){
    if defeated||!confirmed_absent{return (0,false)}
    if !spawned{return (0,true)}
    let next=missing.saturating_add(20).min(200);
    (next,next>=200)
}
pub fn pearl_launch_velocity(yaw:f64,pitch:f64)->Option<[f64;3]>{
    if !yaw.is_finite()||!pitch.is_finite(){return None}
    let (y,p)=(yaw.to_radians(),pitch.clamp(-90.,90.).to_radians());
    Some([-y.sin()*p.cos()*3.1,-p.sin()*3.1,y.cos()*p.cos()*3.1])
}
/// The closest point on a segment joining two actual projectile observations.
pub fn pearl_crosses_opening(anchor:[f64;3],from:[f64;3],to:[f64;3])->bool{
    if !anchor.iter().chain(from.iter()).chain(to.iter()).all(|v|v.is_finite()){return false}
    let d: [f64;3]=std::array::from_fn(|i|to[i]-from[i]);
    let len=d.iter().map(|v|v*v).sum::<f64>();
    if len>64.0{return bowels_entry_near(anchor,to)} // teleport/discontinuity, not a physical segment
    let t=if len<1e-9{0.}else{(0..3).map(|i|(anchor[i]-from[i])*d[i]).sum::<f64>()/len};
    let p=std::array::from_fn(|i|from[i]+d[i]*t.clamp(0.,1.));
    bowels_entry_near(anchor,p)
}
/// Telegraph and sweep pulses for the existing defensive arena.
pub fn core_defense_pulse(wave:u8,ready:bool,now:u64)->u8{
    if ready||!(1..=2).contains(&wave){return 0}
    let cycle=if wave==1{100}else{80};
    match now%cycle{0=>1,15=>2,_=>0}
}
pub fn core_defense_push(center:[f64;3],p:[f64;3])->Option<[f64;3]>{
    if !center.iter().chain(p.iter()).all(|v|v.is_finite()){return None}
    let dx=p[0]-center[0];let dz=p[2]-center[2];let d=hypot2(dx,dz);
    if d>7.0||p[1]<center[1]-8.0||p[1]>center[1]+5.0{return None}
    if d<0.001{Some([0.9,0.42,0.0])}else{Some([dx/d*0.9,0.42,dz/d*0.9])}
}
/// Inspect at most the original bounded queue length; refused work rotates instead of blocking.
pub fn bounded_retry_queue<T>(queue:&mut std::collections::VecDeque<T>,budget:usize,mut accept:impl FnMut(&T)->bool){
    for _ in 0..budget.min(queue.len()){
        let Some(item)=queue.pop_front()else{break};
        if !accept(&item){queue.push_back(item);}
    }
}
pub fn startup_age(hp: f32, base: f32, ticks: u64) -> u64 {
    (((hp - 1.0) / (base - 1.0)).clamp(0.0, 1.0) * ticks as f32).round() as u64
}
pub fn in_range(center: [f64; 3], entity: [f64; 3], radius: f64) -> bool {
    center.iter().zip(entity).map(|(a,b)| (a-b).powi(2)).sum::<f64>() <= radius * radius
}
pub fn in_blast_range(center: [f64; 3], entity: [f64; 3]) -> bool {
    in_range(center, entity, 128.0)
}
pub const RECOVERY_TICKS: u32 = 36000;
pub const FORMIDI_FUSE: u32 = 600;
pub const SUPER_TNT_FUSE: u32 = 80;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BombFuse { pub formidi: bool, pub remaining: u32 }
impl BombFuse {
    pub fn new(formidi: bool) -> Self {
        Self { formidi, remaining: if formidi { FORMIDI_FUSE } else { SUPER_TNT_FUSE } }
    }
    pub fn restore(formidi: bool, remaining: u32) -> Self {
        Self { formidi, remaining: remaining.min(Self::new(formidi).remaining) }
    }
    pub fn tick(&mut self) { self.remaining = self.remaining.saturating_sub(1); }
    pub fn seconds_left(self) -> u32 { self.remaining.div_ceil(20) }
    pub fn pulse_interval(self) -> u32 {
        match self.remaining { 0..=60 => 10, 61..=200 => 20, _ => 40 }
    }
}
/// Cosmetic fuse progression, independent of the existing game fuse.
#[derive(Clone, Copy, Debug)]
pub struct BombVisual { pub interval:u32, pub orbit_radius:f64, pub spokes:usize, pub sparks:i32, pub scale:f32 }
pub fn bomb_visual(remaining:u32)->BombVisual {
    let charge=1.0-remaining.min(FORMIDI_FUSE) as f64/FORMIDI_FUSE as f64;
    let (interval,spokes,sparks)=match remaining { 0..=40=>(2,16,20), 41..=120=>(4,12,12), 121..=300=>(6,10,8), _=>(10,8,5) };
    BombVisual{interval,spokes,sparks,orbit_radius:0.7+charge*1.9,scale:(0.8+charge*2.5) as f32}
}
pub fn bomb_orbit(center:[f64;3],phase:f64,index:usize,spokes:usize,radius:f64)->[f64;3] {
    let a=phase+std::f64::consts::TAU*index as f64/spokes.max(1) as f64;
    [center[0]+a.cos()*radius,center[1]+(a*2.0+phase).sin()*radius*0.24,center[2]+a.sin()*radius]
}
pub fn mass_debris_velocity(index:usize,count:usize,seed:u64)->([f64;3],f32) {
    let a=(index as f64+((seed%101)as f64/101.0))*std::f64::consts::TAU/count.max(1)as f64;
    let fan=0.32+((index*37+seed as usize%83)%89)as f64/89.0*0.68;
    ([a.cos()*fan,0.22+(index%5)as f64*0.12,a.sin()*fan],(1.0+(index%5)as f32*0.45).min(2.8))
}
pub fn mass_debris_step(velocity:[f64;3])->[f64;3] {
    [velocity[0]*0.96,(velocity[1]-0.075).max(-1.5),velocity[2]*0.96]
}
#[cfg(test)] mod bomb_visual_tests{
    use super::*;
    #[test] fn fuse_vfx_escalate_without_changing_fuse(){
        let start=bomb_visual(FORMIDI_FUSE);let near=bomb_visual(20);
        assert!(near.interval<start.interval&&near.spokes>start.spokes&&near.sparks>start.sparks&&near.orbit_radius>start.orbit_radius);
        assert_eq!(BombFuse::new(true).remaining,FORMIDI_FUSE);
    }
    #[test] fn orbit_points_are_radial_and_finite(){
        let c=[5.,8.,-2.]; for i in 0..16{let p=bomb_orbit(c,0.37,i,16,2.1);let r=((p[0]-c[0]).powi(2)+(p[2]-c[2]).powi(2)).sqrt();assert!((r-2.1).abs()<1e-9&&p.iter().all(|v|v.is_finite()));}
    }
    #[test] fn mass_debris_spreads_and_falls_without_runaway_acceleration(){
        let (mut v,scale)=mass_debris_velocity(3,36,51);assert!(v[1]>0.&&scale>=1.); let x=v[0].abs();for _ in 0..180{v=mass_debris_step(v);}assert_eq!(v[1],-1.5);assert!(v[0].abs()<x && v.iter().all(|x|x.is_finite()));
    }
}
pub fn dismantled_descent(y: f64, ground: i32) -> f64 {
    if !y.is_finite() || ground <= -64 { return y; }
    let target = ground as f64 + 2.0;
    if y > target { (y - 0.75).max(target) } else { y }
}
/// Persistent collapse time. The visual stages and duration already existed in
/// the mod; this makes them resumable rather than restarting on entity adoption.
pub const COLLAPSE_TICKS: u64 = 360;
pub const COLLAPSE_TAG: &str = "ws_collapse_";
pub fn collapse_stage(ticks: u64) -> u8 {
    match ticks { 0..=239 => 13, 240..=299 => 14, _ => 16 }
}
pub fn collapse_checkpoint(tags: &[String]) -> Option<u64> {
    // A tag replacement is add-before-remove. If both survive, the newer
    // checkpoint is the greater one. Reject malformed / out-of-range data.
    tags.iter().filter_map(|t| t.strip_prefix(COLLAPSE_TAG)?.parse::<u64>().ok())
        .filter(|&t| t <= COLLAPSE_TICKS).max()
}
pub fn collapse_health_fraction(ticks: u64) -> f32 {
    (COLLAPSE_TICKS.saturating_sub(ticks) as f32 / COLLAPSE_TICKS as f32).clamp(0.0, 1.0)
}
pub fn collapse_descent(y: f64, ground: Option<i32>, ticks: u64) -> f64 {
    let Some(g) = ground.filter(|&g| g >= -64) else { return y };
    if !y.is_finite() { return y }
    let target = g as f64 + 2.0;
    let speed = 0.3 + (1.0 - collapse_health_fraction(ticks) as f64) * 0.75;
    if y > target { (y - speed).max(target) } else { y }
}
/// (body scale, roll degrees, debris opacity). Original adaptation using the
/// provided models: ease into a settled, progressively smaller collapse pose.
pub fn collapse_pose(ticks: u64) -> (f32, f32, f32) {
    let progress = 1.0 - collapse_health_fraction(ticks);
    let eased = progress * progress * (3.0 - 2.0 * progress);
    (1.0 - 0.68 * eased, 32.0 * eased, (1.0 - progress).powi(2))
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VictoryStatus { CoreDestroyed, Retired }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VictoryRecord { pub owner: u128, pub status: VictoryStatus }
pub const VICTORY_HISTORY_LIMIT: usize = 64;
impl VictoryRecord {
    pub fn encode(self) -> String {
        format!("{:032x}_{}", self.owner, if self.status == VictoryStatus::Retired { 1 } else { 0 })
    }
    pub fn decode(s: &str) -> Option<Self> {
        let (owner, state) = s.split_once('_')?;
        if owner.len() != 32 { return None }
        let owner = u128::from_str_radix(owner, 16).ok()?;
        if owner == 0 { return None }
        let status = match state { "0" => VictoryStatus::CoreDestroyed, "1" => VictoryStatus::Retired, _ => return None };
        Some(Self { owner, status })
    }
}
/// Keep the most recent completed groups, with terminal retirement winning
/// over older pending records. This bounds saved data on long-lived worlds.
pub fn merge_victory(records: &mut Vec<VictoryRecord>, mut value: VictoryRecord) {
    if value.owner == 0 { return }
    if let Some(i) = records.iter().position(|r| r.owner == value.owner) {
        let old = records.remove(i);
        if old.status == VictoryStatus::Retired { value.status = VictoryStatus::Retired }
    }
    records.push(value);
    if records.len() > VICTORY_HISTORY_LIMIT {
        records.drain(..records.len() - VICTORY_HISTORY_LIMIT);
    }
}
pub fn can_dismantle(stage: u8, dying: bool, recovery: u32) -> bool {
    stage == 12 && !dying && recovery == 0
}
pub fn can_evolve(stage: u8, count: u8, recovery: u32) -> bool {
    stage.saturating_add(1) < count && stage != 12 && recovery == 0
}
pub fn recovery_step(remaining: u32, nearby: bool) -> u32 {
    if nearby && remaining < RECOVERY_TICKS - 200 { 0 } else { remaining.saturating_sub(1) }
}
pub fn stale_sync(now: u64, last: u64) -> bool { now.saturating_sub(last) > 100 }
pub const INVENTORY_FUSE_TICKS: u32 = 12000;
pub fn inventory_fuse_step(saved: Option<u32>) -> u32 {
    saved.map(|v| v.min(INVENTORY_FUSE_TICKS).saturating_sub(20)).unwrap_or(INVENTORY_FUSE_TICKS)
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FragmentIdentity { pub group: u128, pub role: u8 }
impl FragmentIdentity {
    pub fn new(group: u128, role: u8) -> Option<Self> {
        (group != 0 && role < 2).then_some(Self { group, role })
    }
}
/// Stable planar distance without a platform-specific libm `hypot` import.
/// The installed iOS WASM std contract did not include that extra symbol in the original mod.
pub fn hypot2(x:f64,y:f64)->f64{
    let (a,b)=(x.abs(),y.abs());
    if a.is_infinite()||b.is_infinite(){return f64::INFINITY}
    if a.is_nan()||b.is_nan(){return f64::NAN}
    let hi=a.max(b);if hi==0.{return 0.}
    let r=a.min(b)/hi;hi*(1.+r*r).sqrt()
}
pub fn distance_sq(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter().zip(b).map(|(x,y)| (x-y).powi(2)).sum()
}
pub fn fragment_spawn_offset(role: u8, yaw: f64) -> [f64; 3] {
    let a = yaw.to_radians();
    let side = if role == 0 { -24.0 } else { 24.0 };
    [side*a.cos(), 6.0, side*a.sin()]
}
pub fn fragment_motion(pos: [f64; 3], parent: [f64; 3], yaw: f64, role: u8) -> [f64; 3] {
    if !yaw.is_finite() || pos.iter().chain(parent.iter()).any(|x| !x.is_finite()) { return [0.0; 3]; }
    let offset = fragment_spawn_offset(role,yaw);
    let desired = [parent[0]+offset[0], (parent[1]+offset[1]).clamp(-60.0,310.0), parent[2]+offset[2]];
    let dx = desired[0]-pos[0];
    let dz = desired[2]-pos[2];
    if distance_sq(pos,desired) > 128.0*128.0 { return [dx,desired[1]-pos[1],dz]; }
    let scale = (1.2/hypot2(dx,dz).max(1.2)).min(1.0);
    [dx*scale, (desired[1]-pos[1]).clamp(-0.65,0.65), dz*scale]
}
/// Server-side tapered beam geometry. The cutoff is the first solid collision.
#[derive(Clone, Copy, Debug)]
pub struct Beam { pub origin: [f64; 3], pub dir: [f64; 3], pub length: f64 }
impl Beam {
    pub fn toward(origin: [f64; 3], target: [f64; 3], max_len: f64) -> Option<Self> {
        let v = std::array::from_fn::<_, 3, _>(|i| target[i]-origin[i]);
        let d = distance_sq(origin,target).sqrt();
        if !d.is_finite() || d < 0.001 || !max_len.is_finite() || max_len <= 0.0 { return None; }
        Some(Self { origin, dir: v.map(|x| x/d), length: max_len })
    }
    pub fn endpoint(self) -> [f64; 3] { std::array::from_fn(|i| self.origin[i]+self.dir[i]*self.length) }
    pub fn truncate(&mut self, hit: [f64; 3]) { self.length = self.length.min(distance_sq(self.origin,hit).sqrt()); }
    pub fn contains(self, p: [f64; 3]) -> bool {
        let v = std::array::from_fn::<_, 3, _>(|i| p[i]-self.origin[i]);
        let along = v.iter().zip(self.dir).map(|(a,b)| a*b).sum::<f64>();
        if !along.is_finite() || along < 0.0 || along > self.length { return false; }
        let radial_sq = v.iter().zip(self.dir).map(|(a,b)| (a-b*along).powi(2)).sum::<f64>();
        let radius = (1.68 + along*0.056).min(6.0);
        radial_sq <= radius*radius
    }
}
/// Periodic instability after each quarter of the parent's core is lost.
pub fn fragment_unstable(core_hp: Option<f32>, now: u64, role: u8) -> bool {
    let Some(hp) = core_hp.filter(|v| v.is_finite() && *v > 0.0 && *v <= 75.0) else { return false; };
    let window = if hp <= 25.0 { 80 } else if hp <= 50.0 { 60 } else { 40 };
    (now + u64::from(role)*100) % 200 < window
}
pub fn pull_velocity(p: [f64; 3], target: [f64; 3], speed: f64) -> [f64; 3] {
    let d = distance_sq(p,target).sqrt();
    if !d.is_finite() || d < 0.001 { return [0.0;3]; }
    std::array::from_fn(|i| (target[i]-p[i])/d*speed.min(d))
}
/// The original v3.5 item absorption and v4.2 small-slime tornado use
/// inward spirals while preserving the existing NCLR pull-speed budget.
/// The original published notes do not expose the exact curve constants.
pub fn tracked_absorption_velocity(p:[f64;3],target:[f64;3],speed:f64)->[f64;3]{
    let d=std::array::from_fn::<_,3,_>(|i|target[i]-p[i]);
    let dist=d.iter().map(|v|v*v).sum::<f64>().sqrt();
    if !dist.is_finite()||dist<0.001||!speed.is_finite()||speed<=0.{return [0.;3]}
    if dist<3.0{return pull_velocity(p,target,speed)}
    let horizontal=hypot2(d[0],d[2]);
    let swirl=(horizontal/12.0).clamp(0.,1.)*0.60;
    let v=[d[0]+d[2]*swirl,d[1],d[2]-d[0]*swirl];
    let norm=v.iter().map(|x|x*x).sum::<f64>().sqrt();
    v.map(|x|x/norm*speed.min(dist))
}
/// Use registry IDs and live dimensions, not translated/custom names. The
/// vanilla size-one slime family is below 0.75 on both axes (larger sizes
/// use the normal beam path rather than automatic mass suction).
pub fn tracked_small_slime(id:&str,dimensions:Option<[f64;2]>)->bool{
    matches!(id,"minecraft:slime"|"minecraft:magma_cube") && dimensions.is_some_and(|d|d.iter().all(|v|v.is_finite()&&*v>0.&&*v<0.75))
}
/// Original 3.5 hunchback water-mob exclusion and 3.5.1 armor-stand exclusion.
pub fn storm_ignores_mob(id:&str,phase:u8)->bool{
    id=="minecraft:armor_stand" || (phase<=3&&matches!(id,
        "minecraft:cod"|"minecraft:salmon"|"minecraft:pufferfish"|"minecraft:tropical_fish"|"minecraft:tadpole"|"minecraft:squid"|"minecraft:glow_squid"))
}
#[test]fn tracked_tornado_converges_respects_speed_and_registry_identity(){
    let t=[0.,30.,0.];let mut p=[40.,4.,10.];let mut swept=0.;
    for _ in 0..180 {let v=tracked_absorption_velocity(p,t,0.5);let before=distance_sq(p,t);swept+=(p[0]*v[2]-p[2]*v[0]).abs();assert!(v.iter().map(|x|x*x).sum::<f64>().sqrt()<=0.500001);p=std::array::from_fn(|i|p[i]+v[i]);assert!(distance_sq(p,t)<=before+1e-9);}
    assert!(swept>10.&&distance_sq(p,t)<0.01);assert_eq!(tracked_absorption_velocity([f64::NAN,0.,0.],t,0.5),[0.;3]);
    assert_eq!(tracked_absorption_velocity([0.,29.,0.],t,0.5),[0.,0.5,0.]);
    assert!(tracked_small_slime("minecraft:slime",Some([0.52,0.52])));assert!(tracked_small_slime("minecraft:magma_cube",Some([0.52,0.52])));
    assert!(!tracked_small_slime("minecraft:slime",Some([1.04,1.04])));assert!(!tracked_small_slime("minecraft:slime",None));assert!(!tracked_small_slime("minecraft:pig",Some([0.5,0.5])));
    for kind in ["minecraft:cod","minecraft:salmon","minecraft:pufferfish","minecraft:tropical_fish","minecraft:tadpole","minecraft:squid","minecraft:glow_squid"]{assert!(storm_ignores_mob(kind,3));assert!(!storm_ignores_mob(kind,4));}
    assert!(storm_ignores_mob("minecraft:armor_stand",7));assert!(!storm_ignores_mob("minecraft:zombie",2));assert!(!storm_ignores_mob("minecraft:item",2));
}
/// Each flying cluster has its own loaded lifetime, not the storm's age.
/// The port's existing speed cap is preserved. Ground clusters curve around
/// the absorption point; head clusters remain in their individual beam.
#[cfg(test)]
pub fn cluster_pull_delta(p:[f64;3],target:[f64;3],elapsed:u16,dt:u8,head:bool)->[f64;3]{cluster_pull_delta_with(p,target,elapsed,dt,head,1.,false)}
pub fn cluster_pull_delta_with(p:[f64;3],target:[f64;3],elapsed:u16,dt:u8,head:bool,multiplier:f64,reverse:bool)->[f64;3]{
    let d=std::array::from_fn::<_,3,_>(|i|target[i]-p[i]);
    let dist=d.iter().map(|x|x*x).sum::<f64>().sqrt();
    if !dist.is_finite()||dist<0.001{return [0.;3]}
    let multiplier=if multiplier.is_finite()&&(0.1..=10.0).contains(&multiplier){multiplier}else{1.};
    let speed=(0.3125+f64::from(elapsed)*0.005).min(0.55)*multiplier;
    let step=(speed*f64::from(dt.clamp(1,2))).min(dist);
    if head||dist<3.0{return pull_velocity(p,target,step)}
    let horizontal=(d[0]*d[0]+d[2]*d[2]).sqrt();
    let spiral=(horizontal/12.0).clamp(0.0,1.0)*0.60*if reverse{-1.}else{1.};
    // Tangent is perpendicular to the attraction vector. Normalizing the
    // result keeps the total per-tick travel bounded, with inward progress.
    let v=[d[0]+d[2]*spiral,d[1],d[2]-d[0]*spiral];
    let norm=v.iter().map(|x|x*x).sum::<f64>().sqrt();
    v.map(|x|x/norm*step)
}
/// Level.is_loaded rejects Y outside build bounds even when that X/Z
/// chunk is held. Floating cosmetics can be higher than the build limit.
pub fn cluster_probe_cell(pos:[f64;3],bounds:Option<(i32,i32)>)->Option<[i32;3]>{
    if !pos.iter().all(|x|x.is_finite()){return None}
    let mut cell=pos.map(|x|x.floor() as i32);
    if let Some((min,height))=bounds{
        let max=min.checked_add(height)?.checked_sub(1)?;
        if max<min{return None}
        cell[1]=cell[1].clamp(min,max);
    }
    Some(cell)
}
pub const CLUSTER_FALL_LIMIT:u16=140;
#[derive(Clone,Copy,Debug,PartialEq)]
pub enum ClusterMotion{
    Pulling{elapsed:u16,last:[f64;3]},
    Falling{elapsed:u16,velocity:[f64;3]},
}
impl ClusterMotion{
    pub fn new()->Self{Self::Pulling{elapsed:0,last:[0.;3]}}
    pub fn pulling(self)->bool{matches!(self,Self::Pulling{..})}
    #[cfg(test)]
    pub fn pull(self,p:[f64;3],target:[f64;3],head:bool,dt:u8)->Option<([f64;3],Self)>{self.pull_with(p,target,head,dt,1.,false)}
    pub fn pull_with(self,p:[f64;3],target:[f64;3],head:bool,dt:u8,multiplier:f64,reverse:bool)->Option<([f64;3],Self)>{
        let Self::Pulling{elapsed,..}=self else{return None};
        let dt=dt.clamp(1,2);
        let delta=cluster_pull_delta_with(p,target,elapsed,dt,head,multiplier,reverse);
        Some((delta,Self::Pulling{elapsed:elapsed.saturating_add(u16::from(dt)),last:delta.map(|x|x/f64::from(dt))}))
    }
    /// One-way release. Do not resurrect / restart a detached group just
    /// because a death animation or an explosion is processed again.
    pub fn release(self)->Self{
        match self{
            Self::Pulling{last,..}=>Self::Falling{elapsed:0,velocity:[last[0]*0.55,last[1].min(0.08),last[2]*0.55]},
            falling=>falling,
        }
    }
    pub fn fall(self)->Option<([f64;3],Self)>{
        let Self::Falling{elapsed,velocity}=self else{return None};
        if elapsed>=CLUSTER_FALL_LIMIT{return None}
        let v=mass_debris_step(velocity);
        Some((v,Self::Falling{elapsed:elapsed.saturating_add(1),velocity:v}))
    }
}
#[cfg(test)] mod cluster_motion_tests{
    use super::*;
    #[test]fn newly_spawned_clusters_accelerate_independently(){
        let p=[0.;3];let t=[0.,0.,200.];
        let (a,m)=ClusterMotion::new().pull(p,t,true,1).unwrap();
        let (b,_)=m.pull(p,t,true,1).unwrap();
        assert_eq!(a,[0.,0.,0.3125]);assert!(b[2]>a[2]);
        assert_eq!(cluster_pull_delta(p,t,200,1,true),[0.,0.,0.55]);
        assert_eq!(cluster_pull_delta(p,t,200,2,true),[0.,0.,1.1]);
    }
    #[test]fn ground_clusters_spiral_inward_head_clusters_travel_straight(){
        let target=[0.;3];let mut p=[80.,15.,0.];let d=cluster_pull_delta(p,target,0,1,false);
        assert!(d[2]>0.0&&d[0]<0.0);
        assert_eq!(cluster_pull_delta(p,target,0,1,true)[2],0.0);
        for tick in 0..400{
            let next=cluster_pull_delta(p,target,tick,1,false);
            let q=std::array::from_fn(|i|p[i]+next[i]);
            assert!(distance_sq(q,target)<=distance_sq(p,target)+1e-9);
            p=q;
        }
        assert!(distance_sq(p,target)<0.001);
        assert_eq!(cluster_pull_delta([f64::NAN,0.,0.],target,0,1,false),[0.;3]);
    }
    #[test]fn source_pull_modifier_and_mirrored_tangent_are_bounded(){
        let p=[80.,15.,0.];let t=[0.;3];
        let a=cluster_pull_delta_with(p,t,200,2,false,10.,false);
        let b=cluster_pull_delta_with(p,t,200,2,false,10.,true);
        assert_eq!(a[0],b[0]);assert_eq!(a[1],b[1]);assert_eq!(a[2],-b[2]);assert!(a[2]>0.);
        assert!((a.iter().map(|x|x*x).sum::<f64>().sqrt()-11.).abs()<1e-9);
        for multiplier in [0.1,1.,3.14159,10.] {for reverse in [false,true] {
            let mut pos=p;
            for age in 0..3000 {let d=cluster_pull_delta_with(pos,t,age,2,false,multiplier,reverse);
                let q=std::array::from_fn(|i|pos[i]+d[i]);assert!(distance_sq(q,t)<=distance_sq(pos,t)+1e-9);pos=q;}
            assert!(distance_sq(pos,t)<0.001);
        }}
        assert_eq!(cluster_pull_delta_with([0.;3],[0.,0.,100.],200,1,true,2.,true),[0.,0.,1.1]);
        assert_eq!(cluster_pull_delta_with([0.;3],[0.,0.,100.],200,1,true,f64::NAN,false),[0.,0.,0.55]);
        let (_,m)=ClusterMotion::new().pull_with(p,t,false,1,2.,true).unwrap();
        assert!(!m.release().pulling());assert!(m.release().pull_with(p,t,false,1,2.,true).is_none());
    }
    #[test]fn chunk_probe_keeps_flying_cosmetics_above_build_height(){
        assert_eq!(cluster_probe_cell([2.5,361.0,-4.1],Some((-64,384))),Some([2,319,-5]));
        assert_eq!(cluster_probe_cell([0.,-70.,0.],Some((-64,384))),Some([0,-64,0]));
        assert_eq!(cluster_probe_cell([0.,0.,0.],Some((0,0))),None);
        assert!(cluster_probe_cell([0.,f64::NAN,0.],None).is_none());
    }
    #[test]fn release_is_one_way_and_falling_expires_without_another_pull(){
        let (_,m)=ClusterMotion::new().pull([0.;3],[30.,40.,0.],false,1).unwrap();
        let mut m=m.release();assert_eq!(m,m.release());assert!(!m.pulling());
        assert!(m.pull([0.;3],[0.,40.,0.],true,1).is_none());
        let mut last=[0.;3];
        for _ in 0..CLUSTER_FALL_LIMIT{let(v,n)=m.fall().unwrap();last=v;m=n;assert_eq!(m,m.release());}
        assert_eq!(last[1],-1.5);assert!(m.fall().is_none());
    }
}
/// Elapsed loaded seconds, not per-storm calls. Saved on player or entity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sickness {
    pub exposure: u32, pub incubation: u32, pub loss: u32, pub pulse: u32, pub immunity: u32, pub base: f64,
}
impl Sickness {
    pub fn new(base: f64) -> Self {
        Self { exposure:0,incubation:0,loss:0,pulse:0,immunity:0,base: if base.is_finite() && base>=1.0 {base.min(1024.0)}else{20.0} }
    }
    pub fn active(self) -> bool { self.incubation >= 720 }
    pub fn pending(self) -> bool { self.exposure>0 || self.incubation>0 || self.immunity>0 || self.loss>0 }
    pub fn advance(&mut self, dt: u32, near: bool, player: bool, acquire:bool) {
        let dt=dt.min(5);
        if self.immunity>0 { self.immunity=self.immunity.saturating_sub(dt); return; }
        let required=if player {600}else{420};
        if self.exposure<required {
            self.exposure=if near && acquire {self.exposure.saturating_add(dt).min(required)}else{self.exposure.saturating_sub(dt)};
            return;
        }
        if !self.active() { self.incubation=self.incubation.saturating_add(dt).min(720); return; }
        self.pulse=self.pulse.saturating_add(dt);
        if self.pulse>=360 { self.pulse-=360; self.loss=self.loss.saturating_add(1).min(1024); }
    }
    pub fn infect_from_pickups(&mut self, player:bool, acquire:bool)->bool {
        let required=if player{600}else{420};
        if !acquire||self.immunity>0||self.active()||self.exposure>=required{return false}
        self.exposure=required;
        true
    }
    pub fn cure(&mut self) { *self=Self::new(self.base); self.immunity=100; }
    pub fn target_health(self) -> f64 { (self.base-self.loss as f64).max(1.0) }
    pub fn lethal(self) -> bool { self.active() && self.loss as f64>=self.base }
    pub fn encode(self) -> String { format!("{}_{}_{}_{}_{}_{:016x}",self.exposure,self.incubation,self.loss,self.pulse,self.immunity,self.base.to_bits()) }
    pub fn decode(value: &str) -> Option<Self> {
        let mut v=value.split('_');
        let s=Self{exposure:v.next()?.parse::<u32>().ok()?.min(600),incubation:v.next()?.parse::<u32>().ok()?.min(720),loss:v.next()?.parse::<u32>().ok()?.min(1024),pulse:v.next()?.parse::<u32>().ok()?.min(359),immunity:v.next()?.parse::<u32>().ok()?.min(100),base:f64::from_bits(u64::from_str_radix(v.next()?,16).ok()?)};
        (v.next().is_none() && s.base.is_finite() && (1.0..=1024.0).contains(&s.base)).then_some(s)
    }
}
pub fn sickness_near(a:[f64;3],b:[f64;3],radius:f64)->bool {
    (a[0]-b[0]).powi(2)+(a[2]-b[2]).powi(2)<=radius*radius
}
pub fn sickness_immune(kind:&str)->bool {
    matches!(kind,"minecraft:ender_dragon"|"minecraft:enderman"|"minecraft:slime"|"minecraft:magma_cube"|"minecraft:wither"|"minecraft:wither_skeleton"|"minecraft:armor_stand")
        || kind.starts_with("wither_storm:")
}
pub fn sickened_kind(kind:&str)->bool {
    matches!(kind,"minecraft:zombie"|"minecraft:skeleton"|"minecraft:spider"|"minecraft:creeper"|"minecraft:cow"|"minecraft:pig"|"minecraft:chicken"|"minecraft:villager"|"minecraft:zombie_villager"|"minecraft:pillager"|"minecraft:vindicator"|"minecraft:iron_golem"|"minecraft:snow_golem"|"minecraft:mooshroom"|"minecraft:bee"|"minecraft:cat"|"minecraft:wolf"|"minecraft:parrot"|"minecraft:phantom")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn startup_resumes_from_saved_health() {
        assert_eq!(startup_age(1.,400.,1000),0);
        assert_eq!(startup_age(200.5,400.,1000),500);
        assert_eq!(startup_age(400.,400.,1000),1000);
    }
    #[test] fn bomb_does_not_damage_far_away_storm() {
        assert!(in_blast_range([0.,0.,0.],[0.,128.,0.]));
        assert!(!in_blast_range([0.,0.,0.],[80.,80.,80.]));
    }
    #[test] fn dismantled_form_can_resume_after_grace_or_timeout() {
        assert_eq!(recovery_step(36000,true),35999);
        assert_eq!(recovery_step(35799,true),0);
        assert_eq!(recovery_step(1,false),0);
    }
    #[test] fn fuse_runs_for_exact_ticks_and_never_underflows() {
        let mut f = BombFuse::new(true);
        assert_eq!(f.seconds_left(), 30);
        for _ in 0..599 { f.tick(); }
        assert_eq!(f.remaining, 1);
        assert_eq!(f.seconds_left(), 1);
        f.tick(); f.tick(); assert_eq!(f.remaining, 0);
        assert_eq!(BombFuse::new(false).remaining, 80);
    }
    #[test] fn fuse_checkpoint_round_trip_and_pulses_accelerate() {
        assert_eq!(BombFuse::restore(true, 271).remaining, 271);
        assert_eq!(BombFuse::restore(false, 600).remaining, SUPER_TNT_FUSE);
        assert_eq!(BombFuse::restore(true, 0).remaining, 0);
        assert!(BombFuse::restore(true, 10).pulse_interval() < BombFuse::new(true).pulse_interval());
    }
    #[test] fn dismantled_form_descends_without_overshooting_or_rising() {
        assert_eq!(dismantled_descent(90.0, 64), 89.25);
        assert_eq!(dismantled_descent(66.2, 64), 66.0);
        assert_eq!(dismantled_descent(65.0, 64), 65.0);
        assert_eq!(dismantled_descent(90.0, -64), 90.0);
    }
    #[test] fn bomb_is_required_to_cross_phase_five_point_five() {
        assert!(can_evolve(11,17,0)); assert!(!can_evolve(12,17,0));
        assert!(!can_evolve(13,17,1)); assert!(can_evolve(14,17,0));
        assert!(!can_evolve(16,17,0));
        assert!(can_dismantle(12,false,0)); assert!(!can_dismantle(11,false,0));
        assert!(!can_dismantle(14,false,0)); assert!(!can_dismantle(12,true,0));
        assert!(!can_dismantle(12,false,1));
    }
    #[test] fn inventory_timer_initializes_and_reaches_ejection_boundary() {
        assert_eq!(inventory_fuse_step(None),12000);
        let mut ticks = 12000;
        for _ in 0..570 { ticks = inventory_fuse_step(Some(ticks)); }
        assert_eq!(ticks, FORMIDI_FUSE);
        assert_eq!(inventory_fuse_step(Some(3)),0);
        assert_eq!(inventory_fuse_step(Some(u32::MAX)),11980);
    }
    #[test] fn fragment_identity_distinguishes_groups_and_roles() {
        assert_ne!(FragmentIdentity::new(1,0),FragmentIdentity::new(1,1));
        assert_ne!(FragmentIdentity::new(1,0),FragmentIdentity::new(2,0));
        assert_eq!(FragmentIdentity::new(0,0),None);
        assert_eq!(FragmentIdentity::new(1,2),None);
    }
    #[test] fn fragment_spawn_offsets_are_opposed() {
        for yaw in [0.0,90.0,180.0,270.0] {
            let a = fragment_spawn_offset(0,yaw);
            let b = fragment_spawn_offset(1,yaw);
            assert!((a[0]+b[0]).abs()<0.001);
            assert!((a[2]+b[2]).abs()<0.001);
            assert!((a[0].hypot(a[2])-24.0).abs()<0.001);
        }
    }
    #[test] fn fragment_motion_is_bounded_and_seeks_own_side() {
        let a = fragment_motion([0.0;3],[0.0,10.0,0.0],0.0,0);
        let b = fragment_motion([0.0;3],[0.0,10.0,0.0],0.0,1);
        assert_eq!(a,[-1.2,0.65,0.0]);
        assert_eq!(fragment_motion([0.0;3],[200.0,0.0,0.0],0.0,1),[224.0,6.0,0.0]);
        assert_eq!(b,[1.2,0.65,0.0]);
        assert_eq!(fragment_motion([24.0,106.0,0.0],[0.0,100.0,0.0],0.0,1),[0.0;3]);
        assert_eq!(fragment_motion([f64::NAN,0.0,0.0],[0.0;3],0.0,0),[0.0;3]);
    }
    #[test] fn beam_uses_entire_axis_and_respects_obstruction() {
        let mut b = Beam::toward([0.;3],[0.,0.,30.],63.).unwrap();
        assert!(b.contains([0.,0.,5.]));
        assert!(b.contains([1.,0.,30.]));
        assert!(!b.contains([0.,0.,-1.]));
        assert!(!b.contains([9.,0.,30.]));
        b.truncate([0.,0.,12.]);
        assert_eq!(b.endpoint(), [0.,0.,12.]);
        assert!(!b.contains([0.,0.,13.]));
        assert!(Beam::toward([0.;3],[0.;3],63.).is_none());
    }
    #[test] fn damage_windows_increase_and_alternate() {
        assert!(!fragment_unstable(None,0,0));
        assert!(!fragment_unstable(Some(100.),0,0));
        assert!(fragment_unstable(Some(75.),39,0));
        assert!(!fragment_unstable(Some(75.),40,0));
        assert!(fragment_unstable(Some(50.),59,0));
        assert!(fragment_unstable(Some(25.),79,0));
        assert!(fragment_unstable(Some(25.),100,1));
        assert!(!fragment_unstable(Some(25.),0,1));
    }
    #[test] fn pull_velocity_does_not_overshoot() {
        assert_eq!(pull_velocity([0.;3],[0.,0.,0.1],0.2),[0.,0.,0.1]);
        assert_eq!(pull_velocity([0.;3],[0.,0.,5.],0.2),[0.,0.,0.2]);
        assert_eq!(pull_velocity([0.;3],[0.;3],0.2),[0.;3]);
    }
    #[test] fn sickness_exposure_incubation_and_health_loss() {
        let mut s=Sickness::new(20.);
        for _ in 0..599 { s.advance(1,true,true,true); }
        assert_eq!(s.exposure,599); assert!(!s.active());
        s.advance(1,true,true,true);
        for _ in 0..720 {s.advance(1,false,true,true);}
        assert!(s.active()); assert_eq!(s.target_health(),20.);
        for _ in 0..360 {s.advance(1,false,true,true);}
        assert_eq!(s.target_health(),19.);
    }
    #[test] fn sickness_round_trip_cure_and_immunity() {
        let mut s=Sickness::new(40.);s.exposure=420;s.incubation=720;s.loss=7;
        assert_eq!(Sickness::decode(&s.encode()),Some(s));
        assert!(Sickness::decode("0_0_0_0_0_7ff8000000000000").is_none());
        s.cure();assert_eq!(s.target_health(),40.);
        for _ in 0..20{s.advance(5,true,false,true);}
        assert_eq!(s.exposure,0);s.advance(5,true,false,true);assert_eq!(s.exposure,5);
        s.advance(5,false,false,true);assert!(!s.pending());
    }
    #[test] fn sickness_range_ignores_height_and_excludes_immune_mobs() {
        assert!(sickness_near([0.;3],[10.,300.,0.],12.));
        assert!(!sickness_near([0.;3],[13.,0.,0.],12.));
        assert!(sickness_immune("minecraft:enderman"));assert!(sickness_immune("wither_storm:wither_storm"));
        assert!(sickened_kind("minecraft:zombie"));assert!(!sickened_kind("minecraft:wither"));
    }
    #[test] fn sym_checkpoint_round_trip_and_reject_invalid() {
        let c=SymCheckpoint {stage:2,stage_ticks:1200,spells_used:6,spell_cd:220,
            casting:0,cast_left:0,summon_cd:0,summon_left:0,half_limit:false};
        assert_eq!(SymCheckpoint::decode(&c.encode()),Some(c));
        assert!(SymCheckpoint::decode("3_0_0_0_0_0_0_0_0").is_none());
        assert!(SymCheckpoint::decode("2_0_0_0_1_0_0_0_0").is_none());
        assert!(SymCheckpoint::decode("0_0_0_0_0_0_0_0_0_extra").is_none());
    }
    #[test] fn sym_transition_and_owner_isolation() {
        assert!(!sym_should_transition(5,0));
        assert!(!sym_should_transition(6,1));
        assert!(sym_should_transition(6,0));
        assert_ne!(sym_owner_tag(123),sym_owner_tag(124));
        assert_eq!(sym_owner_tag(123),"ws_sym_owner_0000000000000000000000000000007b");
    }
    #[test] fn core_fight_starts_only_on_health_thresholds() {
        let mut c=CoreCheckpoint::initial();
        c.begin(core_wave_for_health(100.));assert!(c.ready);assert_eq!(c.wave,0);
        c.begin(core_wave_for_health(75.));assert!(!c.ready);assert_eq!(c.wave,1);
        c.begin(2);assert_eq!(c.wave,1);
        c.ready=true;c.begin(2);assert_eq!(c.wave,2);assert!(!c.ready);
        assert_eq!(CoreCheckpoint::decode(&c.encode()),Some(c));
        c.ready=true;assert_eq!(CoreCheckpoint::decode(&c.encode()),None);
        c.symbiote_spawned=true;c.symbiote_defeated=true;assert_eq!(CoreCheckpoint::decode(&c.encode()),Some(c));
        c.begin(3);assert_eq!(c.wave,3);
        assert_eq!(core_wave_for_health(25.),3);assert_eq!(core_wave_for_health(0.),0);
    }
    #[test] fn safe_repair_dedup_and_air_only(){
        assert!(repair_can_fill("minecraft:air")&&repair_can_fill("minecraft:cave_air"));
        assert!(!repair_can_fill("minecraft:chest")&&!repair_can_fill("minecraft:water")&&!repair_can_fill("wither_storm:hardened_flesh_block"));
        assert_eq!(dedup_last(vec![([0,0,0],1),([1,0,0],2),([0,0,0],3)]),vec![([0,0,0],3),([1,0,0],2)]);
    }
    #[test] fn ticket_chunks_bounds(){
        assert_eq!(chunk_for_position([-0.1,70.,-16.1]),Some([-1,-2]));
        assert_eq!(chunk_for_position([16.,0.,31.]),Some([1,1]));
        assert_eq!(chunk_neighborhood([0,0]).len(),9);
        assert!(chunk_for_position([f64::NAN,0.,0.]).is_none());
        assert!(chunk_neighborhood([1_874_998,0]).iter().all(|p|valid_chunk(*p)));
    }
    #[test] fn defender_curve_tracks_warning_strike_and_recovery(){
        let idle=defender_curve(0.);assert_eq!(idle[0],[0.,0.15]);assert!((idle[6][1]-3.65).abs()<1e-9);
        let warning=defender_curve(defender_pose_pitch(10,7.));assert!(warning[6][0]< -1.);assert!(warning[6][1]>idle[6][1]);
        for distance in [1.,3.5,7.]{
            let hit=defender_curve(defender_pose_pitch(15,distance));assert!((hit[6][0]-distance).abs()<1e-5);assert!(hit[6][1]<1.);
            assert!(defender_pose_pitch(20,distance)<defender_pose_pitch(15,distance));
        }
        assert_eq!(defender_pose_pitch(25,7.),0.);
        let p=defender_part_centers([100.,128.,200.],90.,65.);
        assert!(p[5][0]<94.&&p[5][2]-200.<1e-8);assert!(p.iter().all(|v|v[1]>=128.));
        for pitch in [-25.,0.,20.,65.,f32::NAN]{
            let c=defender_curve(pitch);
            assert!(c.iter().flatten().all(|v|v.is_finite()));
            assert!(c.windows(2).all(|p|(p[1][0]-p[0][0]).hypot(p[1][1]-p[0][1])<=1.5));
        }
    }
    #[test] fn defender_sweep_uses_segment_boxes_not_empty_space(){
        let p=defender_part_centers([0.;3],0.,65.);
        assert!(defender_parts_intersect(p,[[-0.3,0.,4.7],[0.3,1.8,5.3]]));
        assert!(!defender_parts_intersect(p,[[1.7,0.,4.7],[2.3,1.8,5.3]]));
        assert!(!defender_parts_intersect(p,[[-0.3,4.,4.7],[0.3,5.8,5.3]]));
        assert!(!defender_parts_intersect(p,[[0.,0.,0.],[f64::NAN,1.,1.]]));
    }
    #[test] fn defender_damage_routes_once_per_source(){
        let mut hit=DefenderHit::default();hit.record(4.,5,6,false);hit.record(7.,5,6,false);
        hit.record(3.,5,6,false);hit.record(f32::NAN,0,0,false);assert_eq!(hit.forwarded(),Some(7.));
        hit.record(2.,5,6,true);assert_eq!(hit.forwarded(),None);
        let mut second=DefenderHit::default();second.record(-1.,5,6,false);assert_eq!(second.forwarded(),None);
        second.record(9.,5,6,true);second.record(10.,5,6,false);assert_eq!(second.forwarded(),None);
    }
    #[test] fn defender_part_tags_identify_exact_parent_and_index(){
        let uuid=0x7fabc123456789def;
        for i in 0..DEFENDER_SEGMENTS{assert_eq!(parse_defender_part_tag(&defender_part_tag(uuid,i)),Some((uuid,i)))}
        assert_eq!(parse_defender_part_tag(&defender_part_tag(uuid,DEFENDER_SEGMENTS)),None);
        assert_eq!(parse_defender_part_tag("ws_defense_1_0"),None);
        assert_eq!(parse_defender_part_tag("ws_defense_part_1_0"),None);
    }
    #[test] fn pearl_charge_duration_respects_quick_charge(){
        assert_eq!([0,1,2,3,99].map(pearl_charge_ticks),[25,20,15,10,10]);
    }
    #[test] fn defense_strike_is_fixed_and_dodgeable(){
        let a=defense_aim([0.;3],[5.,0.,0.],1).unwrap();
        assert!(a.push([5.,0.,1.]).is_some());
        assert!(a.push([5.,0.,2.]).is_none());assert!(a.push([-3.,0.,0.]).is_none());
        assert!(a.push([5.,4.,0.]).is_none());assert!(a.push([8.,0.,0.]).is_none());
        let b=defense_aim([0.;3],[5.,0.,0.],2).unwrap();
        assert!(b.push([7.,0.,1.]).is_some());assert!(b.push([0.,0.,0.]).is_none());
        assert!(b.push([5.,0.,3.]).is_none());assert!(b.push([f64::NAN,0.,0.]).is_none());
        assert!(defense_aim([0.;3],[0.,0.,12.],2).is_none());
    }
    #[test] fn layout_two_varies_but_keeps_entry_and_core_clear(){
        let a=[256,512];let b=[512,768];
        let footprint=|arena,layout|(-26..=42).flat_map(move|x|(-18..=50).map(move|z|(x,z)))
            .filter_map(|(x,z)|arena_column(arena,layout,x,z).map(|(_,t)|(x,z,t))).collect::<Vec<_>>();
        assert_eq!(footprint(a,2),footprint(a,2));assert_ne!(footprint(a,2),footprint(b,2));
        assert_eq!(footprint(a,1),footprint(b,1));
        for (x,z) in [(8,16),(8,26),(0,0),(16,16)]{let (d,t)=arena_column(a,2,x,z).unwrap();assert!(d<0.84&&t>=144);}
        assert!(arena_column(a,2,43,16).is_none());
        assert_eq!(arena_column(a,1,8,16),Some((0.,146)));
        assert_eq!(arena_feature_offset(a,1,100),[0,0]);
        assert_eq!(arena_feature_offset(a,2,3),arena_feature_offset(a,2,3));
    }
    #[test] fn arena_layout_is_stable_and_legacy_safe(){
        let a=arena_for_uuid(0x123456789abcdef);let b=arena_for_uuid(0x987654abcdef);
        assert_ne!(a,b);assert_ne!(a,[0,0]);assert_eq!(a,arena_for_uuid(0x123456789abcdef));
        assert!(valid_arena(a)&&valid_arena(b));
        assert_eq!(arena_at([8.5,141.,26.5]),[0,0]);
        assert_eq!(arena_at([a[0] as f64-20.,130.,a[1] as f64+44.]),a);
        assert!(!valid_arena([17,0]));
        assert_eq!(next_arena([262144,262144]),[256,256]);
        assert_ne!(next_arena(a),a);
    }
    #[test] fn pearl_vector_and_swept_entry(){
        let v=pearl_launch_velocity(0.,0.).unwrap();assert!((v[2]-3.1).abs()<1e-9);
        let v=pearl_launch_velocity(90.,0.).unwrap();assert!((v[0]+3.1).abs()<1e-9);
        assert!(pearl_launch_velocity(0.,-90.).unwrap()[1]>3.);
        assert!(pearl_launch_velocity(f64::NAN,0.).is_none());
        assert!(pearl_crosses_opening([0.;3],[-3.9,3.,0.],[3.9,3.,0.]));
        assert!(!pearl_crosses_opening([0.;3],[-3.9,5.,0.],[3.9,5.,0.]));
        assert!(!pearl_crosses_opening([0.;3],[-100.,0.,0.],[100.,0.,0.]));
    }
    #[test] fn core_guard_checkpoint_and_legacy_migration(){
        let mut f=CoreCheckpoint::initial();f.begin(3);
        assert!(!f.wave_can_finish());
        f.defeat_guard(0);f.defeat_guard(0);f.defeat_guard(99);
        assert_eq!(f.defeated_guards,1);assert!(!f.wave_can_finish());
        assert_eq!(CoreCheckpoint::decode(&f.encode()),Some(f));
        f.defeat_guard(1);f.defeat_guard(2);assert!(f.wave_can_finish());
        f.ready=true;assert_eq!(CoreCheckpoint::decode(&f.encode()),Some(f));
        assert_eq!(CoreCheckpoint::decode("3_120_16_1_1_1").unwrap().defeated_guards,7);
        assert!(CoreCheckpoint::decode("3_120_16_1_1_1_3").is_none());
        assert!(CoreCheckpoint::decode("2_100_10_1_1_1_7").is_none());
    }
    #[test] fn defense_mask_persists_without_replaying_old_waves(){
        let mut f=CoreCheckpoint::initial();f.begin(1);
        f.defeat_defense(1);f.defeat_defense(1);f.defeat_defense(3);
        assert!(!f.defense_defeated(0)&&f.defense_defeated(1));
        assert_eq!(CoreCheckpoint::decode(&f.encode()),Some(f));
        assert_eq!(CoreCheckpoint::decode("1_100_12_0_0_1_0").unwrap().defeated_defenses,0);
        f.ready=true;f.begin(2);assert_eq!(f.defeated_defenses,0);
        assert!(CoreCheckpoint::decode("3_120_16_1_1_1_7_2").is_none());
    }
    #[test] fn core_lift_and_guard_ring(){
        assert!((core_next_height(141.,141.,false)-141.22).abs()<1e-9);
        assert_eq!(core_next_height(143.,141.,false),143.);
        assert!((core_next_height(145.,141.,true)-144.78).abs()<1e-9);
        assert_eq!(core_next_height(141.1,141.,true),141.);
        assert!(core_guard_position(3).is_none());
        for i in 0..3{let p=core_guard_position(i).unwrap();assert!(((p[0]-8.5).hypot(p[2]-8.5)-11.).abs()<1e-9);}
    }
    #[test] fn bowels_entry_and_return_owner_grace(){
        assert!(bowels_entry_near([0.;3],[4.5,0.,0.]));
        assert!(!bowels_entry_near([0.;3],[0.,20.,0.]));
        assert!(!bowels_entry_near([0.;3],[f64::NAN,0.,0.]));
        assert!(pearl_entry_confirmed([0.;3],[5.,0.,0.],12,12));
        assert!(!pearl_entry_confirmed([0.;3],[5.,0.,0.],13,12));
        assert!(!bowels_should_return(false,false,199));
        assert!(bowels_should_return(false,false,200));
        assert!(!bowels_should_return(false,true,1000));
        assert!(bowels_should_return(true,true,0));
    }
    #[test] fn defensive_pulses_and_knockback(){
        assert_eq!(core_defense_pulse(1,false,100),1);
        assert_eq!(core_defense_pulse(2,false,95),2);
        assert_eq!(core_defense_pulse(2,true,95),0);
        assert_eq!(core_defense_pulse(3,false,95),0);
        assert_eq!(core_defense_push([0.;3],[3.,0.,0.]),Some([0.9,0.42,0.]));
        assert!(core_defense_push([0.;3],[8.,0.,0.]).is_none());
        assert!(core_defense_push([0.;3],[0.,-9.,0.]).is_none());
    }
    #[test] fn arena_queue_rotates_unloaded_entries_and_retains_done_state(){
        let mut q=std::collections::VecDeque::from([1,2,3,4]);
        let mut processed=vec![];
        bounded_retry_queue(&mut q,3,|n|{if *n==1{return false}processed.push(*n);true});
        assert_eq!(processed,vec![2,3]);assert_eq!(q,std::collections::VecDeque::from([4,1]));
        bounded_retry_queue(&mut q,10,|n|{processed.push(*n);true});
        assert!(q.is_empty());assert_eq!(processed,vec![2,3,4,1]);
        bounded_retry_queue(&mut q,10,|_|panic!("completed queue was reprocessed"));
    }
    #[test] fn arena_markers_can_replace_only_native_subfloor_or_air(){
        assert!(arena_marker_can_set("wither_storm:hardened_flesh_block"));
        assert!(arena_marker_can_set("minecraft:air"));
        for block in ["minecraft:chest","minecraft:glowstone","minecraft:stone","minecraft:water","wither_storm:infected_flesh_block"]{
            assert!(!arena_marker_can_set(block));
        }
    }
    #[test] fn layout_three_is_new_only_and_keeps_protected_routes_clear(){
        assert_eq!(arena_layout_from_tag(&[]),1);
        assert_eq!(arena_layout_from_tag(&["ws_layout_2".into()]),2);
        assert_eq!(arena_layout_from_tag(&["ws_layout_3".into()]),3);
        assert_eq!([-1,0,1,2,3,4].map(arena_layout_version),[1,1,1,2,3,1]);
        let mut baseline=None;let mut different=false;
        for i in 1..=128{
            let a=[256*i,256*(i+1)];let b=arena_cover_blocks(a,3);
            assert!(b.len()>=8,"too few formations in {a:?}");
            assert_eq!(b,arena_cover_blocks(a,3));
            assert!(arena_cover_blocks(a,1).is_empty()&&arena_cover_blocks(a,2).is_empty());
            if let Some(base)=&baseline{different|=base!=&b;}else{baseline=Some(b.clone());}
            for ([x,y,z],k) in b{
                assert!((128..=132).contains(&y)&&k<=5);
                assert!(hypot2((x-8) as f64,(z-8) as f64)>=14.);
                assert!(hypot2((x-8) as f64,(z-26) as f64)>=5.);
                assert!((x-8).abs()>3||!(6..=30).contains(&z));
                assert_eq!(arena_column(a,2,x,z),arena_column(a,3,x,z));
                assert!(arena_column(a,3,x,z).unwrap().0<0.78);
            }
        }
        assert!(different);
    }
    #[test] fn wave_spawn_fallback_is_bounded_and_distinct(){
        let center=[264.5,141.,520.5];let pts=core_spawn_candidates(center,0.,8.);
        assert_eq!(pts[0],[272,520]);assert!(pts.len()>=20&&pts.len()<=25);
        let set=pts.iter().collect::<std::collections::HashSet<_>>();assert_eq!(set.len(),pts.len());
        assert!(pts.iter().all(|p| ((p[0] as f64+0.5-center[0]).hypot(p[1] as f64+0.5-center[2]))<=13.));
        assert!(core_spawn_candidates([f64::NAN;3],0.,8.).is_empty());
    }
    #[test] fn core_symbiont_recovery_needs_confirmed_absence_and_death_wins(){
        assert_eq!(core_symbiont_recovery(0,false,false,true),(0,true));
        assert_eq!(core_symbiont_recovery(180,true,false,false),(0,false));
        assert_eq!(core_symbiont_recovery(200,true,true,true),(0,false));
        let mut missing=0;
        for _ in 0..9{let (n,spawn)=core_symbiont_recovery(missing,true,false,true);assert!(!spawn);missing=n;}
        assert_eq!(core_symbiont_recovery(missing,true,false,true),(200,true));
    }
    #[test] fn planar_distance_is_stable_without_platform_hypot(){
        assert_eq!(hypot2(-3.,4.),5.);
        assert_eq!(hypot2(0.,0.),0.);
        assert!(hypot2(f64::MAX/2.,f64::MAX/2.).is_finite());
        assert_eq!(hypot2(f64::INFINITY,f64::NAN),f64::INFINITY);
        assert!(hypot2(f64::NAN,1.).is_nan());
    }
    #[test] fn collapse_checkpoint_resumes_at_saved_phase(){
        assert_eq!(collapse_checkpoint(&[]),None);
        assert_eq!(collapse_checkpoint(&["ws_core_defeated".into()]),None);
        assert_eq!(collapse_checkpoint(&["ws_collapse_0".into(),"ws_collapse_240".into(),
            "ws_collapse_999".into(),"ws_collapse_bad".into()]),Some(240));
        for (t,stage) in [(0,13),(239,13),(240,14),(299,14),(300,16),(360,16)]{
            assert_eq!(collapse_stage(t),stage);
        }
        assert_eq!(collapse_health_fraction(0),1.0);
        assert_eq!(collapse_health_fraction(180),0.5);
        assert_eq!(collapse_health_fraction(999),0.0);
    }
    #[test] fn collapse_descent_only_approaches_confirmed_surface(){
        assert_eq!(collapse_descent(105.0,None,240),105.0);
        assert_eq!(collapse_descent(10.0,Some(10),240),10.0);
        assert_eq!(collapse_descent(-60.0,Some(-64),360),-61.05);
        assert_eq!(collapse_descent(72.1,Some(70),360),72.0);
        assert!(collapse_descent(105.0,Some(70),120)<105.0);
    }
    #[test] fn collapse_visual_eases_and_fades_without_negative_scale(){
        let (start,roll,opacity)=collapse_pose(0);
        assert_eq!((start,roll,opacity),(1.0,0.0,1.0));
        let mut previous=collapse_pose(0);
        for t in 1..=COLLAPSE_TICKS{
            let p=collapse_pose(t);
            assert!(p.0>0.0&&p.0<=previous.0&&p.1>=previous.1&&p.2<=previous.2);
            previous=p;
        }
        assert_eq!(previous.1,32.0);
        assert_eq!(previous.2,0.0);
    }
    #[test] fn victory_receipts_use_exact_uuid_and_terminal_status(){
        let owner=0xabcd_u128;
        let pending=VictoryRecord{owner,status:VictoryStatus::CoreDestroyed};
        let retired=VictoryRecord{owner,status:VictoryStatus::Retired};
        assert_eq!(VictoryRecord::decode(&pending.encode()),Some(pending));
        assert_eq!(VictoryRecord::decode("00000000000000000000000000000000_1"),None);
        assert_eq!(VictoryRecord::decode("bad_0"),None);
        assert_eq!(VictoryRecord::decode("0000000000000000000000000000abcd_2"),None);
        let mut history=Vec::new();
        merge_victory(&mut history,pending);
        merge_victory(&mut history,retired);
        merge_victory(&mut history,pending);
        assert_eq!(history,vec![retired]);
    }
    #[test] fn victory_receipts_are_bounded_and_isolated(){
        let mut history=Vec::new();
        for owner in 1..=100 {merge_victory(&mut history,VictoryRecord{owner,status:VictoryStatus::Retired});}
        assert_eq!(history.len(),VICTORY_HISTORY_LIMIT);
        assert_eq!(history.first().unwrap().owner,37);
        merge_victory(&mut history,VictoryRecord{owner:50,status:VictoryStatus::CoreDestroyed});
        assert_eq!(history.last().unwrap().status,VictoryStatus::Retired);
        assert_eq!(history.len(),VICTORY_HISTORY_LIMIT);
    }
    #[test] fn a_sync_packet_extends_lifetime() {
        assert!(!stale_sync(100,0));
        assert!(stale_sync(101,0));
        assert!(!stale_sync(101,99));
    }
}

// Rendering and mobile work budgets; keep the existing gameplay stage and saved tags.
pub fn mass_model_index(stage: u8) -> Option<usize> {
    match stage.min(16) {
        0 => None,
        1..=12 => Some(stage as usize - 1),
        s => Some(s as usize),
    }
}

pub fn ring_band_color(samples: [u32; 4], opacity: f64) -> u32 {
    let mut alpha = 0u32;
    let mut rgb = [0u32;3];
    for sample in samples {
        let a = sample & 0xff;
        alpha += a;
        for (i, shift) in [24,16,8].into_iter().enumerate() {
            rgb[i] += ((sample >> shift)&0xff) * a;
        }
    }
    if alpha == 0 { return 0; }
    let a = ((alpha as f64 / 4.0) * opacity.clamp(0.0,1.0)).round() as u32;
    (a << 24) | ((rgb[0]/alpha)<<16) | ((rgb[1]/alpha)<<8) | (rgb[2]/alpha)
}

/// Original tapered tractor column: 0.1 to 5.0 half width and 90 length,
/// multiplied by the actual scale of the corresponding head. Detached heads
/// end at the authoritative server endpoint instead of a fixed main length.
pub fn tractor_visual_profile(scale: f64, fragment_length: Option<f64>) -> (f64,f64,f64) {
    let length = fragment_length.unwrap_or(90.0 * scale).max(0.0);
    (length, 0.1 * scale, 5.0 * scale)
}
/// Retain original dimensions and normal exterior opacity. The SDK WorldQuad
/// layer is double-sided; while the observer is inside the cone it can cover
/// the whole viewport several times. Fade only for that observer, not globally.
pub fn tractor_view_opacity(camera:[f64;3], origin:[f64;3], dir:[f64;3], length:f64, r0:f64, r1:f64)->f64 {
    if !length.is_finite() || length <= 0.0 { return 0.0; }
    let delta:[f64;3] = std::array::from_fn(|i| camera[i]-origin[i]);
    let axial = (0..3).map(|i| delta[i]*dir[i]).sum::<f64>();
    if axial < -2.0 || axial > length+2.0 { return 1.0; }
    let t = (axial/length).clamp(0.0,1.0);
    let radius = r0+(r1-r0)*t;
    let radial = (0..3).map(|i| (delta[i]-dir[i]*axial).powi(2)).sum::<f64>().sqrt();
    // A square cross-section's furthest corner is sqrt(2) * half width.
    let fade = ((radial-radius*1.41421356237)/2.0).clamp(0.0,1.0);
    0.20 + 0.80*fade
}

/// The SDK's general-entity renderer explicitly bypasses culling for infinite bounds.
/// This restores the existing giant-entity behavior, not an infinite chunk-loading radius.
pub fn storm_render_bounds() -> [[f64;3];2] {
    [[f64::NEG_INFINITY;3],[f64::INFINITY;3]]
}

pub const FLIGHT_TRACK_RANGE:f64=512.0;

/// Only the player's carried inventory (hotbar/backpack and offhand).
/// Excludes external storage, dropped items and non-carrying equipment.
pub fn amulet_slot(slot:u32)->bool {slot<=35||slot==40}

#[derive(Clone,Copy,Debug,PartialEq)]
pub struct FlightCandidate {
    pub id:u32,
    pub pos:[f64;3],
    pub amulet:bool,
}

/// Original ultimate target priority: beginning in phase 4, an eligible
/// carrier takes precedence over an ordinary nearest player; among carriers
/// nearest wins. Preserve the port's bounded X/Z movement range. Return the
/// independent ordinary nearest player as well, so changing the flight
/// target cannot change other attack/impact selection.
pub fn flight_targets(
    phase:u8, grace:bool, amulet_override:bool, origin:[f64;3],
    candidates:impl IntoIterator<Item=FlightCandidate>,
)->(Option<FlightCandidate>,Option<FlightCandidate>){
    if grace||origin.iter().any(|v|!v.is_finite()){return (None,None)}
    let mut nearest:Option<(FlightCandidate,f64)>=None;
    let mut carrier:Option<(FlightCandidate,f64)>=None;
    fn offer(best:&mut Option<(FlightCandidate,f64)>,c:FlightCandidate,d:f64){
        if best.is_none_or(|(old,dist)|d<dist||d==dist&&c.id<old.id){*best=Some((c,d));}
    }
    for c in candidates{
        if c.pos.iter().any(|v|!v.is_finite()){continue}
        let d=hypot2(c.pos[0]-origin[0],c.pos[2]-origin[2]);
        if !d.is_finite()||d>FLIGHT_TRACK_RANGE{continue}
        offer(&mut nearest,c,d);
        if amulet_override&&phase>=4&&c.amulet{offer(&mut carrier,c,d);}
    }
    (carrier.or(nearest).map(|(p,_)|p),nearest.map(|(p,_)|p))
}

/// The original config specifies 1..30 base minutes plus a random delay.
/// Preserve the port's existing 0..4799-tick random term, not a claim of Java
/// RNG parity. A started timer retains its selected total across reloads.
pub const HOLE_TIMER_MAX_TICKS:u32=30*1200+4799;
pub fn bowels_hole_step(phase:u8,forced:bool,enabled:bool,tool_present:bool,minutes:u8,seed:u64,
    open:&mut bool,elapsed:&mut u32,need:&mut u32){
    if phase!=7{return}
    if forced{*open=true;}
    // Do not close an already-open encounter, invalidate the saved timer,
    // or prevent the port's required final-stage entrance. Pause only the
    // ordinary pre-final automatic opening when the source switch is off.
    if *open||!enabled{return}
    if *need==0&&tool_present {
        let minutes=if (1..=30).contains(&minutes){minutes}else{6};
        *need=u32::from(minutes)*1200+(seed%4800) as u32;
    }
    if *need>0{
        *elapsed=elapsed.saturating_add(1).min(*need);
        if *elapsed>=*need{*open=true;}
    }
}
/// Only the actual selected pursuit target is inspected, not ordinary attack
/// targets or a different player carrying a tool in the same dimension.
pub fn ultimate_tool_present(target:Option<FlightCandidate>,mut has_tool:impl FnMut(u32)->bool)->bool{
    target.is_some_and(|p|has_tool(p.id))
}
#[cfg(test)]
mod bowels_hole_timer_tests{
 use super::*;
 #[test]fn only_actual_ultimate_target_qualifies(){
    let near=FlightCandidate{id:1,pos:[1.,64.,0.],amulet:false};
    let carrier=FlightCandidate{id:2,pos:[30.,64.,0.],amulet:true};
    let (chosen,ordinary)=flight_targets(7,false,true,[0.,64.,0.],[near,carrier]);
    assert_eq!(chosen,Some(carrier));assert_eq!(ordinary,Some(near));
    let mut calls=Vec::new();
    assert!(!ultimate_tool_present(chosen,|id|{calls.push(id);id==1}));
    assert_eq!(calls,[2]);
    assert!(ultimate_tool_present(chosen,|id|id==2));
    assert!(!ultimate_tool_present(None,|_|panic!("no target must not inspect inventory")));
    let (chosen,_)=flight_targets(7,false,false,[0.,64.,0.],[near,carrier]);
    assert!(ultimate_tool_present(chosen,|id|id==1));
 }
 #[test]fn phase_tool_trigger_bounds_and_persisted_timer(){
    let (mut open,mut elapsed,mut need)=(false,0,0);
    for n in [1,6,30]{
      for phase in 0..7{bowels_hole_step(phase,false,true,true,n,4799,&mut open,&mut elapsed,&mut need);}
      bowels_hole_step(7,false,true,false,n,4799,&mut open,&mut elapsed,&mut need);
      assert_eq!((open,elapsed,need),(false,0,0));
    }
    bowels_hole_step(7,false,true,true,30,4799,&mut open,&mut elapsed,&mut need);
    assert_eq!((open,elapsed,need),(false,1,HOLE_TIMER_MAX_TICKS));
    // Existing chosen duration stays stable across a reload or target change.
    for _ in 1..HOLE_TIMER_MAX_TICKS-1{bowels_hole_step(7,false,true,false,1,0,&mut open,&mut elapsed,&mut need);}
    assert_eq!((open,elapsed,need),(false,HOLE_TIMER_MAX_TICKS-1,HOLE_TIMER_MAX_TICKS));
    bowels_hole_step(7,false,true,false,1,0,&mut open,&mut elapsed,&mut need);
    assert_eq!((open,elapsed,need),(true,HOLE_TIMER_MAX_TICKS,HOLE_TIMER_MAX_TICKS));
    bowels_hole_step(7,false,true,true,6,0,&mut open,&mut elapsed,&mut need);
    assert_eq!(elapsed,need);
 }
 #[test]fn legacy_default_and_forced_final_opening(){
    for seed in [0,1,4799,4800,u64::MAX]{
      let (mut open,mut elapsed,mut need)=(false,0,0);
      bowels_hole_step(7,false,true,true,6,seed,&mut open,&mut elapsed,&mut need);
      assert_eq!((open,elapsed,need),(false,1,7200+(seed%4800) as u32));
    }
    let (mut open,mut elapsed,mut need)=(false,0,0);
    bowels_hole_step(7,true,true,false,6,99,&mut open,&mut elapsed,&mut need);
    assert_eq!((open,elapsed,need),(true,0,0));
 }
}
#[cfg(test)]
mod ultimate_target_tests{
    use super::*;
    fn candidate(id:u32,x:f64,z:f64,amulet:bool)->FlightCandidate{
        FlightCandidate{id,pos:[x,64.,z],amulet}
    }
    #[test]
    fn carried_slots_match_native_inventory_layout(){
        assert!((0..=35).all(amulet_slot));assert!(amulet_slot(40));
        assert!((36..40).all(|i|!amulet_slot(i)));
        assert!(!amulet_slot(41));assert!(!amulet_slot(42));assert!(!amulet_slot(100));
    }
    #[test]
    fn phase_four_prefers_nearest_carrier_without_retargeting_attacks(){
        let near=candidate(1,5.,0.,false);let far=candidate(2,80.,0.,true);
        let farther=candidate(3,100.,0.,true);
        let origin=[0.,64.,0.];
        assert_eq!(flight_targets(3,false,true,origin,[far,farther,near]),(Some(near),Some(near)));
        assert_eq!(flight_targets(4,false,true,origin,[far,farther,near]),(Some(far),Some(near)));
        // Actual selection with the source option off: no distant priority,
        // ordinary attack target is identical and restoring it reacts immediately.
        assert_eq!(flight_targets(4,false,false,origin,[far,farther,near]),(Some(near),Some(near)));
        assert_eq!(flight_targets(7,false,false,origin,[farther,near,far]),(Some(near),Some(near)));
        assert_eq!(flight_targets(4,true,false,origin,[near,far]),(None,None));
        assert_eq!(flight_targets(4,false,true,origin,[far,near]),(Some(far),Some(near)));
        assert_eq!(flight_targets(7,false,true,origin,[farther,near,far]),(Some(far),Some(near)));
        // Dropping / moving the item out of carried inventory, or changing
        // dimensions/leaving the player list, must revoke priority.
        let dropped=FlightCandidate{amulet:false,..far};
        assert_eq!(flight_targets(4,false,true,origin,[near,dropped]),(Some(near),Some(near)));
        assert_eq!(flight_targets(4,false,true,origin,[near]),(Some(near),Some(near)));
    }
    #[test]
    fn grace_range_nan_and_equal_distances_are_bounded(){
        let origin=[0.,64.,0.];
        let a=candidate(1,12.,0.,true);let b=candidate(2,-12.,0.,true);
        let bad=candidate(0,f64::NAN,0.,true);
        let far=candidate(4,513.,0.,true);
        let normal=candidate(3,22.,0.,false);
        assert_eq!(flight_targets(4,true,true,origin,[a,b]),(None,None));
        assert_eq!(flight_targets(4,false,true,origin,[bad,far,normal]),(Some(normal),Some(normal)));
        assert_eq!(flight_targets(4,false,true,origin,[b,a]),(Some(a),Some(a)));
        assert_eq!(flight_targets(4,false,true,origin,[far]),(None,None));
        assert_eq!(flight_targets(4,false,true,[f64::NAN,0.,0.],[a]),(None,None));
        let boundary=candidate(5,512.,0.,true);
        assert_eq!(flight_targets(4,false,true,origin,[boundary,normal]),(Some(boundary),Some(normal)));
    }
}

/// Visible, bounded follow motion. Preserve a stage-dependent standoff, smooth direction
/// changes, and cap each step by the remaining gap so it cannot run through the target.
pub fn flight_horizontal(stage:u8,delta:Option<[f64;2]>,previous:[f64;2])->[f64;2] {
    flight_horizontal_mode(stage,delta,previous,false)
}
pub fn flight_horizontal_mode(stage:u8,delta:Option<[f64;2]>,previous:[f64;2],chase:bool)->[f64;2] {
    let Some([dx,dz])=delta else{return [0.;2]};
    let distance=hypot2(dx,dz);
    let standoff=match stage{0..=3=>12.,4..=8=>18.,_=>34.};
    if !distance.is_finite()||distance<=standoff||distance>FLIGHT_TRACK_RANGE{return [0.;2]}
    let gap=distance-standoff;
    let chasing=chase&&stage>=9;
    let max_speed=if chasing{super::chase::SPEED}else if stage>=9{0.36}else{0.42};
    let speed=(if chasing{max_speed}else if stage>=9{0.075+gap*0.004}else{0.10+gap*0.006}).min(max_speed).min(gap);
    let direction=[dx/distance,dz/distance];
    let mut step=std::array::from_fn(|i|{
        let old=if previous[i].is_finite(){previous[i].clamp(-max_speed,max_speed)}else{0.};
        // Do not carry velocity that points away after target reversals.
        let old=if old*direction[i]>=0.{old}else{0.};
        old*0.28+direction[i]*speed*0.72
    });
    let length=hypot2(step[0],step[1]);
    if length>speed{for v in &mut step{*v*=speed/length;}}
    step
}
pub fn flight_yaw(current:f64,dx:f64,dz:f64)->Option<f64>{
    let d=hypot2(dx,dz);
    if !current.is_finite()||!d.is_finite()||d<0.01{return None}
    let aim=(-dx).atan2(dz).to_degrees();
    let turn=(aim-current+180.).rem_euclid(360.)-180.;
    if turn.abs()<0.15{return None}
    Some((current+turn.clamp(-5.,5.)+180.).rem_euclid(360.)-180.)
}
pub fn flight_chunks(current:[f64;3],next:[f64;3])->Vec<[i32;2]>{
    let Some(c)=chunk_for_position(current)else{return Vec::new()};
    let mut chunks=vec![c];
    if let Some(n)=chunk_for_position(next){if n!=c&&(n[0]-c[0]).abs()<=1&&(n[1]-c[1]).abs()<=1{chunks.push(n);}}
    chunks
}

pub fn block_job_budget(phase: u8) -> u32 {
    if phase >= 4 { 4 } else { 6 }
}

#[cfg(test)]
mod mobile_perf_tests {
    use super::*;
    #[test]
    fn cache_model_mapping_matches_all_render_stages() {
        let expected = [None,Some(0),Some(1),Some(2),Some(3),Some(4),Some(5),Some(6),Some(7),Some(8),Some(9),Some(10),Some(11),Some(13),Some(14),Some(15),Some(16)];
        for (stage, index) in expected.into_iter().enumerate() {
            assert_eq!(mass_model_index(stage as u8), index);
        }
        assert_eq!(mass_model_index(255),Some(16));
    }
    #[test]
    fn ring_samples_are_averaged_not_composited_as_four_layers() {
        assert_eq!(ring_band_color([0x804DCC80;4],0.25),0x20804DCC);
        assert_eq!(ring_band_color([0xff0000ff,0x00000000,0x00000000,0x00000000],1.0),0x40ff0000);
        assert_eq!(ring_band_color([0;4],1.0),0);
    }
    #[test]
    fn giant_cull_bypass() {
        assert_eq!(storm_render_bounds(),[[f64::NEG_INFINITY;3],[f64::INFINITY;3]]);
    }
    #[test]
    fn full_tractor_profile_retains_original_dimensions_and_fragment_endpoint() {
        assert_eq!(tractor_visual_profile(3.0,None), (270.0,0.30000000000000004,15.0));
        assert_eq!(tractor_visual_profile(1.0,Some(17.0)),(17.0,0.1,5.0));
        let (l,a,b)=tractor_visual_profile(0.7,None);
        assert!((l-63.0).abs()<1e-9 && (a-0.07).abs()<1e-9 && (b-3.5).abs()<1e-9);
    }
    #[test]
    fn full_tractor_fades_only_when_camera_is_inside_or_near_column() {
        let origin=[0.,0.,0.]; let direction=[0.,-1.,0.];
        assert_eq!(tractor_view_opacity([0.,-45.,0.],origin,direction,90.,0.1,5.),0.2);
        assert_eq!(tractor_view_opacity([30.,-45.,0.],origin,direction,90.,0.1,5.),1.);
        assert_eq!(tractor_view_opacity([0.,10.,0.],origin,direction,90.,0.1,5.),1.);
        let edge=tractor_view_opacity([4.5,-45.,0.],origin,direction,90.,0.1,5.);
        assert!(edge>0.2 && edge<1.0);
    }
    #[test]
    fn pursuit_moves_at_playable_distances_and_stops_near_target() {
        let v=flight_horizontal(10,Some([60.,0.]),[0.;2]);
        assert!(v[0]>0.10 && v[0]<=0.36);
        assert_eq!(v[1],0.);
        assert_eq!(flight_horizontal(10,Some([30.,0.]),v),[0.;2]);
        assert_eq!(flight_horizontal(10,None,v),[0.;2]);
        assert!(flight_horizontal(1,Some([18.,0.]),[0.;2])[0]>0.);
        assert_eq!(flight_horizontal(9,Some([513.,0.]),[0.;2]),[0.;2]);
    }
    #[test]
    fn pursuit_reverses_and_never_crosses_standoff() {
        assert!(flight_horizontal(10,Some([-100.,0.]),[0.36,0.])[0]<0.);
        let v=flight_horizontal(10,Some([34.001,0.]),[0.36,0.]);
        assert!(v[0]>0. && v[0]<=0.00100000001);
        assert_eq!(flight_horizontal(10,Some([f64::NAN,0.]),[0.;2]),[0.;2]);
    }
    #[test]
    fn flight_yaw_turns_shortest_way_and_holds_near_zero() {
        assert_eq!(flight_yaw(0.,100.,0.),Some(-5.));
        assert_eq!(flight_yaw(-90.,100.,0.),None);
        assert_eq!(flight_yaw(179.,0.,-10.),Some(-180.));
    }
    #[test]
    fn flight_tickets_are_bounded_and_adjacent() {
        assert_eq!(flight_chunks([0.,100.,0.],[0.3,100.,0.]),vec![[0,0]]);
        assert_eq!(flight_chunks([15.9,100.,-0.01],[16.1,100.,-0.01]),vec![[0,-1],[1,-1]]);
        assert_eq!(flight_chunks([0.,0.,0.],[10000.,0.,0.]),vec![[0,0]]);
        assert!(flight_chunks([f64::NAN,0.,0.],[1.,0.,1.]).is_empty());
    }
}

pub fn fluid_offset(index: usize) -> Option<[i32;3]> {
    if index >= 729 { return None; }
    Some([(index/81) as i32-4, (index/9%9) as i32-4, (index%9) as i32-4])
}
#[cfg(test)]
#[test]
fn fluid_queue_covers_volume_without_duplicates() {
    let cells: std::collections::HashSet<_> = (0..729).map(|i| fluid_offset(i).unwrap()).collect();
    assert_eq!(cells.len(),729);
    assert!(cells.contains(&[0,0,0]) && cells.contains(&[-4,-4,-4]) && cells.contains(&[4,4,4]));
    assert_eq!(fluid_offset(729),None);
}


// Stable nearest-player selection independently from each real head origin.
pub fn nearest_head_target(anchor:[f64;3],players:&[(u32,[f64;3])],range:f64)->Option<[f64;3]>{
    players.iter().filter_map(|(id,pos)|{
        let d=distance_sq(anchor,*pos);
        (d.is_finite()&&d>1e-6&&d<=range*range).then_some((*id,*pos,d))
    }).min_by(|a,b|a.2.total_cmp(&b.2).then(a.0.cmp(&b.0))).map(|x|x.1)
}
/// Smooth, deterministic independent scanning. No entity position enters the
/// aim; waypoint interpolation avoids snapping even when a player runs away.
pub fn scan_head_direction(id:u32,age:u64,slot:usize)->[f64;3]{
    fn rand(mut n:u64)->f64{n^=n>>30;n=n.wrapping_mul(0xbf58476d1ce4e5b9);n^=n>>27;n=n.wrapping_mul(0x94d049bb133111eb);n^=n>>31;(n>>11)as f64/9007199254740992.}
    let seed=(id as u64).wrapping_mul(0x9e3779b97f4a7c15) ^ (slot as u64).wrapping_mul(0x517cc1b727220a95);
    let period=480+slot as u64*67;
    let t=age.wrapping_add(slot as u64*83);let step=t/period;let f=(t%period)as f64/period as f64;let f=f*f*(3.-2.*f);
    let sample=|index:u64,axis:u64|rand(seed^index.wrapping_mul(0x9e3779b97f4a7c15)^axis);
    let blend=|axis:u64|sample(step,axis)*(1.-f)+sample(step+1,axis)*f;
    // Slowly rotate through the world while each head wanders in its own sector.
    let yaw=(rand(u64::from(id)^0x30fa)*360.+slot as f64*120.+(age%3000)as f64*0.12+(blend(11)-0.5)*104.).to_radians();
    let down=(32.+blend(29)*38.).to_radians();
    [-yaw.sin()*down.cos(),-down.sin(),yaw.cos()*down.cos()]
}
// Both the four-sided rendered beam and gameplay use this exact basis.
// A circular fallback previously admitted entities outside its painted
// near end, and missed the real square corners of the distant beam.
pub const TRACTOR_START:f64=0.5;
pub fn tractor_axes(dir:[f64;3])->Option<([f64;3],[f64;3])>{
    if !dir.iter().all(|v|v.is_finite())||dir.iter().map(|v|v*v).sum::<f64>()<1e-8{return None}
    let up=if dir[1].abs()>0.95{[1.,0.,0.]}else{[0.,1.,0.]};
    let cross=|a:[f64;3],b:[f64;3]|[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]];
    let norm=|a:[f64;3]|{let n=a.iter().map(|v|v*v).sum::<f64>().sqrt();(n.is_finite()&&n>1e-8).then(||a.map(|v|v/n))};
    let side=norm(cross(dir,up))?;let up2=norm(cross(side,dir))?;
    Some((side,up2))
}
pub fn tractor_query_margin(scale:f64)->f64{5.*scale*std::f64::consts::SQRT_2+1.}
pub fn tractor_contains_with_length(beam:Beam,p:[f64;3],scale:f64,length:f64)->bool{
    let Some((side,up))=tractor_axes(beam.dir)else{return false};
    let (_,start,end)=tractor_visual_profile(scale,Some(length));
    let (span,cut_end)=truncate_visual_beam(length,start,end,Some(beam.length));
    if span<=0.||!p.iter().all(|v|v.is_finite()){return false}
    let delta=std::array::from_fn::<_,3,_>(|i|p[i]-beam.origin[i]);
    let dot=|axis:[f64;3]|delta.iter().zip(axis).map(|(a,b)|a*b).sum::<f64>();
    let along=dot(beam.dir)-TRACTOR_START;
    if !along.is_finite()||along<0.||along>span{return false}
    let half=start+(cut_end-start)*along/span;
    dot(side).abs()<=half&&dot(up).abs()<=half
}
pub fn tractor_contains(beam:Beam,p:[f64;3],scale:f64)->bool{
    let (full,_,_)=tractor_visual_profile(scale,None);
    tractor_contains_with_length(beam,p,scale,full)
}
pub fn head_angles(dir:[f64;3],body_yaw:f64)->(f32,f32){
    let y=((-dir[0]).atan2(dir[2]).to_degrees()-body_yaw+180.0).rem_euclid(360.0)-180.0;
    (y as f32,dir[1].atan2(dir[0].hypot(dir[2])).to_degrees() as f32)
}
pub fn short_angle(a:f32)->f32{(a+std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)-std::f32::consts::PI}
pub fn truncate_visual_beam(length:f64,start:f64,end:f64,cutoff:Option<f64>)->(f64,f64){
    let full=(length-TRACTOR_START).max(0.);
    let l=(cutoff.unwrap_or(length)-TRACTOR_START).clamp(0.,full);
    (l,start+(end-start)*(l/full.max(1e-6)).clamp(0.,1.))
}
#[test]
fn independent_head_aim_and_taper(){
    let p=[(4,[-10.0,0.0,4.0]),(7,[10.0,0.0,4.0]),(1,[f64::NAN,0.0,0.0])];
    assert_eq!(nearest_head_target([-8.0,0.0,0.0],&p,200.0),Some(p[0].1));
    assert_eq!(nearest_head_target([8.0,0.0,0.0],&p,200.0),Some(p[1].1));
    assert_eq!(nearest_head_target([0.0,0.0,0.0],&p,200.0),Some(p[0].1));
    assert_eq!(nearest_head_target([0.0,0.0,0.0],&p,1.0),None);
    assert!((short_angle(358_f32.to_radians())-(-2_f32).to_radians()).abs()<1e-5);
    let (y,p)=head_angles([0.0,1.0,1.0],90.0);assert!((y+90.0).abs()<1e-5&&(p-45.0).abs()<1e-5);
    assert_eq!(truncate_visual_beam(90.0,0.1,5.0,None),(89.5,5.0));
    let (l,w)=truncate_visual_beam(90.0,0.1,5.0,Some(45.5));
    assert_eq!(l,45.0);assert!((w-(0.1+4.9*45./89.5)).abs()<1e-8);
}

#[test]fn scan_is_continuous_independent_and_downward(){
 let mut max_angle: f64=0.;
 for t in 0..7200{
  let a=scan_head_direction(42,t,0);let b=scan_head_direction(42,t+1,0);
  let dot=a.iter().zip(b).map(|(x,y)|x*y).sum::<f64>().clamp(-1.,1.);
  max_angle=max_angle.max(dot.acos().to_degrees());
  assert!(a[1]< -0.5);assert!((a.iter().map(|v|v*v).sum::<f64>()-1.).abs()<1e-9);
 }
 assert!(max_angle<0.6);assert_ne!(scan_head_direction(42,200,0),scan_head_direction(42,200,1));
 assert_ne!(scan_head_direction(42,200,0),scan_head_direction(42,1100,0));
 let ray=Beam::toward([0.;3],[0.,0.,1.],180.).unwrap();
 assert!(tractor_contains(ray,[8.,0.,170.],3.));assert!(!tractor_contains(ray,[8.,0.,190.],3.));
}

// Player eligibility remains a separate native PlayerRef check; ordinary
// mobs use the independent real-living-target and scanned-beam checks.
pub fn beam_player_eligible(creative:Option<bool>,spectator:Option<bool>,alive:Option<bool>)->bool{
    creative==Some(false)&&spectator==Some(false)&&alive==Some(true)
}
/// CWSM 3.3: non-player mobs gravitate toward the tractor beam center,
/// while players keep their own pull. Aim slightly up the actual scanned
/// ray rather than locking the head onto a victim. Constants are a bounded
/// NCLR adaptation of the author's published behavior.
pub fn mob_beam_center_velocity(beam:Beam,p:[f64;3],speed:f64)->[f64;3]{
 if !p.iter().all(|v|v.is_finite())||!beam.origin.iter().all(|v|v.is_finite())||
    !beam.dir.iter().all(|v|v.is_finite())||!beam.length.is_finite()||beam.length<=0.||!speed.is_finite()||speed<=0.{return [0.;3]}
 let along=(0..3).map(|i|(p[i]-beam.origin[i])*beam.dir[i]).sum::<f64>();
 let toward=(along-6.).clamp(0.,beam.length);
 let target=std::array::from_fn(|i|beam.origin[i]+beam.dir[i]*toward);
 pull_velocity(p,target,speed.clamp(0.15,0.25))
}
#[test]fn mob_beam_centers_and_pulls_without_reorienting_scan(){
 let b=Beam::toward([0.,40.,0.],[0.,0.,0.],60.).unwrap();
 let v=mob_beam_center_velocity(b,[3.,10.,-2.],0.2);
 assert!(v[0]<0.&&v[1]>0.&&v[2]>0.);assert!((distance_sq(v,[0.;3]).sqrt()-0.2).abs()<1e-8);
 assert_eq!(b.dir,[0.,-1.,0.]);assert_eq!(mob_beam_center_velocity(b,[f64::NAN,0.,0.],0.2),[0.;3]);
 let v=mob_beam_center_velocity(b,[0.,10.,0.],0.2);assert_eq!(v,[0.,0.2,0.]);
 assert_eq!(mob_beam_center_velocity(b,b.origin,0.2),[0.;3]);
}
#[test]fn tractor_beam_player_eligibility_rejects_invalid_modes(){
    assert!(beam_player_eligible(Some(false),Some(false),Some(true)));
    for c in [Some(true),None]{assert!(!beam_player_eligible(c,Some(false),Some(true)));}
    for s in [Some(true),None]{assert!(!beam_player_eligible(Some(false),s,Some(true)));}
    for a in [Some(false),None]{assert!(!beam_player_eligible(Some(false),Some(false),a));}
}

// The original CWSM 3.5 natural vegetation adds no consumed mass. Keep
// physical removals separate from growth, even for a mixed block cluster.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct TerrainIntake {pub removed:u64,pub growth:u64}
impl TerrainIntake {
    pub fn record(&mut self,success:bool,natural:bool){
        if success{
            self.removed=self.removed.saturating_add(1);
            if !natural{self.growth=self.growth.saturating_add(1);}
        }
    }
    pub fn add(&mut self,other:Self){
        self.removed=self.removed.saturating_add(other.removed);
        self.growth=self.growth.saturating_add(other.growth);
    }
}
/// Exact vanilla examples from the 3.5 mechanics. Grass blocks/soil, logs
/// and decorative lookalikes are intentionally not vegetation.
pub fn natural_vegetation(name:&str)->bool{
    let Some(n)=name.strip_prefix("minecraft:")else{return false};
    n.ends_with("_leaves")||matches!(n,
        "grass"|"short_grass"|"tall_grass"|"fern"|"large_fern"|
        "dandelion"|"poppy"|"blue_orchid"|"allium"|"azure_bluet"|
        "red_tulip"|"orange_tulip"|"white_tulip"|"pink_tulip"|
        "oxeye_daisy"|"cornflower"|"lily_of_the_valley"|"wither_rose"|
        "sunflower"|"lilac"|"rose_bush"|"peony"|"torchflower"|
        "pink_petals"|"flowering_azalea"|"azalea"|"spore_blossom"|
        "short_dry_grass"|"tall_dry_grass"|"wildflowers"|"cactus_flower")
}
/// CWSM 3.5 restored fire as a pickable block. It has no collider, like
/// the surface foliage above a collider-ray hit, but is not vegetation.
/// Do not include lit solid blocks, fluids, or lookalike custom IDs.
pub fn surface_pickup_preferred(name:&str)->bool{
    natural_vegetation(name)||matches!(name,"minecraft:fire"|"minecraft:soul_fire")
}
#[test]fn original_fire_pickup_uses_surface_without_reclassifying_nature(){
    let mut intake=TerrainIntake::default();
    for n in ["minecraft:fire","minecraft:soul_fire"]{
        assert!(surface_pickup_preferred(n));
        assert!(!natural_vegetation(n));
        intake.record(false,natural_vegetation(n));
        intake.record(true,natural_vegetation(n));
    }
    assert_eq!(intake,TerrainIntake{removed:2,growth:2});
    for n in ["minecraft:short_grass","minecraft:oak_leaves","minecraft:poppy"]{
        assert!(surface_pickup_preferred(n));
        assert!(natural_vegetation(n));
    }
    for n in ["minecraft:air","minecraft:water","minecraft:lava","minecraft:campfire","minecraft:soul_campfire","minecraft:torch","minecraft:magma_block","minecraft:fire_coral","other:fire"]{
        assert!(!surface_pickup_preferred(n),"{n}");
    }
}
#[test]fn original_natural_intake_keeps_visuals_without_growth(){
    let mut c=TerrainIntake::default();
    c.record(false,false);c.record(false,true);assert_eq!(c,TerrainIntake::default());
    for n in ["minecraft:short_grass","minecraft:poppy","minecraft:oak_leaves","minecraft:rose_bush"]{
        assert!(natural_vegetation(n));c.record(true,natural_vegetation(n));
    }
    assert_eq!(c,TerrainIntake{removed:4,growth:0});
    let mut other=TerrainIntake::default();
    for n in ["minecraft:grass_block","minecraft:dirt_path","minecraft:oak_log","minecraft:potted_poppy","test:stone_leaves"]{
        assert!(!natural_vegetation(n));other.record(true,natural_vegetation(n));
    }
    c.add(other);assert_eq!(c,TerrainIntake{removed:9,growth:5});
    assert_eq!(c.growth.saturating_mul(300),1500);
}

#[cfg(test)]
mod sym_spell_47_tests{
 use super::*;
 #[test]fn phase_weighted_pools_and_bounded_fang_pattern(){
  assert!(sym_second_phase(false,30.,60.));assert!(!sym_second_phase(false,31.,60.));assert!(!sym_second_phase(true,10.,30.));assert!(!sym_second_phase(false,f32::NAN,60.));
  assert_eq!((0..11).filter(|r|sym_add_kind(false,false,*r)=="minecraft:zombie").count(),5);
  assert!((0..11).all(|r|!matches!(sym_add_kind(false,false,r),"minecraft:pillager"|"minecraft:vindicator")));
  assert!((0..13).any(|r|sym_add_kind(true,false,r)=="minecraft:vindicator"));
  assert!((0..8).all(|r|matches!(sym_add_kind(false,true,r),"minecraft:pillager"|"minecraft:vindicator")));
  assert_eq!((0..100).filter(|r|sym_fang_illager(*r)).count(),25);
  let a=sym_fang_pattern([17.25,60.,-9.5],false,7);let b=sym_fang_pattern([17.25,60.,-9.5],true,7);assert!((1..=5).contains(&a.len()));assert!((1..=7).contains(&b.len()));assert_ne!(a,sym_fang_pattern([17.25,60.,-9.5],false,9));
  assert!(b.iter().all(|(p,delay)|p.iter().all(|v|v.is_finite())&&(0..=8).contains(delay)&&((p[0]-17.25).powi(2)+(p[2]+9.5).powi(2))<=3.2*3.2+1e-8));
  assert!(sym_fang_pattern([f64::NAN,0.,0.],false,0).is_empty());assert!(!sym_fang_pattern([0.;3],true,u64::MAX).is_empty());
 }
 #[test]fn original_chaotic_arrow_adaptation_is_bounded_and_varied(){
  let a=sym_arrow_pattern([0.,64.,0.],[12.,64.,-2.],false,12);let b=sym_arrow_pattern([0.,64.,0.],[12.,64.,-2.],true,12);
  assert_eq!((a.len(),b.len()),(8,12));assert_ne!(a,sym_arrow_pattern([0.,64.,0.],[12.,64.,-2.],false,13));assert!(b.iter().all(|(p,q,v)|p.iter().chain(q.iter()).all(|x|x.is_finite())&&(1.3..2.).contains(v)&&p[0].hypot(p[2])<3.001&&(q[0]-12.).abs()<=1.6&&(q[2]+2.).abs()<=1.6));
 }
}

// Original 3.5 pulse exclusions. Nonliving objects (including falling beacons)
// are deliberately left alone; native living entities are the supported path.
pub fn sym_pulse_mob_kind(kind:&str)->bool{
    !kind.starts_with("wither_storm:")&&!matches!(kind,"minecraft:player"|"minecraft:armor_stand"|"minecraft:interaction"|"minecraft:falling_block"|"minecraft:marker")
}
pub fn sym_pulse_protected(tags:&[String])->bool{
    tags.iter().any(|v|matches!(v.as_str(),"wither_storm"|"ws_core"|"ws_core_visual"|"ws_symbiont"|"ws_fragment"|"ws_cluster"))
}
pub fn sym_pulse_velocity(center:[f64;3],at:[f64;3],radius:f64,release:bool)->Option<[f64;3]>{
    let d=distance_sq(center,at);
    if !d.is_finite()||!radius.is_finite()||radius<=0.||d>=radius*radius{return None}
    let dx=at[0]-center[0];let dz=at[2]-center[2];let horizontal=dx.hypot(dz).max(0.5);
    let (speed,y)=if release{(1.2,0.4)}else{(0.55,0.2)};
    Some([dx/horizontal*speed,y,dz/horizontal*speed])
}
#[test]fn source_sym_pulse_excludes_boss_parts_and_bounds_push(){
    for id in ["wither_storm:wither_storm","wither_storm:withered_symbiont","wither_storm:bowels_defender","wither_storm:bowels_defender_segment","wither_storm:flight_cluster","minecraft:armor_stand","minecraft:falling_block","minecraft:player"]{assert!(!sym_pulse_mob_kind(id));}
    for id in ["minecraft:zombie","minecraft:cow","minecraft:iron_golem","minecraft:snow_golem"]{assert!(sym_pulse_mob_kind(id));}
    for tag in ["wither_storm","ws_core","ws_core_visual","ws_symbiont","ws_fragment","ws_cluster"]{assert!(sym_pulse_protected(&[tag.to_string()]));}
    assert!(!sym_pulse_protected(&["ws_sickened".into(),"ws_symbiont_add".into()]));
    assert_eq!(sym_pulse_velocity([0.;3],[3.,0.,0.],6.,false),Some([0.55,0.2,0.]));
    assert_eq!(sym_pulse_velocity([0.;3],[-8.,0.,0.],10.,true),Some([-1.2,0.4,0.]));
    assert!(sym_pulse_velocity([0.;3],[0.,6.,0.],6.,false).is_none());
    assert!(sym_pulse_velocity([0.;3],[f64::NAN,0.,0.],6.,false).is_none());
}

#[test]fn square_tractor_contact_matches_visible_span_and_never_expands_when_clipped(){
 let ray=Beam::toward([0.;3],[0.,0.,1.],270.).unwrap();
 assert!(tractor_contains(ray,[14.,14.,269.],3.)); // true visible corner
 assert!(!tractor_contains(ray,[16.,0.,269.],3.));
 assert!(!tractor_contains(ray,[1.5,0.,1.],3.)); // old invisible near cone
 assert!(!tractor_contains(ray,[0.,0.,0.25],3.));
 assert!(tractor_contains(ray,[0.,0.,270.],3.));
 assert!(!tractor_contains(ray,[0.,0.,270.01],3.));
 let mut clipped=ray;clipped.truncate([0.,0.,230.]);
 let (span,end)=truncate_visual_beam(270.,0.3,15.,Some(230.));
 assert_eq!(span,229.5);assert!(end<15.&&end>12.);
 assert!(tractor_contains(clipped,[end-0.01,end-0.01,230.],3.));
 assert!(!tractor_contains(clipped,[end+0.01,0.,230.],3.));
 assert!(!tractor_contains(clipped,[0.,0.,230.01],3.));
 let mut fragment=Beam::toward([0.;3],[0.,0.,1.],63.).unwrap();
 fragment.truncate([0.,0.,21.]);
 assert!(tractor_contains_with_length(fragment,[1.,1.,20.],0.7,63.));
 assert!(!tractor_contains_with_length(fragment,[3.,0.,20.],0.7,63.));
 assert!(!tractor_contains_with_length(fragment,[0.,0.,21.1],0.7,63.));
 assert!(tractor_query_margin(3.)>15.*std::f64::consts::SQRT_2);
 let d=[0.,-1.,0.];let (s,u)=tractor_axes(d).unwrap();assert!(s.iter().all(|v|v.is_finite())&&u.iter().all(|v|v.is_finite()));
}

// Withered Beacon: vanilla-shaped pyramid with lapis top layer, four
// homogeneous support-platform materials. The public guide specifies the
// 128 block main radius; the bounded 32 block connection and 45-degree
// half-sector are explicit NCLR adaptations for unspecified link geometry.
pub const WITHERED_BEACON_RADIUS:f64=128.;
pub const SUPPORT_LINK_RADIUS:f64=32.;
fn beacon_mineral(id:&str)->bool{
 matches!(id,"minecraft:iron_block"|"minecraft:gold_block"|"minecraft:diamond_block"|"minecraft:emerald_block"|"minecraft:netherite_block")
}
fn beacon_layer_positions(pos:[i32;3],depth:i32)->Option<Vec<[i32;3]>>{
 if !(1..=4).contains(&depth){return None}
 let y=pos[1].checked_sub(depth)?;let mut result=Vec::new();
 for dx in -depth..=depth{for dz in -depth..=depth{result.push([pos[0].checked_add(dx)?,y,pos[2].checked_add(dz)?]);}}
 Some(result)
}
pub fn withered_pyramid_level(pos:[i32;3],mut block:impl FnMut([i32;3])->Option<String>)->u8{
 let mut level=0;
 for depth in 1..=4{
  let Some(positions)=beacon_layer_positions(pos,depth)else{break};
  let valid=positions.into_iter().all(|p|block(p).is_some_and(|id|if depth==1{id=="minecraft:lapis_block"}else{beacon_mineral(&id)}));
  if !valid{break}level=depth as u8;
 }
 level
}
pub fn withered_support_color(pos:[i32;3],mut block:impl FnMut([i32;3])->Option<String>)->Option<u8>{
 let mut color=None;
 for p in beacon_layer_positions(pos,1)?{
  let id=block(p)?;
  let c=match id.as_str(){"minecraft:iron_block"=>0,"minecraft:redstone_block"=>1,"minecraft:diamond_block"=>2,"minecraft:emerald_block"=>3,_=>return None};
  if color.is_some_and(|x|x!=c){return None}color=Some(c);
 }
 color
}
pub fn support_connection(main:[i32;3],support:[i32;3])->Option<f64>{
 let d=std::array::from_fn::<_,3,_>(|i|f64::from(support[i])-f64::from(main[i]));
 let horizontal=d[0].hypot(d[2]);let total=d[0].hypot(d[1]).hypot(d[2]);
 (horizontal>=1.&&total<=SUPPORT_LINK_RADIUS).then_some(total)
}
pub fn support_sector(main:[i32;3],support:[i32;3],p:[f64;3])->bool{
 if support_connection(main,support).is_none()||!p.iter().all(|n|n.is_finite()){return false}
 let dir=[f64::from(support[0])-f64::from(main[0]),f64::from(support[2])-f64::from(main[2])];
 let target=[p[0]-f64::from(main[0])-0.5,p[2]-f64::from(main[2])-0.5];
 let n=dir[0].hypot(dir[1])*target[0].hypot(target[1]);
 n>1e-8&&(dir[0]*target[0]+dir[1]*target[1])/n>=std::f64::consts::FRAC_1_SQRT_2
}
#[test]fn withered_beacon_foundations_require_exact_real_layers(){
 let top=[2,64,4];let mut b=std::collections::HashMap::new();
 for depth in 1..=4{for p in beacon_layer_positions(top,depth).unwrap(){b.insert(p,if depth==1{"minecraft:lapis_block"}else{"minecraft:iron_block"});}}
 assert_eq!(withered_pyramid_level(top,|p|b.get(&p).map(|s|s.to_string())),4);
 b.remove(&[2,61,4]);assert_eq!(withered_pyramid_level(top,|p|b.get(&p).map(|s|s.to_string())),2);
 b.insert([1,63,3],"minecraft:diamond_block");assert_eq!(withered_pyramid_level(top,|p|b.get(&p).map(|s|s.to_string())),0);
 assert_eq!(withered_support_color(top,|_|Some("minecraft:redstone_block".into())),Some(1));
 assert_eq!(withered_support_color(top,|p|Some(if p[0]==2{"minecraft:diamond_block"}else{"minecraft:emerald_block"}.into())),None);
 assert_eq!(withered_support_color(top,|_|Some("minecraft:gold_block".into())),None);
 assert_eq!(withered_pyramid_level([i32::MIN,64,0],|_|Some("minecraft:lapis_block".into())),0);
}
#[test]fn withered_support_direction_has_no_distance_cap(){
 let a=[0,64,0];let b=[8,64,0];
 assert_eq!(support_connection(a,b),Some(8.));
 assert!(support_connection(a,[33,64,0]).is_none());
 assert!(support_connection(a,[0,65,0]).is_none());
 assert!(support_sector(a,b,[100000.,64.,0.]));
 assert!(!support_sector(a,b,[-100000.,64.,0.]));
 assert!(!support_sector(a,b,[0.,64.,10000.]));
 assert!(!support_sector(a,b,[f64::NAN,64.,0.]));
}

// Source beacon-resummoned phase 4.0 gives three minutes without player
// attacks. Keep this independent from Formidibomb's death/recovery phase.
pub const RESUMMON_GRACE_TICKS:u32=3600;
pub const RESUMMON_GRACE_TAG:&str="ws_resummon_grace_";
pub fn resummon_grace_from_tags(tags:&[String])->u32{
 tags.iter().filter_map(|t|t.strip_prefix(RESUMMON_GRACE_TAG)?.parse::<u32>().ok())
  .map(|v|v.min(RESUMMON_GRACE_TICKS)).min().unwrap_or(0)
}
pub fn resummon_grace_step(ticks:u32)->u32{ticks.min(RESUMMON_GRACE_TICKS).saturating_sub(1)}
#[test]fn original_resummon_grace_is_independent_and_bounded(){
 assert_eq!(resummon_grace_from_tags(&["ws_stage_9".into(),"ws_recover_120".into()]),0);
 assert_eq!(resummon_grace_from_tags(&["ws_resummon_grace_3600".into()]),3600);
 assert_eq!(resummon_grace_from_tags(&["ws_resummon_grace_99999".into(),"ws_resummon_grace_1700".into()]),1700);
 assert_eq!(resummon_grace_from_tags(&["ws_resummon_grace_x".into()]),0);
 assert_eq!(resummon_grace_step(3600),3599);
 assert_eq!(resummon_grace_step(1),0);
 assert_eq!(resummon_grace_step(0),0);
}

#[test]fn chase_speed_is_distinct_bounded_and_preserves_normal_motion(){
 let d=Some([200.,0.]);let normal=flight_horizontal(10,d,[0.;2]);
 assert!(normal[0]<=0.36);
 let mut fast=[0.;2];
 for _ in 0..60 {fast=flight_horizontal_mode(10,d,fast,true);}
 assert!((fast[0]-super::chase::SPEED).abs()<1e-8);
 assert_eq!(flight_horizontal_mode(10,None,fast,true),[0.;2]);
 assert_eq!(flight_horizontal_mode(10,Some([513.,0.]),fast,true),[0.;2]);
 assert_eq!(flight_horizontal_mode(10,Some([34.,0.]),fast,true),[0.;2]);
 assert!(flight_horizontal_mode(10,Some([34.001,0.]),fast,true)[0]<=0.0010000001);
 assert_eq!(flight_horizontal_mode(8,d,[0.;2],true),flight_horizontal(8,d,[0.;2]));
 assert_eq!(flight_horizontal_mode(10,d,normal,false),flight_horizontal(10,d,normal));
}

#[test]fn passive_core_summons_never_advance_scripted_waves(){
 let mut f=CoreCheckpoint::initial();let copy=f;
 assert!(core_passive_due(201,1,f,100.));assert_eq!(f,copy);
 assert!(!core_passive_due(200,1,f,100.));assert!(!core_passive_due(201,0,f,100.));
 for hp in [0.,-1.,f32::NAN,f32::INFINITY]{assert!(!core_passive_due(201,1,f,hp));}
 f.begin(1);assert!(!core_passive_due(201,1,f,75.));f.ready=true;
 assert!(core_passive_due(201,1,f,75.));
 assert!(core_passive_room(5));assert!(!core_passive_room(6));assert!(!core_passive_room(999));
 for i in 0..4{assert_eq!(core_passive_kind(i),core_passive_kind(i+4))}
 assert_ne!(core_passive_kind(0),core_passive_kind(1));
}
#[test]fn passive_core_spawn_uses_same_arena_and_safe_spacing(){
 let c=[264.5,141.,520.5];assert!(core_passive_player_near(c,[264.,128.,542.]));
 assert!(!core_passive_player_near(c,[264.,128.,650.]));assert!(!core_passive_player_near(c,[f64::NAN;3]));
 let s=[275.,128.,522.];
 assert!(core_passive_spacing(s,&[[265.,128.,522.]],&[]));
 assert!(!core_passive_spacing(s,&[[274.,128.,522.]],&[]));
 assert!(!core_passive_spacing(s,&[[265.,128.,522.]],&[[275.,128.,523.]]));
 assert!(!core_passive_spacing(s,&[],&[]));
 assert!(!core_passive_spacing(s,&[[f64::NAN;3]],&[]));
}

#[cfg(test)]
mod sickness_acquisition_tests{
 use super::*;
 #[test]fn disabled_prevents_new_exposure_and_beam_infections(){
   for player in [true,false]{
    let mut s=Sickness::new(20.);
    for _ in 0..1000{s.advance(5,true,player,false);}
    assert!(!s.pending());assert!(!s.infect_from_pickups(player,false));
    s.advance(5,true,player,true);assert_eq!(s.exposure,5);
    s.advance(5,true,player,false);assert!(!s.pending());
    assert!(s.infect_from_pickups(player,true));assert!(!s.active());
   }
 }
 #[test]fn incubating_and_active_remain_persisted_while_disabled(){
   for player in [true,false]{
    let mut s=Sickness::new(20.);assert!(s.infect_from_pickups(player,true));
    for _ in 0..144{s.advance(5,true,player,false);}
    assert!(s.active());assert_eq!(s.loss,0);
    let mut s=Sickness::decode(&s.encode()).unwrap();
    for _ in 0..72{s.advance(5,false,player,false);}
    assert_eq!((s.target_health(),s.loss),(19.,1));assert!(!s.infect_from_pickups(player,false));
    s.cure();for _ in 0..20{s.advance(5,true,player,false);}
    assert_eq!((s.immunity,s.exposure),(0,0));
   }
 }
}

/// Original random entrance preference, adapted to the port's conservative
/// entrance zone. Exact Java coordinates/algorithm are not public. For a
/// loaded completed arena only, visit a bounded deterministic permutation
/// of the 9x8 area; every chosen cell must still pass actual host checks.
pub fn bowels_entry_candidates(arena:[i32;2],seed:u64)->Vec<[f64;3]>{
 if !valid_arena(arena){return Vec::new()}
 let mut out=Vec::with_capacity(16);
 let start=(seed%72) as usize;
 for i in 0..72{
  let index=(start+i*5)%72;
  let x=4+(index%9) as i32;let z=23+(index/9) as i32;
  if x==8&&z==26{continue}
  out.push([f64::from(arena[0]+x)+0.5,128.,f64::from(arena[1]+z)+0.5]);
  if out.len()==16{break}
 }
 out
}
pub fn select_bowels_entry(arena:[i32;2],enabled:bool,ready:bool,seed:u64,mut safe:impl FnMut([f64;3])->bool)->[f64;3]{
 let fixed=[f64::from(arena[0])+8.5,128.,f64::from(arena[1])+26.5];
 if !enabled||!ready{return fixed}
 bowels_entry_candidates(arena,seed).into_iter().find(|&p|safe(p)).unwrap_or(fixed)
}
#[cfg(test)]
mod bowels_entry_switch_tests{
 use super::*;
 #[test]fn disabled_ordinary_timer_pauses_and_never_closes_active_or_forced_final(){
  let (mut open,mut elapsed,mut need)=(false,0,0);
  bowels_hole_step(7,false,false,true,6,0,&mut open,&mut elapsed,&mut need);
  assert_eq!((open,elapsed,need),(false,0,0));
  bowels_hole_step(7,false,true,true,6,0,&mut open,&mut elapsed,&mut need);
  assert_eq!((open,elapsed,need),(false,1,7200));
  for _ in 0..100{bowels_hole_step(7,false,false,true,30,99,&mut open,&mut elapsed,&mut need);}
  assert_eq!((open,elapsed,need),(false,1,7200));
  bowels_hole_step(7,false,true,false,30,99,&mut open,&mut elapsed,&mut need);
  assert_eq!((open,elapsed,need),(false,2,7200));
  bowels_hole_step(7,true,false,false,6,0,&mut open,&mut elapsed,&mut need);
  assert_eq!((open,elapsed,need),(true,2,7200));
  bowels_hole_step(7,false,false,true,6,0,&mut open,&mut elapsed,&mut need);
  assert_eq!((open,elapsed,need),(true,2,7200));
 }
 #[test]fn bounded_random_entry_falls_back_on_unknown_unsafe_or_disabled(){
  let arena=[256,512];let fixed=[264.5,128.,538.5];
  for seed in 0..72{
   let v=bowels_entry_candidates(arena,seed);
   assert_eq!(v.len(),16);
   for (i,p) in v.iter().enumerate(){
    assert_eq!(arena_at(*p),arena);assert_ne!(*p,fixed);
    assert!(!v[..i].contains(p));assert_eq!(p[1],128.);
   }
   assert_eq!(select_bowels_entry(arena,true,true,seed,|p|p==v[4]),v[4]);
  }
  assert_ne!(bowels_entry_candidates(arena,0)[0],bowels_entry_candidates(arena,1)[0]);
  assert_eq!(select_bowels_entry(arena,false,true,0,|_|panic!("disabled must not probe")),fixed);
  assert_eq!(select_bowels_entry(arena,true,false,0,|_|panic!("unready must not probe")),fixed);
  let mut checks=0;assert_eq!(select_bowels_entry(arena,true,true,0,|_|{checks+=1;false}),fixed);assert_eq!(checks,16);
  assert!(bowels_entry_candidates([1,0],0).is_empty());
  assert!(bowels_entry_candidates([-256,512],0).is_empty());
  assert_eq!(bowels_entry_candidates([262144,262144],0).len(),16);
 }
}
