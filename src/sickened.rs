//! Field sickened are a faction, separate from the scripted bowels fight.
//! CWSM 3.3/3.4 changelogs describe their targeting, wither on hits,
//! spreading on kills, and recovery on kills. The vanilla templates remain.
use super::*;

const FIELD_RADIUS: f64 = 24.0;
const AWARENESS_BONUS: f64 = 8.0;
const AWARENESS_ID: &str = "wither_storm:sickened_awareness";
// CWSM 3.5 increased the awareness radius of most sickened mobs. The
// changelog does not publish numeric values or the exact exceptions.
// NCLR adaptation: 24 -> 32 blocks for standard converted field mobs;
// leave flying phantom and the two golem templates' unusual AI alone.
// Never boost scripted bowels creatures or mere incubating infection.
fn awareness_kind(kind:&str)->bool {
    logic::sickened_kind(kind) && !matches!(kind,"minecraft:phantom"|"minecraft:iron_golem"|"minecraft:snow_golem")
}
pub(crate) fn awareness_radius(kind:&str,tags:&[String])->f64 {
    if awareness_kind(kind)&&field(tags){FIELD_RADIUS+AWARENESS_BONUS}else{FIELD_RADIUS}
}
#[derive(Debug,PartialEq,Eq)]
enum AwarenessChange{Keep,Set,Remove}
fn awareness_change(modifiers:&[AttributeModifier],enabled:bool)->AwarenessChange{
    let Ok(id)=Identifier::parse(AWARENESS_ID)else{return AwarenessChange::Keep};
    let existing=modifiers.iter().find(|v|v.id==id);
    match (enabled,existing){
        (true,Some(v)) if v.amount==AWARENESS_BONUS&&v.operation==AttributeOperation::AddValue=>AwarenessChange::Keep,
        (true,_)=>AwarenessChange::Set,
        (false,Some(_))=>AwarenessChange::Remove,
        (false,None)=>AwarenessChange::Keep,
    }
}
fn awareness_modifier(host:&mut dyn ServerHost,e:EntityRef,enabled:bool){
    let Some(l)=host.living(e)else{return};
    let attr="minecraft:follow_range";
    let Some(modifiers)=l.attribute_modifiers(host,attr)else{return};
    let Ok(id)=Identifier::parse(AWARENESS_ID)else{return};
    match awareness_change(&modifiers,enabled){
        AwarenessChange::Set=>{let _=l.replace_attribute_modifier(host,attr,AttributeModifier::new(id,AWARENESS_BONUS,AttributeOperation::AddValue),ModifierLifetime::Transient);}
        AwarenessChange::Remove=>{let _=l.remove_attribute_modifier(host,attr,&id);}
        AwarenessChange::Keep=>{}
    }
}
// One attribute lookup on supported kinds during the existing 100-tick
// scan. No extra entity scan, no base overwrite or saved permanent boost.
pub(crate) fn refresh_awareness(host:&mut dyn ServerHost,e:EntityRef,kind:&str,tags:&[String]){
    if awareness_kind(kind){awareness_modifier(host,e,field(tags));}
}
pub(crate) fn clear_awareness(host:&mut dyn ServerHost,e:EntityRef){
    if e.kind(host).is_some_and(|k|awareness_kind(&k.id(host))){awareness_modifier(host,e,false);}
}
const MAX_FIELD_SEARCHES: usize = 32;
const MAX_CANDIDATES: usize = 96;
const KILL_HEAL: f32 = 3.0; // NCLR approximation, upstream public changelog gives no value.
const WITHER_TICKS: i32 = 100;
#[derive(Clone)]
struct DeathCandidate {
    victim_uuid: u128,
    kind: String,
    name: String,
    dim: String,
    pos: [f64; 3],
    attacker: Option<(u32, u128)>,
    tick: u64,
    damage_type: String,
    legacy: bool,
    allow_new_sickness: bool,
    villager_trade: Option<Compound>,
}
#[derive(Clone)]
struct AttackTarget { attacker_uuid:u128, target_id:u32, target_uuid:u128, dim:String, expires:u64 }
static TARGETS:LazyLock<Mutex<HashMap<u32,AttackTarget>>>=LazyLock::new(||Mutex::new(HashMap::new()));
static HITS:LazyLock<Mutex<Vec<(u32,AttackTarget,bool)>>>=LazyLock::new(||Mutex::new(Vec::new()));
static PENDING: LazyLock<Mutex<HashMap<u32, DeathCandidate>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
pub(crate) fn invalidate_pending_acquisition(){
    for c in lock(&PENDING).values_mut(){c.allow_new_sickness=false;}
}
fn conversion_enabled(c:&DeathCandidate,acquire:bool)->bool{
    c.legacy||(c.allow_new_sickness&&acquire)
}

fn special(tags: &[String]) -> bool {
    tags.iter().any(|t| matches!(t.as_str(),
        "wither_storm" | FRAGMENT_MARK | "ws_core" | "ws_core_mob" |
        "ws_core_visual" | "ws_minion" | "ws_symbiont" | "ws_symbiont_add") ||
        t.starts_with("ws_core_guard_")) ||
        defense_slot(tags).is_some() || defense_part(tags).is_some()
}
fn sickened(tags: &[String]) -> bool { tags.iter().any(|t| t == SICKENED_TAG) }
pub(crate) fn field(tags: &[String]) -> bool { sickened(tags) && !special(tags) }
// CWSM 3.5: the source's undead sickened variants cannot drown, and
// sickened bees and cats do not take fall damage. Do not grant immunity to
// ordinary mobs, incubating sickness, combat damage, or unrelated magic.
// The actual victim is borrowed out of the level during WASM damage hooks,
// so use its real level-owned attachment rather than trusting network IDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct EnvironmentPermit { uuid: u128, variant: u8 }
fn vulnerable_variant(kind: &str) -> Option<u8> {
    match kind {
        "minecraft:zombie" => Some(1),
        "minecraft:skeleton" => Some(2),
        "minecraft:phantom" => Some(3),
        "minecraft:bee" => Some(4),
        "minecraft:cat" => Some(5),
        _ => None,
    }
}
fn protected_environment(variant: u8, damage: &str) -> bool {
    match variant {
        1..=3 => damage == "minecraft:drown",
        4|5 => damage == "minecraft:fall",
        _ => false,
    }
}
fn encode_permit(p: &EnvironmentPermit) -> Result<Compound, AttachmentError> {
    Ok(Compound::from([
        ("uuid".into(), Tag::String(format!("{:032x}", p.uuid).as_str().into())),
        ("variant".into(), Tag::Byte(p.variant as i8)),
    ]))
}
fn decode_permit(tag: &Compound) -> Result<EnvironmentPermit, AttachmentError> {
    let uuid = match tag.get(&"uuid".into()) {
        Some(Tag::String(s)) => u128::from_str_radix(&s.to_string_lossy(), 16).ok().filter(|u| *u != 0),
        _ => None,
    }.ok_or(AttachmentError::Decode)?;
    let variant = match tag.get(&"variant".into()) {
        Some(Tag::Byte(v)) if (1..=5).contains(v) => *v as u8,
        _ => return Err(AttachmentError::Decode),
    };
    Ok(EnvironmentPermit { uuid, variant })
}
static ENVIRONMENT: AttachmentType<EnvironmentPermit> = AttachmentType {
    namespace: "wither_storm", name: "sickened_environment_v1",
    default: || EnvironmentPermit { uuid: 0, variant: 0 },
    codec: Some(AttachmentCodec { encode: encode_permit, decode: decode_permit }),
    copy_on_death: false, sync: false,
};
pub(crate) fn refresh_environment(host: &mut dyn ServerHost, e: EntityRef, kind: &str, tags: &[String]) {
    let Some(variant) = vulnerable_variant(kind) else { return };
    let holder = Holder::Entity(e.id());
    let existing = ENVIRONMENT.get_existing(host, holder).ok().flatten();
    if !sickened(tags) {
        if existing.is_some() { let _ = ENVIRONMENT.remove(host, holder); }
        return;
    }
    let Some(uuid) = e.known_uuid(host).filter(|u| *u != 0) else { return };
    let permit = EnvironmentPermit { uuid, variant };
    if existing != Some(permit) { let _ = ENVIRONMENT.set(host, holder, permit); }
}
pub(crate) fn refresh_spawned_environment(host: &mut dyn ServerHost, e: EntityRef) {
    let Some(kind) = e.kind(host).map(|k| k.id(host)) else { return };
    if vulnerable_variant(&kind).is_none()&&!sprint_animal(&kind)&&!awareness_kind(&kind) { return; }
    if let Some(tags) = e.tags(host) { refresh_environment(host, e, &kind, &tags); refresh_animal_speed(host,e,&kind,&tags); refresh_awareness(host,e,&kind,&tags); }
}
pub(crate) fn clear_environment(host: &mut dyn ServerHost, e: EntityRef) {
    let holder = Holder::Entity(e.id());
    if ENVIRONMENT.get_existing(host, holder).ok().flatten().is_some() {
        let _ = ENVIRONMENT.remove(host, holder);
    }
}
pub(crate) fn environment_blocks(host: &mut dyn LevelRandomHost, id: i32, kind: &str, damage: &str) -> bool {
    if id <= 0 { return false; }
    let Some(variant) = vulnerable_variant(kind) else { return false };
    if !protected_environment(variant, damage) { return false; }
    // get_existing never manufactures a default on a clean, unloaded or reused holder.
    ENVIRONMENT.get_existing(host, Holder::Entity(id as u32)).ok().flatten()
        .is_some_and(|p| p.uuid != 0 && p.variant == variant)
}

