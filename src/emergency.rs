//! CWSM's hunchback emergency evolution. The author's 3.4 changelog and
//! public progression description state that depleting the early boss's HP
//! transforms it to phase 4, not a completed final victory.
use super::*;

pub(crate) const MARKER:&str="ws_emergency_phase4_v1";
const ADVANCEMENT:&str="wither_storm:a_nasty_surprise";
const PHASE4_STAGE:u8=9;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
struct Plan {stage:u8, consumed:u64}
fn plan(stage:u8,consumed:u64,dying:bool,lethal:bool,recovery:u32,core:bool,damage:&str)->Option<Plan>{
    // The same administrative bypasses as the existing damage hook. Do not
    // resurrect a real final victory or an operator/void removal.
    if stage>=PHASE4_STAGE||dying||lethal||recovery!=0||core||
        matches!(damage,"minecraft:out_of_world"|"minecraft:generic_kill"){return None}
    Some(Plan{stage:PHASE4_STAGE,consumed:consumed.max(STAGE_REQ[PHASE4_STAGE as usize])})
}
/// Marker is written first after the actual zero-health entity has been
/// rescued. It is the durable lower bound if either regular stage/consumed
/// tag write is interrupted. Final core/collapse/recovery handling takes
/// precedence at the caller, and the explicit debug stage command clears it.
pub(crate) fn recovered_progress(stage:u8,consumed:u64,marked:bool)->(u8,u64,bool){
    if !marked{return (stage,consumed,false)}
    let target_stage=stage.max(PHASE4_STAGE);
    let target_consumed=consumed.max(STAGE_REQ[PHASE4_STAGE as usize]);
    (target_stage,target_consumed,stage!=target_stage||consumed!=target_consumed)
}
fn apply_state(st:&mut ServerStorm,p:Plan,hp:f32){
    st.stage=p.stage;st.consumed=p.consumed;
    // Keep age, identity, actual accumulated terrain, flight, and position.
    // Newly transformed heads must not inherit an early head's injury or
    // target geometry. Active clusters are deliberately not destroyed.
    st.last_hp=hp;st.hurt=0;st.evolve_anim=34;st.shake=20;
    st.head_injury=[0;3];st.head_hits=[0;3];st.head_need=[0;3];
    st.head_atk_cd=[0;3];st.head_bite=[0;3];st.head_roar=[45,0,0];
    st.head_roar_cd=server_config::initial_roar_cooldowns(server_config::current(),st.age);st.next_roar=120;
    st.head_rays=[None;3];st.beam_contacts.clear();st.head_ray_stage=255;st.last_target_pos=None;
    st.pickup_cd=[0;3];
}
// Failures of native health/attribute or ordinary checkpoint writes can be
// retried without touching unrelated entities. No periodic whole-level scan.
#[derive(Clone)]
struct Repair {uuid:u128, dim:String, full:bool}
static PENDING:LazyLock<Mutex<HashMap<u32,Repair>>>=LazyLock::new(||Mutex::new(HashMap::new()));
pub(crate) fn reset(){lock(&PENDING).clear();}
pub(crate) fn forget(id:u32){lock(&PENDING).remove(&id);}

