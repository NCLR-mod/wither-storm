//! Additional CWSM infection route: repeated distinct tractor-beam pickups.
//! CWSM documents six pickups in a brief period, but not the precise period.
//! 60 seconds and a 12-tick contact gap are explicit NCLR adaptations.
use super::*;
use std::collections::VecDeque;
const PICKUPS:usize=6;
const WINDOW:u64=1200;
const CONTACT_GAP:u64=12; // Normal main-storm pull sampling is at most six ticks apart.
const MAX_TRACKED:usize=4096;
#[derive(Default)]
struct History { dim:String, previous:Option<u64>, contacts:VecDeque<u64> }
impl History {
    fn observe(&mut self, dim:&str, now:u64)->bool{
        if self.dim!=dim || self.previous.is_some_and(|p|p>now){
            *self=Self{dim:dim.to_owned(),..Self::default()};
        }
        while self.contacts.front().is_some_and(|t|now.saturating_sub(*t)>WINDOW){self.contacts.pop_front();}
        let fresh=self.previous.is_none_or(|p|now.saturating_sub(p)>CONTACT_GAP);
        self.previous=Some(now);
        if fresh{
            if self.contacts.len()>=PICKUPS{self.contacts.pop_front();}
            self.contacts.push_back(now);
        }
        self.contacts.len()>=PICKUPS
    }
    fn retained(&self,now:u64)->bool{self.previous.is_some_and(|p|now>=p && now-p<=WINDOW)}
}
static CONTACTS:LazyLock<Mutex<HashMap<u128,History>>>=LazyLock::new(||Mutex::new(HashMap::new()));
pub(crate) fn reset(){lock(&CONTACTS).clear();}
pub(crate) fn forget(host:&mut dyn ServerHost,e:EntityRef){if let Some(uuid)=e.uuid(host){lock(&CONTACTS).remove(&uuid);}}
pub(crate) fn prune(now:u64){lock(&CONTACTS).retain(|_,h|h.retained(now));}
// Called ONLY after the existing real root beam's native velocity write succeeds.
// Multiple heads and roots share a victim UUID; continuous pulls are one pickup.
pub(crate) fn pulled(host:&mut dyn ServerHost,p:PlayerRef,now:u64){
    if !server_config::current().wither_sickness_enabled{return}
    let e=p.entity();
    if !logic::beam_player_eligible(p.is_creative(host),p.is_spectator(host),e.is_alive(host)){return}
    let (Some(uuid),Some(level),Some(l))=(e.uuid(host),e.level(host),host.living(e))else{return};
    let mut contacts=lock(&CONTACTS);
    if !contacts.contains_key(&uuid)&&contacts.len()>=MAX_TRACKED{return}
    let reached=contacts.entry(uuid).or_default().observe(level.dimension_id(),now);
    drop(contacts);
    if !reached{return}
    // On the sixth pickup, use the same persistent, latent infection state as
    // proximity exposure. No instant HP loss, never overwrite active disease.
    let mut state=read_player_sickness(host,p).unwrap_or_else(||logic::Sickness::new(sickness_base(host,l)));
    let changed=if state.infect_from_pickups(true,true){save_player_sickness(host,p,state)}else{true};
    if changed{lock(&CONTACTS).remove(&uuid);}
}

/// Ordinary live mobs use their own persistent latent sickness; never
/// reinterpret a player entity with an unknown game mode as a mob.
pub(crate) fn pulled_mob(host:&mut dyn ServerHost,e:EntityRef,now:u64){
 if !server_config::current().wither_sickness_enabled{return}
 if e.is_alive(host)!=Some(true){return}
 let (Some(uuid),Some(level),Some(l),Some(kind),Some(tags))=(e.uuid(host),e.level(host),host.living(e),e.kind(host),e.tags(host))else{return};
 let kind=kind.id(host);
 if kind=="minecraft:player"||kind.starts_with("wither_storm:")||logic::sickness_immune(&kind)||core_guard_slot(&tags).is_some()||
   defense_slot(&tags).is_some()||defense_part(&tags).is_some()||tags.iter().any(|t|matches!(t.as_str(),"ws_core"|"ws_minion"|"ws_symbiont"|"wither_storm"|"ws_infected"|FRAGMENT_MARK|SICKENED_TAG)){return}
 let mut contacts=lock(&CONTACTS);
 if !contacts.contains_key(&uuid)&&contacts.len()>=MAX_TRACKED{return}
 let reached=contacts.entry(uuid).or_default().observe(level.dimension_id(),now);
 drop(contacts);
 if !reached{return}
 let mut state=mob_sickness(&tags).unwrap_or_else(||logic::Sickness::new(sickness_base(host,l)));
 let changed=if state.infect_from_pickups(false,true){save_mob_sickness(host,e,&tags,state)}else{true};
 if changed{lock(&CONTACTS).remove(&uuid);}
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn six_separate_contacts_required(){
        let mut h=History::default();
        for n in 0..5 {assert!(!h.observe("a",n*40));assert!(!h.observe("a",n*40+1));}
        assert!(h.observe("a",200));
    }
    #[test] fn continuous_or_overlapping_pulls_do_not_count(){
        let mut h=History::default();
        for n in (0..1800).step_by(6){assert!(!h.observe("a",n));assert!(!h.observe("a",n));}
        assert!(h.contacts.len()<=1);
    }
    #[test] fn expires_old_contacts_and_isolates_dimensions(){
        let mut h=History::default();
        for n in 0..5{assert!(!h.observe("a",n*40));}
        assert!(!h.observe("a",1301));
        assert!(!h.observe("b",1340));
        assert_eq!(h.contacts.len(),1);
        assert!(!h.retained(2700));
    }
    #[test] fn consumes_only_uninfected_nonimmune_state(){
        let mut s=logic::Sickness::new(20.);
        assert!(s.infect_from_pickups(true,true));assert_eq!(s.exposure,600);
        assert!(!s.active());assert!(!s.infect_from_pickups(true,true));
        s.advance(1,false,true,true);assert_eq!(s.incubation,1);assert_eq!(s.loss,0);
        s.cure();assert!(!s.infect_from_pickups(true,true));assert_eq!(s.exposure,0);
        let mut m=logic::Sickness::new(40.);
        assert!(m.infect_from_pickups(false,true));assert_eq!(m.exposure,420);
        assert_eq!(logic::Sickness::decode(&m.encode()),Some(m));
    }
}