// CWSM 3.5: sickened wolves and parrots move slightly faster, and
// sickened animals sprint after targets. No exact multiplier is published;
// 10% species speed and vanilla-style 30% pursuit speed are adaptations.
// Use real native transient modifiers, never overwrite the original base,
// never stack boosts, and never allocate a new whole-level entity scan.
const ANIMAL_SPEED_ID: &str = "wither_storm:sickened_animal_speed";
const PURSUIT_SPEED_ID: &str = "wither_storm:sickened_pursuit_speed";
const PURSUIT_LIMIT: usize = 128;
#[derive(Clone,Debug,PartialEq,Eq)]
struct Pursuit { uuid:u128, target:u32, target_uuid:u128, dim:String }
static PURSUITS:LazyLock<Mutex<HashMap<u32,Pursuit>>>=LazyLock::new(||Mutex::new(HashMap::new()));
fn sprint_animal(kind:&str)->bool {
    matches!(kind,"minecraft:cow"|"minecraft:mooshroom"|"minecraft:pig"|
        "minecraft:chicken"|"minecraft:cat"|"minecraft:wolf"|"minecraft:parrot"|"minecraft:bee")
}
fn species_speed(kind:&str,tags:&[String])->Option<f64>{
    (sickened(tags)&&matches!(kind,"minecraft:wolf"|"minecraft:parrot")).then_some(0.1)
}
fn sprint_distance(a:[f64;3],b:[f64;3])->bool{
    !logic::in_range(a,b,2.5)&&logic::in_range(a,b,32.)
}
fn speed_modifier(host:&mut dyn ServerHost,l:LivingRef,attr:&str,id:&str,amount:Option<f64>){
    let Ok(id)=Identifier::parse(id) else{return};
    let Some(modifiers)=l.attribute_modifiers(host,attr)else{return};
    let existing=modifiers.iter().find(|v|v.id==id);
    match amount {
        Some(amount) if !existing.is_some_and(|v|v.amount==amount&&v.operation==AttributeOperation::AddMultipliedTotal)=>{
            let _=l.replace_attribute_modifier(host,attr,AttributeModifier::new(id,amount,AttributeOperation::AddMultipliedTotal),ModifierLifetime::Transient);
        }
        None if existing.is_some()=>{let _=l.remove_attribute_modifier(host,attr,&id);}
        _=>{}
    }
}
fn animal_modifier(host:&mut dyn ServerHost,e:EntityRef,kind:&str,id:&str,amount:Option<f64>){
    let Some(l)=host.living(e)else{return};
    speed_modifier(host,l,"minecraft:movement_speed",id,amount);
    if matches!(kind,"minecraft:parrot"|"minecraft:bee"){
        speed_modifier(host,l,"minecraft:flying_speed",id,amount);
    }
}
pub(crate) fn refresh_animal_speed(host:&mut dyn ServerHost,e:EntityRef,kind:&str,tags:&[String]){
    if matches!(kind,"minecraft:wolf"|"minecraft:parrot"){
        animal_modifier(host,e,kind,ANIMAL_SPEED_ID,species_speed(kind,tags));
    }
    if sprint_animal(kind)&&!field(tags){clear_pursuit(host,e,kind);}
}
fn clear_pursuit(host:&mut dyn ServerHost,e:EntityRef,kind:&str){
    lock(&PURSUITS).remove(&e.id());
    animal_modifier(host,e,kind,PURSUIT_SPEED_ID,None);
}
pub(crate) fn cure_animal_speed(host:&mut dyn ServerHost,e:EntityRef){
    let Some(kind)=e.kind(host).map(|k|k.id(host)).filter(|k|sprint_animal(k))else{return};
    clear_pursuit(host,e,&kind);
    animal_modifier(host,e,&kind,ANIMAL_SPEED_ID,None);
}
fn pursuit_valid(host:&mut dyn ServerHost,e:EntityRef,target:EntityRef,p:&Pursuit)->bool{
    if e.uuid(host)!=Some(p.uuid)||target.uuid(host)!=Some(p.target_uuid)||
        e.is_alive(host)!=Some(true)||target.is_alive(host)!=Some(true)||
        !e.level(host).is_some_and(|l|l.dimension_id()==p.dim)||e.level(host)!=target.level(host)||
        !e.tags(host).is_some_and(|t|field(&t))||!ordinary_target(host,target)||
        !host.mob(e).and_then(|m|m.target(host)).is_some_and(|t|t.entity()==target) {return false}
    if host.players().server_players().iter().any(|pl|pl.entity()==target&&
        (pl.is_creative(host).unwrap_or(true)||pl.is_spectator(host).unwrap_or(true))){return false}
    e.position(host).zip(target.position(host)).is_some_and(|(a,b)|sprint_distance(a,b))
}
pub(crate) fn refresh_pursuit(host:&mut dyn ServerHost,e:EntityRef,kind:&str,target:Option<EntityRef>){
    if !sprint_animal(kind){return}
    let entry=target.and_then(|t|Some(Pursuit{uuid:e.uuid(host)?,target:t.id(),
        target_uuid:t.uuid(host)?,dim:e.level(host)?.dimension_id().to_string()}))
        .filter(|p|target.is_some_and(|t|pursuit_valid(host,e,t,p)));
    let had=lock(&PURSUITS).contains_key(&e.id());
    if let Some(p)=entry{
        let accepted={let mut m=lock(&PURSUITS);if m.len()<PURSUIT_LIMIT||m.contains_key(&e.id()){
            m.insert(e.id(),p);true
        }else{false}};
        if accepted{animal_modifier(host,e,kind,PURSUIT_SPEED_ID,Some(0.3));}
    }else if had{clear_pursuit(host,e,kind);}
}
fn flush_pursuits(host:&mut dyn ServerHost,now:u64){
    if now%10!=0{return}
    let batch:Vec<_>=lock(&PURSUITS).iter().map(|(&id,p)|(id,p.clone())).collect();
    for (id,p) in batch{
        let Some(e)=host.entity(id).filter(|e|e.uuid(host)==Some(p.uuid))else{
            lock(&PURSUITS).remove(&id);continue
        };
        let Some(kind)=e.kind(host).map(|k|k.id(host)).filter(|k|sprint_animal(k))else{
            lock(&PURSUITS).remove(&id);continue
        };
        if host.entity(p.target).is_some_and(|t|pursuit_valid(host,e,t,&p)){
            animal_modifier(host,e,&kind,PURSUIT_SPEED_ID,Some(0.3));
        }else{clear_pursuit(host,e,&kind);}
    }
}
#[test]fn original_sickened_animal_speed_is_scoped(){
    let tags=vec![SICKENED_TAG.to_string()];
    assert_eq!(species_speed("minecraft:wolf",&tags),Some(0.1));
    assert_eq!(species_speed("minecraft:parrot",&tags),Some(0.1));
    assert_eq!(species_speed("minecraft:wolf",&[]),None);
    assert_eq!(species_speed("minecraft:bee",&tags),None);
    assert_eq!(species_speed("minecraft:parrot",&["ws_infected".into()]),None);
    for k in ["minecraft:pig","minecraft:cat","minecraft:bee","minecraft:chicken","minecraft:wolf","minecraft:parrot"]{
        assert!(sprint_animal(k));
    }
    for k in ["minecraft:player","minecraft:zombie","minecraft:villager","minecraft:iron_golem","minecraft:phantom"]{
        assert!(!sprint_animal(k));
    }
    assert!(!sprint_distance([0.;3],[2.5,0.,0.]));
    assert!(sprint_distance([0.;3],[3.,0.,0.]));
    assert!(sprint_distance([0.;3],[32.,0.,0.]));
    assert!(!sprint_distance([0.;3],[33.,0.,0.]));
}

