//! The original 3.3 Symbiont progress reward: real participants earn a command block book.
//! Use actual health damage (not swings / absorbed damage), stable player UUIDs and confirmed death.
use super::*;

const PREFIX: &str = "ws_sym_damage_v1_";
const LIMIT: u32 = 600_000; // milli-HP, bounded even if a fight heals repeatedly
const MAX_PARTICIPANTS: usize = 64;
type Uuids = HashMap<u32, (u128, String)>;
#[derive(Default)]
struct HitSnapshot {
    bosses: Uuids,
    players: Uuids,
}
#[derive(Clone)]
struct Hit {
    victim: u32,
    victim_uuid: u128,
    player: u32,
    player_uuid: u128,
    dim: String,
    amount: u32,
}
struct Death {
    uuid: u128,
    dim: String,
    tick: u64,
    damage_type: String,
    recipients: Vec<u128>,
}
static SNAP: LazyLock<Mutex<HitSnapshot>> = LazyLock::new(|| Mutex::new(HitSnapshot::default()));
static HITS: Mutex<Vec<Hit>> = Mutex::new(Vec::new());
static DEATHS: LazyLock<Mutex<HashMap<u32, Death>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn command_tool(id: &str) -> bool {
    let Some(path) = id.strip_prefix("wither_storm:") else { return false };
    (path.contains("command_block_") && path != "command_block_book") ||
        matches!(path, "eye_of_the_storm" | "formidi_blade")
}
fn normal_damage(kind: &str) -> bool {
    !matches!(kind, "minecraft:generic_kill" | "minecraft:out_of_world")
}
fn milli_damage(damage: f32) -> u32 {
    if !damage.is_finite() || damage <= 0.0 { return 0; }
    ((damage as f64 * 1000.0).round().max(1.0) as u32).min(LIMIT)
}
fn decode(tag: &str) -> Option<(u128, u32)> {
    let (id, n) = tag.strip_prefix(PREFIX)?.split_once('_')?;
    if id.len() != 32 { return None; }
    let uuid = u128::from_str_radix(id, 16).ok()?;
    let amount = n.parse::<u32>().ok()?;
    (uuid != 0 && amount > 0 && amount <= LIMIT).then_some((uuid, amount))
}
fn contributions(tags: &[String]) -> HashMap<u128, u32> {
    let mut result: HashMap<u128, u32> = HashMap::new();
    for tag in tags {
        if let Some((uuid, amount)) = decode(tag) {
            if result.contains_key(&uuid) || result.len() < MAX_PARTICIPANTS {
                let old = result.entry(uuid).or_default();
                *old = (*old).max(amount);
            }
        }
    }
    result
}
fn eligible_amount(amount: u32, max_hp: f32, single: bool) -> bool {
    // Public release notes specify meaningful participation, but not the exact threshold.
    // Single-player needs any real positive hit; multiplayer requires 10% of boss max HP.
    amount > 0 && (single || (max_hp.is_finite() && max_hp > 0.0 &&
        amount >= milli_damage(max_hp * 0.10)))
}
fn real_boss(host: &dyn ServerHost, ent: EntityRef) -> Option<Vec<String>> {
    if ent.kind(host)?.id(host) != SYMBIONT_TYPE { return None; }
    let tags = ent.tags(host)?;
    (tags.iter().any(|t| t == "ws_symbiont") &&
        !tags.iter().any(|t| matches!(t.as_str(), "ws_symbiont_nb" | "ws_symbiont_rush"))).then_some(tags)
}
fn live_player(host: &dyn ServerHost, p: PlayerRef) -> bool {
    !p.is_creative(host).unwrap_or(true) && !p.is_spectator(host).unwrap_or(true) &&
        host.living(p.entity()).and_then(|l| l.health(host)).is_some_and(|hp| hp > 0.0)
}
pub fn snapshot(host: &mut dyn ServerHost) {
    let ids: Vec<_> = lock(&SYMBIONTS).iter().filter(|(_, s)| !s.non_boss && !s.rush).map(|(&id, _)| id).collect();
    let mut snap = HitSnapshot::default();
    for id in ids {
        let Some(e) = host.entity(id) else { continue };
        if real_boss(host, e).is_none() { continue; }
        if let (Some(uuid), Some(level)) = (e.uuid(host), e.level(host)) {
            snap.bosses.insert(id, (uuid, level.dimension_id().to_string()));
        }
    }
    if !snap.bosses.is_empty() {
        for p in host.players().server_players() {
            if !live_player(host, p) { continue; }
            let e = p.entity();
            if let (Some(uuid), Some(level)) = (e.uuid(host), e.level(host)) {
                snap.players.insert(e.id(), (uuid, level.dimension_id().to_string()));
            }
        }
    }
    *lock(&SNAP) = snap;
}
pub fn hit(event: &LivingDamagePostEvent<'_>) {
    if event.kind != SYMBIONT_TYPE || !normal_damage(event.source.damage_type) { return; }
    let amount = milli_damage(event.container.health_damage());
    if amount == 0 { return; }
    let victim = event.entity as u32;
    let player = event.source.causing as u32;
    let snap = lock(&SNAP);
    let Some((victim_uuid, dim)) = snap.bosses.get(&victim) else { return };
    let Some((player_uuid, pdim)) = snap.players.get(&player) else { return };
    if pdim != dim { return; }
    let mut hits = lock(&HITS);
    if let Some(h) = hits.iter_mut().find(|h| h.victim_uuid == *victim_uuid && h.player_uuid == *player_uuid && h.dim == *dim) {
        h.amount = h.amount.saturating_add(amount).min(LIMIT);
    } else if hits.len() < 256 {
        hits.push(Hit { victim, victim_uuid: *victim_uuid, player, player_uuid: *player_uuid, dim: dim.clone(), amount });
    }
}
pub fn flush(host: &mut dyn ServerHost, now: u64) {
    lock(&DEATHS).retain(|_, d| d.tick.saturating_add(2) >= now);
    let hits = std::mem::take(&mut *lock(&HITS));
    for h in hits {
        let Some(e) = host.entity(h.victim) else { continue };
        if e.uuid(host) != Some(h.victim_uuid) || !e.level(host).is_some_and(|l| l.dimension_id() == h.dim) { continue; }
        let Some(tags) = real_boss(host, e) else { continue };
        let Some(p) = host.players().server_players().iter().copied().find(|p| p.entity().id() == h.player) else { continue };
        if p.entity().uuid(host) != Some(h.player_uuid) || !live_player(host, p) ||
            !p.entity().level(host).is_some_and(|l| l.dimension_id() == h.dim) { continue; }
        let totals = contributions(&tags);
        if !totals.contains_key(&h.player_uuid) && totals.len() >= MAX_PARTICIPANTS { continue; }
        let old = totals.get(&h.player_uuid).copied().unwrap_or(0);
        let total = old.saturating_add(h.amount).min(LIMIT);
        if total == old { continue; }
        let tag = format!("{PREFIX}{:032x}_{total}", h.player_uuid);
        // Add first; a failed replacement never destroys the prior saved contribution.
        if !tags.contains(&tag) && !e.add_tag(host, &tag) { continue; }
        for old in tags.iter().filter(|t| *t != &tag && decode(t).is_some_and(|(u, _)| u == h.player_uuid)) {
            let _ = e.remove_tag(host, old);
        }
    }
}
pub fn capture(host: &mut dyn ServerHost, event: &LivingDeathEvent<'_>, now: u64) {
    let id = event.entity;
    let Some(e) = host.entity(id) else { return };
    if real_boss(host, e).is_none() { return; }
    lock(&DEATHS).remove(&id);
    if !normal_damage(event.source.damage_type) { return; }
    flush(host, now); // includes killing hit: official Post damage occurs before death
    let Some(tags) = real_boss(host, e) else { return };
    let (Some(uuid), Some(level)) = (e.uuid(host), e.level(host)) else { return };
    let max_hp = host.living(e).and_then(|l| l.max_health(host)).unwrap_or(SYMBIONT_MAX_HP);
    let totals = contributions(&tags);
    let players = host.players().server_players();
    let single = players.len() == 1;
    let dim = level.dimension_id().to_string();
    let mut recipients = Vec::new();
    for p in players {
        if !live_player(host, p) || !p.entity().level(host).is_some_and(|l| l.dimension_id() == dim) { continue; }
        if let Some(u) = p.entity().uuid(host) {
            if eligible_amount(totals.get(&u).copied().unwrap_or(0), max_hp, single) && !recipients.contains(&u) {
                recipients.push(u);
            }
        }
    }
    if !recipients.is_empty() {
        lock(&DEATHS).insert(id, Death { uuid, dim, tick: now, damage_type: event.source.damage_type.to_string(), recipients });
    }
}
pub fn finish(host: &mut dyn ServerHost, event: &LivingDeathPostEvent<'_>, now: u64) {
    let Some(d) = lock(&DEATHS).remove(&event.entity) else { return };
    if now != d.tick || event.damage_type != d.damage_type { return; }
    if let Some(e) = host.entity(event.entity) {
        if e.uuid(host) != Some(d.uuid) || !e.level(host).is_some_and(|l| l.dimension_id() == d.dim) { return; }
    }
    let Some(key) = Identifier::parse("wither_storm:command_block_book").ok().and_then(|id| host.item_key(&id)) else { return };
    let players: Vec<_> = host.players().server_players().to_vec();
    for p in players {
        if !live_player(host, p) || !p.entity().level(host).is_some_and(|l| l.dimension_id() == d.dim) { continue; }
        if p.entity().uuid(host).is_some_and(|uuid| d.recipients.contains(&uuid)) {
            // Native /give-style inventory insertion with owner-targeted overflow and no duplicate fallback.
            let _ = p.give_stack(host, ItemStack::of(key));
        }
    }
}
pub fn clear() {
    *lock(&SNAP) = HitSnapshot::default();
    lock(&HITS).clear();
    lock(&DEATHS).clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn reward_requires_actual_health_damage() {
        assert_eq!(milli_damage(0.0), 0);
        assert_eq!(milli_damage(-1.0), 0);
        assert_eq!(milli_damage(f32::NAN), 0);
        assert_eq!(milli_damage(f32::INFINITY), 0);
        assert_eq!(milli_damage(7.25), 7250);
        assert_eq!(milli_damage(9999.0), LIMIT);
        assert!(!normal_damage("minecraft:generic_kill"));
        assert!(!normal_damage("minecraft:out_of_world"));
        assert!(normal_damage("minecraft:arrow"));
    }
    #[test] fn persistent_tags_deduplicate_and_bound_contributions() {
        let tags = vec![format!("{PREFIX}{:032x}_2000", 1), format!("{PREFIX}{:032x}_6500", 1),
            format!("{PREFIX}{:032x}_1000", 2), format!("{PREFIX}{:032x}_9999999", 3),
            format!("{PREFIX}oops_1000"), "ws_symbiont".into()];
        let m = contributions(&tags);
        assert_eq!(m.len(), 2);
        assert_eq!(m[&1], 6500);
        assert_eq!(m[&2], 1000);
        assert_eq!(contributions(&(1..=100).map(|i| format!("{PREFIX}{i:032x}_1000")).collect::<Vec<_>>()).len(), MAX_PARTICIPANTS);
    }
    #[test] fn book_is_not_a_tool_or_foreign_namespace() {
        assert!(!command_tool("wither_storm:command_block_book"));
        assert!(!command_tool("other:command_block_sword"));
        assert!(command_tool("wither_storm:command_block_sword"));
        assert!(command_tool("wither_storm:iron_command_block_pickaxe"));
        assert!(command_tool("wither_storm:eye_of_the_storm"));
        assert!(command_tool("wither_storm:formidi_blade"));
    }
    #[test] fn threshold_solo_and_multiplayer() {
        assert!(!eligible_amount(0, 60.0, true));
        assert!(eligible_amount(1, 60.0, true));
        assert!(!eligible_amount(5999, 60.0, false));
        assert!(eligible_amount(6000, 60.0, false));
        assert!(!eligible_amount(6000, 120.0, false));
        assert!(!eligible_amount(6000, f32::NAN, false));
    }
}