fn marked(host:&dyn ServerHost,e:EntityRef)->bool{
    e.tags(host).is_some_and(|t|t.iter().any(|t|t==MARKER))
}
fn native_stats(host:&mut dyn ServerHost,e:EntityRef,stage:u8,full:bool)->(bool,bool){
    let Some(l)=host.living(e)else{return (false,false)};
    let max=max_health_for(stage)as f64;let armor=armor_for(stage);
    if l.attribute_base(host,"minecraft:max_health").is_none_or(|v|(v-max).abs()>=0.01){let _=l.set_attribute_base(host,"minecraft:max_health",max);}
    if l.attribute_base(host,"minecraft:armor").is_none_or(|v|(v-armor).abs()>=0.01){let _=l.set_attribute_base(host,"minecraft:armor",armor);}
    let max_ok=l.attribute_base(host,"minecraft:max_health").is_some_and(|v|(v-max).abs()<0.01);
    let armor_ok=l.attribute_base(host,"minecraft:armor").is_some_and(|v|(v-armor).abs()<0.01);
    let hp_ok=if full{
        let Some(target)=l.max_health(host).filter(|v|v.is_finite()&&*v>0.)else{return (false,false)};
        l.set_health(host,target)&&l.health(host).is_some_and(|hp|hp>0.&&(hp-target).abs()<0.01)
    }else{l.health(host).is_some_and(|hp|hp>0.)};
    (max_ok&&armor_ok&&hp_ok,max_ok&&hp_ok)
}
fn save_progress(host:&mut dyn ServerHost,e:EntityRef,stage:u8,consumed:u64)->bool{
    set_stage_tag(host,e,stage,stage);
    let saved=save_consumed_tag(host,e,consumed);
    let st=stage_tag(stage);let c=format!("ws_c_{consumed}");
    let read_back=e.tags(host).is_some_and(|v|v.iter().any(|t|t==&st)&&v.iter().any(|t|t==&c));
    if saved&&read_back{
        if let Some(state)=lock(&STORMS).get_mut(&e.id()){state.tagged_consumed=consumed;}
        true
    }else{false}
}
fn schedule_repair(host:&mut dyn ServerHost,e:EntityRef,full:bool){
    let (Some(uuid),Some(level))=(e.uuid(host),e.level(host))else{return};
    lock(&PENDING).insert(e.id(),Repair{uuid,dim:level.dimension_id().to_string(),full});
}
/// Called for a loaded marker-bearing root, only after the final
/// collapse/recovery checks. A previous interrupted transition can be healed
/// and checkpointed without replaying the sound or awarding another player.
pub(crate) fn adopted(host:&mut dyn ServerHost,e:EntityRef,stage:u8,consumed:u64,repair:bool){
    if !marked(host,e){return}
    let (stats,full_done)=native_stats(host,e,stage,repair);
    let save=save_progress(host,e,stage,consumed);
    if !stats||!save{schedule_repair(host,e,repair&&!full_done);}
}
pub(crate) fn tick(host:&mut dyn ServerHost,now:u64){
    if now%20!=0{return}
    let pending:Vec<_>=lock(&PENDING).iter().map(|(&id,r)|(id,r.clone())).collect();
    for (id,r) in pending{
        let Some(e)=host.entity(id).filter(|e|e.uuid(host)==Some(r.uuid)&&
            e.level(host).is_some_and(|lv|lv.dimension_id()==r.dim))else{forget(id);continue};
        let Some((stage,consumed))=lock(&STORMS).get(&id)
            .filter(|s|s.stage>=PHASE4_STAGE&&!s.dying&&!s.lethal_pending&&s.recovery_ticks==0)
            .map(|s|(s.stage,s.consumed))else{forget(id);continue};
        if !marked(host,e){forget(id);continue}
        let (stats,full_done)=native_stats(host,e,stage,r.full&&stage==PHASE4_STAGE);
        let saved=save_progress(host,e,stage,consumed);
        if stats&&saved{forget(id);}
        else if full_done||stage!=PHASE4_STAGE{if let Some(p)=lock(&PENDING).get_mut(&id){p.full=false;}}
    }
}
fn player_weapon_hit(damage:&str,causing:i32,direct:i32,projectile:bool)->bool{
    causing>0&&((damage=="minecraft:player_attack"&&direct==causing)||
        (projectile&&direct>0&&direct!=causing))
}
fn grant(host:&mut dyn ServerHost,level:LevelRef,source:&HurtSource<'_>){
    let projectile=Identifier::parse("minecraft:is_projectile").ok().and_then(|id|host.tags().key(&id))
        .and_then(|tag|host.tags().damage_type_in_tag(source.damage_type,tag))
        .unwrap_or_else(||matches!(source.damage_type,"minecraft:arrow"|"minecraft:trident"|"minecraft:mob_projectile"|"minecraft:thrown"|"minecraft:fireworks"|"minecraft:fireball"));
    if !player_weapon_hit(source.damage_type,source.causing,source.direct,projectile){return}
    let Some(p)=host.players().server_players().iter().copied().find(|p|p.entity().id()==source.causing as u32)else{return};
    if p.entity().level(host).is_none_or(|lv|lv.dimension_id()!=level.dimension_id())||p.is_spectator(host)!=Some(false)||p.is_fake(host)!=Some(false){return}
    if let Ok(id)=Identifier::parse(ADVANCEMENT){let _=p.award_advancement(host,&id,Some("emergency_evolution"));}
}
/// True means the death hook must CANCEL. NCLR leaves health exactly where
/// the listener set it: cancel alone would remove an unhealed body in 20t.
pub(crate) fn intercept(host:&mut dyn ServerHost,event:&LivingDeathEvent<'_>)->bool{
    let id=event.entity;
    let Some((p,dim))=lock(&STORMS).get(&id).and_then(|s|plan(s.stage,s.consumed,s.dying,s.lethal_pending,s.recovery_ticks,
        s.core_id.is_some()||s.final_torn,event.source.damage_type).map(|p|(p,s.dimension.clone())))else{return false};
    let Some(e)=host.entity(id)else{return false};
    let (Some(level),Some(tags),Some(living),Some(uuid))=(e.level(host),e.tags(host),host.living(e),e.uuid(host))else{return false};
    if level.dimension_id()!=dim||!tags.iter().any(|t|t=="wither_storm")||
        tags.iter().any(|t|t==FRAGMENT_MARK||t=="ws_core_defeated"||t=="ws_core")||
        logic::collapse_checkpoint(&tags).is_some()||
        victory_status(uuid).is_some(){return false}
    let Some(kind)=e.kind(host).map(|k|k.id(host))else{return false};
    if !matches!(kind.as_str(),"wither_storm:wither_storm"|"minecraft:wither"){return false}
    // If another listener already rescued the body, respect its real health
    // and do not grant the challenge or lower the rescued HP.
    if living.health(host).is_some_and(|hp|hp.is_finite()&&hp>0.){return true}
    // Native death is about to run. First restore actual positive health and
    // read it back. Never claim a survived cancelled death at zero HP.
    if !living.set_health(host,1.0)||living.health(host).is_none_or(|hp|!hp.is_finite()||hp<=0.){return false}
    // The persistent lower bound is the commit point. If it cannot be saved,
    // preserve the living early boss at one HP (no loot), rather than claiming
    // an evolution that could vanish on restart. The next real hit can retry.
    if !tags.iter().any(|t|t==MARKER)&&!e.add_tag(host,MARKER){return true}
    if !marked(host,e){return true}
    let Some((bar_id,yaw,pitch))=({
        let mut map=lock(&STORMS);
        map.get_mut(&id).filter(|s|s.stage<PHASE4_STAGE&&!s.dying&&!s.lethal_pending&&s.recovery_ticks==0).map(|s|{
            apply_state(s,p,1.);
            (s.bar_id.clone(),s.look_yaw,s.look_pitch)
        })
    })else{return true};
    let (stats,full_done)=native_stats(host,e,p.stage,true);
    let saved=save_progress(host,e,p.stage,p.consumed);
    if !stats||!saved{schedule_repair(host,e,!full_done);}
    if let Some(hp)=living.health(host){if let Some(s)=lock(&STORMS).get_mut(&id){s.last_hp=hp;}}
    if let Some(pos)=e.position(host){
        // Only existing user-provided evolution sounds/particles and the
        // existing phase-4 model; no new audio, no extra geometry.
        play_sound(host,level,"wither_storm:wither_storm_evolves",[pos[0],pos[1]+8.,pos[2]],6.,0.6);
        play_block_sound(host,level,"wither_storm:block_cluster_shake",[pos[0],pos[1]+2.,pos[2]],3.,0.8);
        send_particles(host,level,0,[pos[0],pos[1]+12.,pos[2]],[5.,6.,5.],0.6,80);
    }
    let title=stage_title_progress(p.stage,p.consumed);
    let _=e.set_custom_name(host,Some(Text::literal(title.clone())));
    if let Some(bar)=host.boss_bar(&bar_id){
        let _=bar.set_name(host,Text::literal(title));
        let pct=living.health(host).zip(living.max_health(host)).map_or(1,|(hp,max)|((hp/max.max(1.))*100.).round()as i32);
        let _=bar.set_value(host,pct.clamp(0,100));
    }
    sync_state(host,id,p.stage,yaw,pitch,level);
    grant(host,level,event.source);
    true
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn all_early_stages_force_original_phase_four(){
        for stage in 0..9{
            let p=plan(stage,STAGE_REQ[stage as usize],false,false,0,false,"minecraft:player_attack").unwrap();
            assert_eq!(p,Plan{stage:9,consumed:18800});
        }
        // Preserve already recorded mass rather than lowering it.
        assert_eq!(plan(8,20_000,false,false,0,false,"minecraft:arrow").unwrap().consumed,20_000);
        assert_eq!(plan(3,1,false,false,0,false,"minecraft:fall").unwrap().stage,9);
    }
    #[test]fn final_and_administrative_deaths_never_resurrect(){
        for stage in 9..=16{assert!(plan(stage,100_000,false,false,0,false,"minecraft:player_attack").is_none());}
        for dmg in ["minecraft:generic_kill","minecraft:out_of_world"]{assert!(plan(3,250,false,false,0,false,dmg).is_none())}
        assert!(plan(3,10,true,false,0,false,"minecraft:arrow").is_none());
        assert!(plan(3,10,false,true,0,false,"minecraft:arrow").is_none());
        assert!(plan(3,10,false,false,1,false,"minecraft:arrow").is_none());
        assert!(plan(3,10,false,false,0,true,"minecraft:arrow").is_none());
    }
    #[test]fn durable_marker_repairs_only_an_incomplete_normal_checkpoint(){
        assert_eq!(recovered_progress(8,3500,true),(9,18800,true));
        assert_eq!(recovered_progress(9,3500,true),(9,18800,true));
        assert_eq!(recovered_progress(3,25000,true),(9,25000,true));
        assert_eq!(recovered_progress(9,18800,true),(9,18800,false));
        assert_eq!(recovered_progress(15,900_000,true),(15,900_000,false));
        assert_eq!(recovered_progress(3,250,false),(3,250,false));
    }
    #[test]fn transition_keeps_identity_time_mass_and_clears_old_head_state(){
        let mut s=ServerStorm{
            stage:8,age:2200,bar_id:"wither_storm:bar_77".into(),last_hp:0.,dimension:"minecraft:overworld".into(),
            look_yaw:12.,look_pitch:3.,consumed:3510,tagged_consumed:3500,final_torn:false,dying:false,death_ticks:0,
            recovery_ticks:0,resummon_grace:0,lethal_pending:false,core_id:None,hurt:8,core_hp:0.,head_roar:[4,5,6],next_roar:22,
            head_bite:[2,3,4],eat_anim:6,evolve_anim:0,vx:0.2,vy:-0.1,vz:0.4,target_id:Some(123),
            last_target_pos:Some([1.,2.,3.]),head_rays:[None;3],beam_contacts:Vec::new(),head_ray_stage:8,chase:chase::Chase::new(3),
            hole_open:false,hole_timer:0,hole_need:0,shot_cd:34,head_injury:[70,0,0],head_hits:[1,0,0],
            head_need:[2,3,3],head_atk_cd:[12,0,0],head_roar_cd:[1,2,3],pickup_cd:[5,6,7],shake:1,
        };
        apply_state(&mut s,plan(8,3510,false,false,0,false,"minecraft:arrow").unwrap(),1.);
        assert_eq!(s.stage,9);assert_eq!(s.consumed,18800);assert_eq!(s.age,2200);
        assert_eq!(s.bar_id,"wither_storm:bar_77");assert_eq!(s.dimension,"minecraft:overworld");
        assert_eq!(s.target_id,Some(123));assert_eq!((s.vx,s.vy,s.vz),(0.2,-0.1,0.4));
        assert_eq!(s.head_injury,[0;3]);assert_eq!(s.head_hits,[0;3]);assert_eq!(s.head_ray_stage,255);
        assert!(s.last_target_pos.is_none());assert_eq!(s.evolve_anim,34);assert_eq!(s.shake,20);
        assert!(!s.dying&&!s.lethal_pending&&s.core_id.is_none());
        assert_eq!(s.tagged_consumed,3500); // updated only after actual durable readback
    }
    #[test]fn achievement_requires_actual_player_weapon_source(){
        assert!(player_weapon_hit("minecraft:player_attack",7,7,false));
        assert!(player_weapon_hit("minecraft:arrow",7,44,true));
        assert!(!player_weapon_hit("minecraft:arrow",0,44,true));
        assert!(!player_weapon_hit("minecraft:arrow",7,0,true));
        assert!(!player_weapon_hit("minecraft:mob_attack",7,7,false));
        assert!(!player_weapon_hit("minecraft:generic_kill",7,7,false));
        assert!(!player_weapon_hit("minecraft:player_explosion",7,44,false));
    }
}