// Original CWSM 2.2 author changelog: converting villagers and zombie
// villagers preserves trades, gossips and trading experience on cure.
// Keep only live native trade fields, never clone UUID, inventory, gear,
// entity attachments, position, passengers, health or brain memories.
fn villager_kind(kind:&str)->bool{matches!(kind,"minecraft:villager"|"minecraft:zombie_villager")}
const TRADE_KEYS:&[&str]=&["VillagerData","Offers","Gossips","Xp","LastRestock","RestocksToday","LastGossipDecay"];
fn trade_snapshot(nbt:&Compound)->Option<Compound>{
    if !matches!(comp_get(nbt,"VillagerData"),Some(Tag::Compound(_)))||
        !matches!(comp_get(nbt,"Xp"),Some(Tag::Int(v)) if *v>=0){return None}
    if let Some(v)=comp_get(nbt,"Offers"){
        let Tag::Compound(offers)=v else{return None};
        if !matches!(comp_get(offers,"Recipes"),Some(Tag::List(list)) if list.len()<=128){return None}
    }
    if let Some(g)=comp_get(nbt,"Gossips"){
        if !matches!(g,Tag::List(list) if list.len()<=1024){return None}
    }
    let mut out=Compound::new();
    for key in TRADE_KEYS{if let Some(v)=comp_get(nbt,key){out.insert((*key).into(),v.clone());}}
    Some(out)
}
fn trade_matches(saved:&Compound,actual:&Compound)->bool{
    saved.iter().all(|(k,v)|{
        let Some(current)=actual.get(k)else{return false};
        if k.to_string_lossy()=="Gossips"{
            if let (Tag::List(a),Tag::List(b))=(v,current){
                // Gossip serialization order can change; count duplicates too.
                if a.len()!=b.len(){return false}
                let mut seen=vec![false;b.len()];
                for x in a{let Some(i)=b.iter().enumerate().position(|(i,y)|!seen[i]&&x==y)else{return false};seen[i]=true;}
                return true
            }
        }
        v==current
    })
}
static VILLAGER_MEMORY:AttachmentType<Compound>=AttachmentType{
    namespace:"wither_storm",name:"sickened_villager_trade_v1",default:Compound::new,
    codec:Some(AttachmentCodec{encode:|value|trade_snapshot(value).ok_or(AttachmentError::Encode),
        decode:|value|trade_snapshot(value).ok_or(AttachmentError::Decode)}),
    copy_on_death:false,sync:false,
};
fn retain_villager_memory(host:&mut dyn ServerHost,e:EntityRef,data:Compound)->bool{
    // Store the immutable original separately; a native villager-shaped
    // conversion may restock/decay gossip before the player brings stew.
    VILLAGER_MEMORY.set(host,Holder::Entity(e.id()),data).is_ok()
}
pub(crate) fn restore_villager_trade(host:&mut dyn ServerHost,e:EntityRef)->bool{
    if !villager_kind(&e.kind(host).map(|k|k.id(host)).unwrap_or_default()){return true}
    let holder=Holder::Entity(e.id());
    let Ok(memory)=VILLAGER_MEMORY.get_existing(host,holder)else{return false};
    let Some(saved)=memory else{return true}; // legacy converted mob, do not fabricate records
    if e.nbt(host).is_some_and(|current|trade_matches(&saved,&current)){return true}
    let _=e.merge_nbt(host,saved.clone());
    e.nbt(host).is_some_and(|current|trade_matches(&saved,&current))
}
pub(crate) fn clear_villager_trade(host:&mut dyn ServerHost,e:EntityRef){
    let holder=Holder::Entity(e.id());
    if VILLAGER_MEMORY.get_existing(host,holder).ok().flatten().is_some(){let _=VILLAGER_MEMORY.remove(host,holder);}
}
pub(crate) fn sickened_villager(host:&dyn Host,e:EntityRef)->bool{
    e.kind(host).is_some_and(|k|villager_kind(&k.id(host)))&&e.tags(host).is_some_and(|t|field(&t))
}
#[test]fn original_villager_trade_snapshot_does_not_duplicate_entity_inventory(){
    let gossip=|n|Tag::Compound(Compound::from([("value".into(),Tag::Int(n))]));
    let mut nbt=Compound::from([
        ("VillagerData".into(),Tag::Compound(Compound::from([("profession".into(),Tag::String("minecraft:farmer".into()))]))),
        ("Xp".into(),Tag::Int(37)),
        ("Offers".into(),Tag::Compound(Compound::from([("Recipes".into(),Tag::List(vec![Tag::Compound(Compound::new())]))]))),
        ("Gossips".into(),Tag::List(vec![gossip(1),gossip(2)])),
        ("Inventory".into(),Tag::List(vec![Tag::String("DO_NOT_COPY".into())])),
        ("UUID".into(),Tag::IntArray(vec![0,1,2,3])),
        ("HandItems".into(),Tag::List(vec![Tag::Compound(Compound::new())])),
        ("Brain".into(),Tag::Compound(Compound::new())),
    ]);
    let saved=trade_snapshot(&nbt).unwrap();
    assert_eq!(comp_get(&saved,"Xp"),Some(&Tag::Int(37)));
    for field in ["Inventory","UUID","HandItems","Brain"]{assert!(comp_get(&saved,field).is_none());}
    assert!(trade_matches(&saved,&nbt));
    nbt.insert("Gossips".into(),Tag::List(vec![gossip(2),gossip(1)]));
    assert!(trade_matches(&saved,&nbt));
    nbt.insert("Gossips".into(),Tag::List(vec![gossip(2),gossip(2)]));
    assert!(!trade_matches(&saved,&nbt));
    nbt.insert("Xp".into(),Tag::Int(-1));assert!(trade_snapshot(&nbt).is_none());
    assert!(villager_kind("minecraft:zombie_villager"));assert!(!villager_kind("minecraft:wandering_trader"));
}

fn allowed_kind(kind: &str) -> bool {
    kind.starts_with("minecraft:") && !logic::sickness_immune(kind) &&
        !matches!(kind, "minecraft:wandering_trader" | "minecraft:allay")
}
fn can_convert(kind: &str) -> bool {
    // The author specifically excludes conversion of ordinary iron golems.
    kind != "minecraft:iron_golem" && logic::sickened_kind(kind)
}
fn ordinary_target(host: &dyn Host, e: EntityRef) -> bool {
    let Some(tags) = e.tags(host) else { return false };
    !special(&tags) && !sickened(&tags) &&
        e.kind(host).is_some_and(|k| allowed_kind(&k.id(host)))
}

// Original CWSM 3.5: ordinary withers do not intentionally target sickened mobs.
fn ordinary_wither(kind: &str, tags: &[String]) -> bool {
    kind == "minecraft:wither" && !special(tags)
}

