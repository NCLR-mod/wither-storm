//! Upstream CWSM 3.3 Block Cluster Revamps: no terrain clusters near
//! Withered Symbionts. The published changelog does not give a radius.
//! For this NCLR port, use a bounded 24-block arena. No terrain/entity
//! scans, no persistent region claiming, and no change to boss attacks.
use super::*;
const ARENA_RADIUS:f64=24.;
const HALF_BLOCK_DIAGONAL:f64=0.8660254037844386;
static LIVE:LazyLock<Mutex<HashMap<u32,u128>>>=LazyLock::new(||Mutex::new(HashMap::new()));

pub(super) fn observe(id:u32,uuid:u128){
    if id!=0&&uuid!=0 {lock(&LIVE).insert(id,uuid);}
}
pub(super) fn reset(){lock(&LIVE).clear();}
fn entries()->Vec<(u32,u128)>{lock(&LIVE).iter().map(|(&id,&uuid)|(id,uuid)).collect()}
fn actual(h:&dyn ServerHost,id:u32,uuid:u128)->Option<EntityRef>{
    let e=h.entity(id)?;
    (e.known_uuid(h)==Some(uuid)&&e.kind(h).is_some_and(|k|k.id(h)==SYMBIONT_TYPE)
      &&e.is_alive(h)==Some(true)).then_some(e)
}
/// Only on the existing server-tick spine, not from a loaned entity event.
pub(super) fn prune(h:&dyn ServerHost){
    for (id,uuid) in entries(){
        if actual(h,id,uuid).is_none(){
            let mut map=lock(&LIVE);
            if map.get(&id)==Some(&uuid){map.remove(&id);}
        }
    }
}
#[derive(Default)]
pub(super) struct Arena(Vec<[f64;3]>);
impl Arena{
    pub(super) fn point(&self,p:[f64;3],padding:f64)->bool{
        if !p.iter().all(|v|v.is_finite())||!padding.is_finite()||padding<0. {return true}
        let radius=ARENA_RADIUS+padding;
        let rr=radius*radius;
        self.0.iter().any(|at|logic::distance_sq(*at,p)<=rr)
    }
    pub(super) fn block(&self,b:[i32;3])->bool{
        self.point(b.map(|v|v as f64+0.5),HALF_BLOCK_DIAGONAL)
    }
    pub(super) fn cluster(&self,b:[i32;3],radius:f64)->bool{
        self.point(b.map(|v|v as f64+0.5),radius+HALF_BLOCK_DIAGONAL)
    }
}
/// Resolve actual loaded bosses at the start of the existing terrain batch.
/// The ID index is populated on join, native summons and ordinary adoption.
/// Revalidate native UUID, kind, life and level; dead or unloaded bosses do
/// not freeze the world. No calls per voxel, no all-entity or chunk query.
pub(super) fn snapshot(h:&dyn ServerHost,level:LevelRef)->Arena{
    let mut arena=Arena::default();
    for (id,uuid) in entries(){
        let Some(e)=actual(h,id,uuid)else{continue};
        if e.level(h)!=Some(level){continue}
        if let Some(p)=e.position(h).filter(|p|p.iter().all(|v|v.is_finite())){
            arena.0.push(p);
        }
    }
    arena
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]fn original_cluster_exclusion_checks_full_extent(){
        let a=Arena(vec![[0.5,64.5,0.5]]);
        assert!(a.block([24,64,0]));assert!(!a.block([25,64,0]));
        assert!(!a.block([0,90,0]));assert!(a.block([0,40,0]));
        assert!(!a.block([18,64,18]));
        assert!(!a.block([28,64,0]));assert!(a.cluster([28,64,0],4.));
        assert!(!a.cluster([30,64,0],5.));
        assert!(a.point([24.5,64.5,0.5],0.));
    }
    #[test]fn current_boss_position_drives_each_batch(){
        let before=Arena(vec![[0.5,64.5,0.5]]);
        let after=Arena(vec![[100.5,64.5,0.5]]);
        assert!(before.block([0,64,0]));assert!(!after.block([0,64,0]));
        assert!(!before.block([100,64,0]));assert!(after.block([100,64,0]));
        let empty=Arena::default();assert!(!empty.block([100,64,0]));
        let two=Arena(vec![[0.5,64.5,0.5],[100.5,64.5,0.5]]);
        assert!(two.block([100,64,0]));assert!(two.block([0,64,0]));assert!(!two.block([50,64,0]));
        assert!(empty.point([f64::NAN,0.,0.],0.));
    }
}