fn blocks_target(kind: &str, source: &[String], target: &[String]) -> bool {
    (sickened(source) && (sickened(target) || special(target))) ||
        (ordinary_wither(kind, source) && sickened(target))
}

pub(crate) fn change_target(host: &dyn Host, event: &mut LivingChangeTargetEvent<'_>) -> Flow {
    let Some(new) = *event.new_target else { return Flow::Continue };
    let a = event.mob.entity();
    let Some(tags) = a.tags(host) else { return Flow::Continue };
    // Most mobs do not need another target tag read. Preserve the earlier
    // sickened-faction rule even if the source kind is temporarily unavailable.
    let kind = if sickened(&tags) { String::new() }
        else { a.kind(host).map(|k| k.id(host)).unwrap_or_default() };
    if !sickened(&tags) && !ordinary_wither(&kind, &tags) { return Flow::Continue }
    if new.entity().tags(host).is_some_and(|t| blocks_target(&kind, &tags, &t)) {
        *event.new_target = None;
    }
    Flow::Continue
}

// A wither may already have a target when that entity becomes sickened.
// Recheck its real main target during the existing five-second sickness scan;
// no additional entity scan and no modification to the storm or side heads.
pub(crate) fn clear_obsolete_wither_target(host: &mut dyn ServerHost, entity: EntityRef, kind: &str, tags: &[String]) {
    if !ordinary_wither(kind, tags) { return }
    let Some(mob) = host.mob(entity) else { return };
    let Some(target) = mob.target(host) else { return };
    if target.entity().tags(host).is_some_and(|t| blocks_target(kind, tags, &t)) {
        let _ = mob.set_target(host, None);
    }
}

// Existing player priority is kept. When no player is in range, query only a
// bounded local box for ordinary mobs; never do a second whole-level scan.
pub(crate) fn field_target(
    host: &dyn ServerHost, level: LevelRef, e: EntityRef, pos: [f64;3],
    now: u64, budget: &mut usize, radius:f64,
) -> Option<(EntityRef, [f64;3])> {
    if *budget >= MAX_FIELD_SEARCHES { return None }
    *budget += 1;
    let mut ents = level.entities_in(host, pos.map(|v| v-radius), pos.map(|v| v+radius))?;
    if ents.is_empty() { return None }
    // Rotate the bounded sample in dense areas instead of always selecting
    // the first entities returned by the engine.
    let n = ents.len();
    ents.rotate_left(((now/100).wrapping_add(e.id() as u64) % n as u64) as usize);
    ents.into_iter().take(MAX_CANDIDATES)
        .filter(|other| other.id()!=e.id() && other.is_alive(host)==Some(true) &&
            host.mob(*other).is_some() && ordinary_target(host,*other) &&
            host.living(*other).is_some_and(|l| !l.is_tamed(host).unwrap_or(false)))
        .filter_map(|other| other.position(host).map(|p| (other,p)))
        .filter(|(_,p)| logic::in_range(pos,*p,radius))
        .min_by(|a,b| logic::distance_sq(pos,a.1).total_cmp(&logic::distance_sq(pos,b.1)))
}

// The native Post callback has no writable entity host. Remember the exact
// target and UUID from the server's actual selection, then defer a positive
// health-damage notification until a writable host can revalidate both ends.
pub(crate) fn track(host:&mut dyn ServerHost, mob:EntityRef, target:Option<EntityRef>, now:u64) {
    let entry=target.and_then(|t| {
        Some(AttackTarget{attacker_uuid:mob.uuid(host)?,target_id:t.id(),target_uuid:t.uuid(host)?,
            dim:mob.level(host)?.dimension_id().to_string(),expires:now.saturating_add(105)})
    });
    let mut map=lock(&TARGETS);
    map.remove(&mob.id());
    if let Some(v)=entry.filter(|_|map.len()<128) {map.insert(mob.id(),v);}
}
fn actual_hit(t:&AttackTarget, victim:u32, damage:f32, damage_type:&str, now:u64) -> bool {
    victim==t.target_id && damage.is_finite() && damage>0. && now<=t.expires &&
        matches!(damage_type,"minecraft:mob_attack"|"minecraft:arrow"|"minecraft:trident"|"minecraft:sting")
}
pub(crate) fn hit(event:&LivingDamagePostEvent<'_>) {
    let now=*lock(&TICK_COUNTER);
    arrow_hit(event,now);
    let attacker=event.source.causing as u32;
    if attacker==0 {return}
    let entry=lock(&TARGETS).get(&attacker).cloned();
    let Some(entry)=entry.filter(|t|actual_hit(t,event.entity as u32,event.container.health_damage(),event.source.damage_type,now)) else {return};
    let mut hits=lock(&HITS);
    if hits.len()<128 && !hits.iter().any(|(id,t,arrow)|*id==attacker && t.target_uuid==entry.target_uuid&&*arrow==(event.source.damage_type=="minecraft:arrow")) {hits.push((attacker,entry,event.source.damage_type=="minecraft:arrow"));}
}
pub(crate) fn flush(host:&mut dyn ServerHost,now:u64) {
    flush_arrows(host,now);
    flush_alerts(host,now);
    flush_pursuits(host,now);
    let hits=std::mem::take(&mut *lock(&HITS));
    for (id,t,arrow) in hits {
        if now>t.expires {continue}
        let (Some(a),Some(v))=(host.entity(id),host.entity(t.target_id))else{continue};
        if a.uuid(host)!=Some(t.attacker_uuid) || v.uuid(host)!=Some(t.target_uuid) ||
            a.is_alive(host)!=Some(true) || v.is_alive(host)!=Some(true) ||
            !a.level(host).is_some_and(|l|l.dimension_id()==t.dim) ||
            !v.level(host).is_some_and(|l|l.dimension_id()==t.dim) ||
            !a.tags(host).is_some_and(|s|field(&s)) || !ordinary_target(host,v) {continue}
        // Skeleton arrows use the per-launch 25% roll, never generic 100% wither.
        if arrow&&a.kind(host).is_some_and(|k|k.id(host)=="minecraft:skeleton"){continue}
        if host.players().server_players().iter().any(|p|p.entity().id()==v.id() &&
            (p.is_creative(host).unwrap_or(true)||p.is_spectator(host).unwrap_or(true))) {continue}
        if let (Some(living),Some(key))=(host.living(v),host.effect_key("minecraft:wither")) {
            let _=living.add_effect(host,&ActiveEffect::new(key,WITHER_TICKS,0,false,true,true));
        }
    }
    // Expiry is checked independently of whether a hit was queued.
    lock(&TARGETS).retain(|_,t|now<=t.expires);
    lock(&PENDING).retain(|_,c|now.saturating_sub(c.tick)<=2);
}
pub(crate) fn attack(host: &mut dyn ServerHost, level: LevelRef, mob: EntityRef,
    target: EntityRef, pos: [f64;3], other: [f64;3]) {
    if !logic::in_range(pos,other,2.5) { return }
    let from=[pos[0],pos[1]+0.8,pos[2]];
    let to=[other[0],other[1]+0.8,other[2]];
    if !level.clip(host,from,to,ClipBlock::Collider,ClipFluid::None)
        .is_some_and(|h| h.miss && !h.world_border) { return }
    let _=target.hurt(host,"minecraft:mob_attack",3.0,Some(mob),Some(mob));
}

// Track the exact pre-death victim and source, but don't convert before a
// cancellable death event has actually completed. The normal death tail is
// authoritative, including if vanilla replaces a villager with a zombie.
pub(crate) fn capture(host: &mut dyn ServerHost, e: EntityRef, tags: &[String],
    event: &LivingDeathEvent<'_>) {
    if special(tags) || sickened(tags) || tags.iter().any(|t| t=="ws_conversion_done") { return }
    let Some(kind)=e.kind(host).map(|k|k.id(host)) else { return };
    if !allowed_kind(&kind) { return }
    let legacy=tags.iter().any(|t| t=="ws_infected") && can_convert(&kind);
    let attacker=host.entity(event.source.causing as u32).filter(|a| a.id()!=e.id())
        .and_then(|a| {
            let t=a.tags(host)?;
            if !field(&t) || a.is_alive(host)!=Some(true) ||
                a.level(host)?.dimension_id()!=e.level(host)?.dimension_id() ||
                host.living(a)?.is_tamed(host).unwrap_or(false) { return None }
            Some((a.id(),a.uuid(host)?))
        });
    // Only a real source kill, or an already active infection, qualifies.
    // Preserve tamed pets from the *new* opportunistic spread path.
    if !legacy && (attacker.is_none() ||
        host.living(e).is_some_and(|l|l.is_tamed(host).unwrap_or(false))) { return }
    let (Some(victim_uuid),Some(pos),Some(level)) = (e.uuid(host),e.position(host),e.level(host)) else { return };
    let tick=*lock(&TICK_COUNTER);
    let villager_trade=if villager_kind(&kind){e.nbt(host).and_then(|n|trade_snapshot(&n))}else{None};
    let entry=DeathCandidate{victim_uuid,kind,name:e.name(host).unwrap_or_default(),
        dim:level.dimension_id().to_string(),pos,attacker,tick,damage_type:event.source.damage_type.to_string(),legacy,allow_new_sickness:server_config::current().wither_sickness_enabled,villager_trade};
    let mut queue=lock(&PENDING);
    if queue.len()<128 || queue.contains_key(&e.id()) { queue.insert(e.id(),entry); }
}
fn matches_death(c:&DeathCandidate, tick:u64, damage_type:&str, attacker:u32)->bool{
    tick.saturating_sub(c.tick)<=2 && tick>=c.tick && damage_type==c.damage_type &&
        (c.legacy || c.attacker.is_some_and(|(id,_)|attacker==id))
}
pub(crate) fn finish(host: &mut dyn ServerHost, event: &LivingDeathPostEvent<'_>) {
    let Some(c) = lock(&PENDING).remove(&event.entity) else { return };
    let tick=*lock(&TICK_COUNTER);
    if !matches_death(&c,tick,event.damage_type,event.attacker) { return }
    // Some death tails borrow the dying body out of the level. If the id
    // resolves at all, it must still be the same uuid and dead.
    if let Some(e)=host.entity(event.entity) {
        if e.uuid(host)!=Some(c.victim_uuid) || e.is_alive(host)!=Some(false) {return}
    }
    let killer=c.attacker.filter(|(id,_)|event.attacker==*id)
        .and_then(|(id,uuid)| {
            let k=host.entity(id)?;
            if k.uuid(host)==Some(uuid) && k.is_alive(host)==Some(true) &&
                k.level(host).is_some_and(|l|l.dimension_id()==c.dim) &&
                k.tags(host).is_some_and(|t|field(&t)) {Some(k)}else{None}
        });
    if !c.legacy && killer.is_none(){return}
    // Heal only the verified killer. A real ordinary kill need not have a
    // matching sickened template for this part (for example an iron golem).
    if let Some(l)=killer.and_then(|k|host.living(k)) { let _=l.heal(host,KILL_HEAL); }
    if !conversion_enabled(&c,server_config::current().wither_sickness_enabled)||!can_convert(&c.kind) { return }
    let Some(level)=host.level(&c.dim) else { return };
    if !level.is_loaded(host,c.pos.map(|v|v.floor() as i32)) { return }
    // A failed or absent native trade snapshot must not silently replace
    // a valuable villager with a freshly randomized empty merchant.
    if villager_kind(&c.kind)&&c.villager_trade.is_none(){return}
    let mut nbt=c.villager_trade.clone().unwrap_or_default();
    nbt.insert("Tags".into(),Tag::List(vec![Tag::String(SICKENED_TAG.into())]));
    nbt.insert("PersistenceRequired".into(),Tag::Byte(1));
    let plain=c.name.strip_prefix("患病的").unwrap_or(&c.name);
    nbt.insert("CustomName".into(),text_component(&format!("患病的{plain}")));
    let spawn_kind=if villager_kind(&c.kind){"minecraft:villager"}else{c.kind.as_str()};
    if let Some(id)=host.summon(&c.dim,spawn_kind,c.pos,nbt) {
        if let Some(e)=host.entity(id){
            if let Some(saved)=c.villager_trade{
                let stored=retain_villager_memory(host,e,saved.clone());
                if !stored&&!e.nbt(host).is_some_and(|actual|trade_matches(&saved,&actual)){let _=e.discard(host);return}
            }
            refresh_spawned_environment(host,e);
        }
        play_sound(host,level,"wither_storm:mob_infected",c.pos,1.2,0.9);
    }
}
pub(crate) fn reset() { lock(&PENDING).clear();lock(&TARGETS).clear();lock(&HITS).clear();lock(&ARROWS).clear();lock(&ARROW_CONTACTS).clear();lock(&ARROW_HITS).clear();lock(&ALERTS).clear();lock(&PURSUITS).clear(); }

#[cfg(test)]
mod tests {
    use super::*;
    fn tags(vals:&[&str])->Vec<String>{vals.iter().map(|v|v.to_string()).collect()}
    #[derive(Default)] struct HitStore { values: HashMap<u32, Attachments> }
    impl AttachmentHost for HitStore {
        fn attachments(&mut self, holder: Holder, _: AttachmentAccess) -> Result<&mut Attachments, AttachmentError> {
            match holder {
                Holder::Entity(id) => self.values.get_mut(&id).ok_or(AttachmentError::MissingHolder),
                _ => Err(AttachmentError::MissingHolder),
            }
        }
    }
    impl LevelHost for HitStore {}
    impl LevelRandomHost for HitStore { fn attachments(&mut self) -> &mut dyn AttachmentStore { self } }
    #[test] fn original_merchant_memory_holder_is_scoped_and_round_trips() {
        let mut host=HitStore::default();
        host.values.insert(41,Attachments::default());host.values.insert(42,Attachments::default());
        let holder=Holder::Entity(41);
        let saved=Compound::from([
            ("VillagerData".into(),Tag::Compound(Compound::from([("level".into(),Tag::Int(3))]))),
            ("Xp".into(),Tag::Int(75)),
            ("Offers".into(),Tag::Compound(Compound::from([("Recipes".into(),Tag::List(vec![]))]))),
        ]);
        assert_eq!(trade_snapshot(&saved),Some(saved.clone()));
        assert!(VILLAGER_MEMORY.set(&mut host,holder,saved.clone()).is_ok());
        assert_eq!(VILLAGER_MEMORY.get_existing(&mut host,holder).unwrap(),Some(saved));
        assert_eq!(VILLAGER_MEMORY.get_existing(&mut host,Holder::Entity(42)).unwrap(),None);
        VILLAGER_MEMORY.remove(&mut host,holder).unwrap();
        assert_eq!(VILLAGER_MEMORY.get_existing(&mut host,holder).unwrap(),None);
        assert!(can_convert("minecraft:zombie_villager"));
    }
    #[test] fn sickened_environment_is_species_specific() {
        for kind in ["minecraft:zombie","minecraft:skeleton","minecraft:phantom"] {
            let v=vulnerable_variant(kind).unwrap();
            assert!(protected_environment(v,"minecraft:drown"));
            assert!(!protected_environment(v,"minecraft:fall"));
        }
        for kind in ["minecraft:bee","minecraft:cat"] {
            let v=vulnerable_variant(kind).unwrap();
            assert!(protected_environment(v,"minecraft:fall"));
            assert!(!protected_environment(v,"minecraft:drown"));
        }
        for k in ["minecraft:player","minecraft:wolf","minecraft:villager","minecraft:wither"] {
            assert_eq!(vulnerable_variant(k),None);
        }
        for k in ["minecraft:generic_kill","minecraft:out_of_world","minecraft:magic","minecraft:mob_attack"] {
            for v in 1..=5 { assert!(!protected_environment(v,k)); }
        }
    }
    #[test] fn exact_hit_holder_marker_and_cure_or_id_reuse() {
        let mut host=HitStore::default();
        host.values.insert(32,Attachments::default());host.values.insert(33,Attachments::default());
        let p=EnvironmentPermit{uuid:4242,variant:1};
        assert_eq!(decode_permit(&encode_permit(&p).unwrap()),Ok(p));
        assert!(!environment_blocks(&mut host,32,"minecraft:zombie","minecraft:drown"));
        ENVIRONMENT.set(&mut host,Holder::Entity(32),p).unwrap();
        assert!(environment_blocks(&mut host,32,"minecraft:zombie","minecraft:drown"));
        assert!(!environment_blocks(&mut host,33,"minecraft:zombie","minecraft:drown"));
        assert!(!environment_blocks(&mut host,32,"minecraft:skeleton","minecraft:drown"));
        assert!(!environment_blocks(&mut host,32,"minecraft:zombie","minecraft:fall"));
        assert!(!environment_blocks(&mut host,32,"minecraft:zombie","minecraft:magic"));
        ENVIRONMENT.remove(&mut host,Holder::Entity(32)).unwrap();
        assert!(!environment_blocks(&mut host,32,"minecraft:zombie","minecraft:drown"));
        ENVIRONMENT.set(&mut host,Holder::Entity(32),p).unwrap();
        host.values.insert(32,Attachments::default());
        assert!(!environment_blocks(&mut host,32,"minecraft:zombie","minecraft:drown"));
        ENVIRONMENT.set(&mut host,Holder::Entity(32),EnvironmentPermit{uuid:800,variant:4}).unwrap();
        assert!(environment_blocks(&mut host,32,"minecraft:bee","minecraft:fall"));
        assert!(!environment_blocks(&mut host,32,"minecraft:bee","minecraft:drown"));
        assert!(!environment_blocks(&mut host,-1,"minecraft:bee","minecraft:fall"));
    }
    #[test] fn ordinary_wither_rejects_only_sickened_main_targets() {
        let clean=tags(&[]);
        let infected=tags(&[SICKENED_TAG]);
        assert!(blocks_target("minecraft:wither",&clean,&infected));
        assert!(!blocks_target("minecraft:wither",&clean,&clean));
        // Mere exposure is not a converted sickened mob.
        assert!(!blocks_target("minecraft:wither",&clean,&tags(&["ws_infected"])));
        assert!(!blocks_target("minecraft:wither",&tags(&["wither_storm"]),&infected));
        assert!(!blocks_target("minecraft:wither",&tags(&[FRAGMENT_MARK]),&infected));
        assert!(!blocks_target("minecraft:wither",&tags(&["ws_symbiont"]),&infected));
        assert!(!blocks_target("minecraft:zombie",&clean,&infected));
        assert!(blocks_target("minecraft:zombie",&infected,&infected));
        assert!(blocks_target("minecraft:zombie",&infected,&tags(&["ws_core_mob"])));
        assert!(!blocks_target("minecraft:zombie",&infected,&clean));
    }
    #[test] fn faction_excludes_scripted_and_ordinary() {
        assert!(field(&tags(&[SICKENED_TAG])));
        assert!(!field(&tags(&[SICKENED_TAG,"ws_core_mob"])));
        assert!(!field(&tags(&[SICKENED_TAG,"ws_symbiont_add"])));
        assert!(!field(&tags(&["ws_infected"])));
        assert!(special(&tags(&["ws_core_guard_0"])));
        assert!(special(&tags(&[FRAGMENT_MARK])));
    }
    #[test] fn post_damage_requires_the_real_selected_target_and_health_loss() {
        let t=AttackTarget{attacker_uuid:1,target_id:7,target_uuid:2,dim:"minecraft:overworld".into(),expires:105};
        assert!(actual_hit(&t,7,1.,"minecraft:mob_attack",104));
        assert!(actual_hit(&t,7,1.,"minecraft:arrow",104));
        assert!(!actual_hit(&t,7,0.,"minecraft:mob_attack",104));
        assert!(!actual_hit(&t,8,1.,"minecraft:mob_attack",104));
        assert!(!actual_hit(&t,7,1.,"minecraft:wither",104));
        assert!(!actual_hit(&t,7,1.,"minecraft:mob_attack",106));
    }
    #[test] fn death_confirmation_is_bounded_and_requires_source() {
        let mut c=DeathCandidate{victim_uuid:4,kind:"minecraft:pig".into(),name:"pig".into(),dim:"minecraft:overworld".into(),
            pos:[0.,64.,0.],attacker:Some((23,9)),tick:100,damage_type:"minecraft:mob_attack".into(),legacy:false,allow_new_sickness:true,villager_trade:None};
        assert!(matches_death(&c,101,"minecraft:mob_attack",23));
        assert!(conversion_enabled(&c,true));
        assert!(!conversion_enabled(&c,false));
        c.allow_new_sickness=false;
        assert!(!conversion_enabled(&c,true));
        assert!(!matches_death(&c,103,"minecraft:mob_attack",23));
        assert!(!matches_death(&c,101,"minecraft:mob_attack",24));
        assert!(!matches_death(&c,101,"minecraft:fall",23));
        assert!(!matches_death(&c,99,"minecraft:mob_attack",23));
        // Existing exposure-based deaths retain their original cause.
        c.legacy=true;c.attacker=None;c.damage_type="minecraft:wither".into();
        assert!(conversion_enabled(&c,false));
        assert!(matches_death(&c,100,"minecraft:wither",0));
    }
    #[test] fn ordinary_mob_and_conversion_rules_differ() {
        assert!(allowed_kind("minecraft:iron_golem"));
        assert!(!can_convert("minecraft:iron_golem"));
        assert!(can_convert("minecraft:villager"));
        assert!(can_convert("minecraft:chicken"));
        assert!(!allowed_kind("mod:maid"));
        assert!(!allowed_kind("minecraft:wither"));
        assert!(!can_convert("minecraft:player"));
    }
}

 // CWSM 3.5: sickened skeletons shoot wither arrows only 25% of the time.
 // The official NCLR arrow adapter currently reads only built-in potion
 // recipes, not custom wither effects. Roll once per real native launch,
 // then apply the original port's wither duration only after an actual
 // confirmed arrow impact + positive native health damage.
#[derive(Clone,Debug,PartialEq,Eq)]
struct SickArrow { uuid:u128,owner:u32,owner_uuid:u128,dim:String,expires:u64,selected:bool }
#[derive(Clone)]
struct ArrowContact { shot:SickArrow,victim:u32,victim_uuid:u128,at_tick:u64 }
static ARROWS:LazyLock<Mutex<HashMap<u32,SickArrow>>>=LazyLock::new(||Mutex::new(HashMap::new()));
static ARROW_CONTACTS:LazyLock<Mutex<HashMap<u32,ArrowContact>>>=LazyLock::new(||Mutex::new(HashMap::new()));
static ARROW_HITS:LazyLock<Mutex<Vec<ArrowContact>>>=LazyLock::new(||Mutex::new(Vec::new()));
const ARROW_LIMIT:usize=256;
const ARROW_TTL:u64=1200;
fn wither_arrow_roll(roll:u32)->bool{roll==0}
fn sickened_skeleton(kind:&str,tags:&[String])->bool{kind=="minecraft:skeleton"&&sickened(tags)}
pub(crate) fn arrow_launch(host:&mut dyn ServerHost,event:&ProjectileLaunchEvent<'_>){
 if event.kind!="minecraft:arrow" {return}
 let id=event.entity;
 let Some(e)=host.entity(id)else{return};
 let Some(uuid)=e.uuid(host)else{return};
 // Native bounce/reinsert can issue launch again. Never reroll that arrow.
 if lock(&ARROWS).get(&id).is_some_and(|a|a.uuid==uuid){return}
 lock(&ARROWS).remove(&id);lock(&ARROW_CONTACTS).remove(&id);
 if event.player.is_some(){return}
 let Some(owner)=host.projectile(e).and_then(|p|p.owner(host))else{return};
 if !owner.kind(host).zip(owner.tags(host)).is_some_and(|(k,t)|sickened_skeleton(&k.id(host),&t)){return}
 let Some(level)=owner.level(host).filter(|l|e.level(host)==Some(*l))else{return};
 let Some(owner_uuid)=owner.uuid(host)else{return};
 if lock(&ARROWS).len()>=ARROW_LIMIT{return}
 let Some(roll)=level.with_random(host,|r|r.next_int_bound(4).ok()).flatten()else{return};
 let now=*lock(&TICK_COUNTER);
 lock(&ARROWS).insert(id,SickArrow{uuid,owner:owner.id(),owner_uuid,dim:level.dimension_id().to_string(),expires:now.saturating_add(ARROW_TTL),selected:wither_arrow_roll(roll as u32)});
}
pub(crate) fn hears_arrows()->bool{lock(&ARROWS).values().any(|s|s.selected)}
fn contact_matches(shot:&SickArrow,owner:u32,dim:&str,now:u64)->bool{
 shot.selected&&shot.owner==owner&&shot.dim==dim&&now<shot.expires
}
pub(crate) fn arrow_impact(host:&mut dyn ServerHost,event:&ProjectileImpactEvent<'_>){
 if event.cancelled||event.kind!="minecraft:arrow"{return}
 let id=event.projectile;
 let Some(shot)=lock(&ARROWS).get(&id).cloned()else{return};
 let now=*lock(&TICK_COUNTER);
 if !contact_matches(&shot,event.owner,event.dimension,now)||!event.at.iter().all(|n|n.is_finite()){return}
 let Some(owner)=host.entity(shot.owner)else{return};
 if owner.uuid(host)!=Some(shot.owner_uuid)||!owner.level(host).is_some_and(|l|l.dimension_id()==shot.dim){return}
 // A native impact borrows a flying projectile out of the list. When it
 // is still resident, insist on its exact UUID, kind and owner.
 if let Some(e)=host.entity(id){
  if e.uuid(host)!=Some(shot.uuid)||!e.kind(host).is_some_and(|k|k.id(host)=="minecraft:arrow")||
      host.projectile(e).and_then(|p|p.owner(host))!=Some(owner){return}
 }
 lock(&ARROW_CONTACTS).remove(&id);
 let Some(v)=event.entity.and_then(|v|host.entity(v))else{return};
 if v.id()==owner.id()||v.is_alive(host)!=Some(true)||host.living(v).is_none()||
     !v.level(host).is_some_and(|l|l.dimension_id()==shot.dim)||!ordinary_target(host,v){return}
 let Some(victim_uuid)=v.uuid(host)else{return};
 let mut contacts=lock(&ARROW_CONTACTS);
 if contacts.len()<ARROW_LIMIT{contacts.insert(id,ArrowContact{shot,victim:v.id(),victim_uuid,at_tick:now});}
}
fn arrow_hit_matches(c:&ArrowContact,victim:u32,owner:u32,damage:f32,kind:&str,now:u64)->bool{
 victim==c.victim&&owner==c.shot.owner&&kind=="minecraft:arrow"&&damage.is_finite()&&damage>0.&&
 now>=c.at_tick&&now.saturating_sub(c.at_tick)<=1&&now<c.shot.expires
}
fn arrow_hit(event:&LivingDamagePostEvent<'_>,now:u64){
 if event.source.damage_type!="minecraft:arrow"||event.source.direct<=0{return}
 let id=event.source.direct as u32;
 let contact=lock(&ARROW_CONTACTS).get(&id).cloned();
 let Some(c)=contact.filter(|c|arrow_hit_matches(c,event.entity as u32,event.source.causing as u32,event.container.health_damage(),event.source.damage_type,now))else{return};
 lock(&ARROW_CONTACTS).remove(&id);
 let mut hits=lock(&ARROW_HITS);
 if hits.len()<ARROW_LIMIT{hits.push(c);}
}
fn flush_arrows(host:&mut dyn ServerHost,now:u64){
 let hits=std::mem::take(&mut *lock(&ARROW_HITS));
 for c in hits{
  if now.saturating_sub(c.at_tick)>2{continue}
  let (Some(a),Some(v))=(host.entity(c.shot.owner),host.entity(c.victim))else{continue};
  if a.uuid(host)!=Some(c.shot.owner_uuid)||v.uuid(host)!=Some(c.victim_uuid)||
      v.is_alive(host)!=Some(true)||!a.level(host).is_some_and(|l|l.dimension_id()==c.shot.dim)||
      !v.level(host).is_some_and(|l|l.dimension_id()==c.shot.dim)||!ordinary_target(host,v){continue}
  if host.players().server_players().iter().any(|p|p.entity().id()==v.id()&&(p.is_creative(host).unwrap_or(true)||p.is_spectator(host).unwrap_or(true))){continue}
  if let (Some(l),Some(key))=(host.living(v),host.effect_key("minecraft:wither")){let _=l.add_effect(host,&ActiveEffect::new(key,WITHER_TICKS,0,false,true,true));}
 }
 lock(&ARROW_CONTACTS).retain(|_,c|now.saturating_sub(c.at_tick)<=1);
 if now%20==0{
  let snapshot:Vec<_>=lock(&ARROWS).iter().map(|(&id,s)|(id,s.clone())).collect();
  for (id,s) in snapshot{
   if now>=s.expires||host.entity(id).is_none_or(|e|e.uuid(host)!=Some(s.uuid)||!e.level(host).is_some_and(|l|l.dimension_id()==s.dim)){
    let mut m=lock(&ARROWS);if m.get(&id)==Some(&s){m.remove(&id);}
   }
  }
 }
}
#[test]fn original_sickened_arrow_roll_and_native_contact(){
 assert_eq!((0..4).filter(|r|wither_arrow_roll(*r)).count(),1);
 let tags=vec![SICKENED_TAG.to_string()];
 assert!(sickened_skeleton("minecraft:skeleton",&tags));
 assert!(!sickened_skeleton("minecraft:skeleton",&[]));assert!(!sickened_skeleton("minecraft:pillager",&tags));
 let shot=SickArrow{uuid:17,owner:8,owner_uuid:31,dim:"minecraft:overworld".into(),expires:120,selected:true};
 assert!(contact_matches(&shot,8,"minecraft:overworld",119));
 assert!(!contact_matches(&shot,8,"minecraft:the_nether",119));
 assert!(!contact_matches(&shot,9,"minecraft:overworld",119));
 assert!(!contact_matches(&shot,8,"minecraft:overworld",120));
 let c=ArrowContact{shot,victim:3,victim_uuid:7,at_tick:105};
 assert!(arrow_hit_matches(&c,3,8,3.,"minecraft:arrow",105));
 for (v,a,d,k,t) in [(4,8,3.,"minecraft:arrow",105),(3,5,3.,"minecraft:arrow",105),(3,8,0.,"minecraft:arrow",105),(3,8,3.,"minecraft:mob_attack",105),(3,8,3.,"minecraft:arrow",107)]{assert!(!arrow_hit_matches(&c,v,a,d,k,t));}
}

// CWSM 3.5 restores alerting between sickened zombies, wolves and bees.
// Exact upstream range is not published; use a bounded local 16-block
// radius and 32-block pursuit limit for the NCLR adaptation. Do not alert
// ordinary animals, unrelated species, or scripted bowels/boss helpers.
const ALERT_RADIUS:f64=16.;
const ALERT_PURSUIT:f64=32.;
const ALERT_LIMIT:usize=32;
const ALERT_TTL:u64=8;
#[derive(Clone,Debug)]
struct Alert {
    source:u32, source_uuid:u128, target:u32, target_uuid:u128,
    kind:String, dim:String, at:u64,
}
static ALERTS:LazyLock<Mutex<Vec<Alert>>>=LazyLock::new(||Mutex::new(Vec::new()));
fn alert_kind(kind:&str)->bool {
    matches!(kind,"minecraft:zombie"|"minecraft:wolf"|"minecraft:bee")
}
fn alert_peer(source:&str,kind:&str,tags:&[String])->bool {
    alert_kind(source)&&source==kind&&field(tags)
}
fn alert_distance(source:[f64;3],peer:[f64;3],target:[f64;3])->bool {
    logic::in_range(source,peer,ALERT_RADIUS)&&logic::in_range(peer,target,ALERT_PURSUIT)
}
fn alert_fresh(a:&Alert,now:u64)->bool{
    now>=a.at&&now-a.at<=ALERT_TTL
}
// Called only after the existing bounded field scan confirms its actual
// native target, with a writable host for the real UUIDs. Recipients do
// not rebroadcast during flush; there is no recursive target hook.
pub(crate) fn queue_alert(host:&mut dyn ServerHost,mob:MobRef,target:EntityRef){
    let source=mob.entity();
    if source.id()==target.id()||!mob.target(host).is_some_and(|t|t.entity()==target){return}
    let Some(kind)=source.kind(host).map(|k|k.id(host)).filter(|k|alert_kind(k))else{return};
    if !ordinary_target(host,target)||target.is_alive(host)!=Some(true){return}
    let (Some(source_uuid),Some(target_uuid),Some(level))=(source.uuid(host),target.uuid(host),source.level(host))else{return};
    if target.level(host)!=Some(level){return}
    let now=*lock(&TICK_COUNTER);
    let mut q=lock(&ALERTS);
    q.retain(|a|alert_fresh(a,now));
    if let Some(a)=q.iter_mut().find(|a|a.source==source.id()){
        *a=Alert{source:source.id(),source_uuid,target:target.id(),target_uuid,kind,dim:level.dimension_id().to_string(),at:now};
    }else if q.len()<ALERT_LIMIT{
        q.push(Alert{source:source.id(),source_uuid,target:target.id(),target_uuid,kind,dim:level.dimension_id().to_string(),at:now});
    }
}
fn flush_alerts(host:&mut dyn ServerHost,now:u64){
    let batch:Vec<_>={
        let mut q=lock(&ALERTS);
        q.retain(|a|alert_fresh(a,now));
        let n=q.len().min(4);q.drain(..n).collect()
    };
    if batch.is_empty(){return}
    let players=host.players().server_players().to_vec();
    for a in batch{
        let (Some(src),Some(target))=(host.entity(a.source),host.entity(a.target))else{continue};
        if src.uuid(host)!=Some(a.source_uuid)||target.uuid(host)!=Some(a.target_uuid)||
            src.is_alive(host)!=Some(true)||target.is_alive(host)!=Some(true)||
            !src.kind(host).zip(src.tags(host)).is_some_and(|(k,t)|alert_peer(&a.kind,&k.id(host),&t))||
            !ordinary_target(host,target){continue}
        let (Some(level),Some(sp),Some(tp),Some(sm),Some(tl))=(src.level(host),src.position(host),target.position(host),host.mob(src),host.living(target))else{continue};
        if level.dimension_id()!=a.dim||target.level(host)!=Some(level)||sm.target(host)!=Some(tl){continue}
        if players.iter().any(|p|p.entity()==target&&(p.is_creative(host).unwrap_or(true)||p.is_spectator(host).unwrap_or(true)))||
            tl.is_tamed(host).unwrap_or(false){continue}
        let Some(mut peers)=level.entities_in(host,sp.map(|v|v-ALERT_RADIUS),sp.map(|v|v+ALERT_RADIUS))else{continue};
        // Rotate the bounded sample to avoid permanently preferring the
        // same entities in a very dense infection. Four queries/tick max.
        let n=peers.len();if n==0{continue}
        peers.rotate_left((now.wrapping_add(a.source as u64)%n as u64) as usize);
        let mut recruited=0;
        for peer in peers.into_iter().take(64){
            if recruited>=8{break}
            if peer==src||peer==target||peer.is_alive(host)!=Some(true)||peer.level(host)!=Some(level){continue}
            let Some(pos)=peer.position(host)else{continue};
            if !alert_distance(sp,pos,tp)||!peer.kind(host).zip(peer.tags(host)).is_some_and(|(k,t)|alert_peer(&a.kind,&k.id(host),&t)){continue}
            let Some(m)=host.mob(peer)else{continue};
            // Never interrupt another living target (nor forced/scripted AI).
            if m.target(host).is_some_and(|t|t.entity().is_alive(host)==Some(true)){continue}
            let _=m.set_target(host,Some(tl));
            if m.target(host)!=Some(tl){continue}
            track(host,peer,Some(target),now);
            refresh_pursuit(host,peer,&a.kind,Some(target));
            if !logic::in_range(pos,tp,2.5){let _=m.move_to(host,tp,1.0);}
            recruited+=1;
        }
    }
}
#[test]
fn original_sickened_alert_is_same_species_and_bounded(){
    let tags=vec![SICKENED_TAG.to_string()];
    for k in ["minecraft:zombie","minecraft:wolf","minecraft:bee"]{
        assert!(alert_peer(k,k,&tags));
        assert!(!alert_peer(k,k,&[]));
        assert!(!alert_peer(k,"minecraft:skeleton",&tags));
        let mut boss=tags.clone();boss.push("ws_core_mob".into());
        assert!(!alert_peer(k,k,&boss));
    }
    assert!(!alert_kind("minecraft:skeleton"));
    assert!(alert_distance([0.,0.,0.],[16.,0.,0.],[48.,0.,0.]));
    assert!(!alert_distance([0.,0.,0.],[17.,0.,0.],[0.,0.,0.]));
    assert!(!alert_distance([0.,0.,0.],[16.,0.,0.],[49.,0.,0.]));
    let a=Alert{source:1,source_uuid:2,target:3,target_uuid:4,kind:"minecraft:bee".into(),dim:"minecraft:overworld".into(),at:10};
    assert!(alert_fresh(&a,18));assert!(!alert_fresh(&a,19));assert!(!alert_fresh(&a,9));
}

#[test]fn awareness_field_radius_is_bounded_and_scoped(){
    let tag=vec![SICKENED_TAG.to_string()];
    let scripted=vec![SICKENED_TAG.to_string(),"ws_core_mob".to_string()];
    for kind in ["minecraft:zombie","minecraft:cow","minecraft:pillager","minecraft:villager","minecraft:cat","minecraft:parrot"]{
        assert_eq!(awareness_radius(kind,&tag),32.);
        assert_eq!(awareness_radius(kind,&scripted),24.);
        assert_eq!(awareness_radius(kind,&["ws_infected".into()]),24.);
        assert!(logic::in_range([0.;3],[31.,0.,0.],awareness_radius(kind,&tag)));
        assert!(!logic::in_range([0.;3],[33.,0.,0.],awareness_radius(kind,&tag)));
    }
    for kind in ["minecraft:player","minecraft:wither","minecraft:phantom","minecraft:iron_golem","minecraft:snow_golem"]{
        assert_eq!(awareness_radius(kind,&tag),24.);
    }
    assert_eq!(MAX_FIELD_SEARCHES,32);assert_eq!(MAX_CANDIDATES,96);
}
#[test]fn awareness_modifier_is_idempotent_and_cure_does_not_touch_other_modifiers(){
    let native=AttributeModifier::new(Identifier::parse("other:bonus").unwrap(),4.,AttributeOperation::AddValue);
    let valid=AttributeModifier::new(Identifier::parse(AWARENESS_ID).unwrap(),8.,AttributeOperation::AddValue);
    let wrong=AttributeModifier::new(Identifier::parse(AWARENESS_ID).unwrap(),0.5,AttributeOperation::AddMultipliedTotal);
    assert_eq!(awareness_change(&[native.clone()],true),AwarenessChange::Set);
    assert_eq!(awareness_change(&[native.clone(),valid.clone()],true),AwarenessChange::Keep);
    assert_eq!(awareness_change(&[native.clone(),valid],false),AwarenessChange::Remove);
    assert_eq!(awareness_change(&[native.clone(),wrong],true),AwarenessChange::Set);
    assert_eq!(awareness_change(&[native],false),AwarenessChange::Keep);
}
