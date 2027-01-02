## 1.64.96-preview

- Restore independent original stationary chase, runaway attempts and distraction toggles, preserving existing protection and default timing.

## 1.64.94-preview

- Restore the original phase-seven bowels entrance base timer option (default six minutes, 1–30 minutes) and require the actual ultimate pursuit target to have a command-block tool before starting this timer. Preserve saved timer totals, existing final-stage opening, and the existing bounded random delay.

## 1.64.93-preview

- Restore the original configurable prolonged boating distraction (default 60 seconds, 30–300 seconds). Count only continuous loaded movement on water by the actual pursuit target. Existing distraction, beam scanning, and save data remain compatible.

## 1.64.92-preview
- Restore tractor beam block-cluster pickup and independent speed settings, preserving ground cluster sources and previously removed terrain.

## 1.64.91-preview
- Restore the server witherSicknessEnabled acquisition toggle for proximity, repeated pickups and new sickened kill conversion; preserve existing infections and combat.

## 1.64.90-preview
- Restore client controls for actual debris cloud, debris rings (including phase 6 visibility), native block cluster rendering and camera shake. Existing full effects stay default.

## 1.64.89-preview
- Restore original server options for real block-cluster pull speed, counterclockwise spiral chance and optional storm Symbiont summoning. See ORIGINAL_CLUSTER_RULES_PREVIEW89.md.

## 1.64.88-preview
- Restore the original cave rumble camera component with validated local settings and authoritative nearby storm detection; block changes and sound remain pending. See ORIGINAL_CAVE_RUMBLE_PREVIEW88.md.

## 1.64.87-preview
- Restore original per-head flaming-skull roar interval server configuration (1 to 100 seconds); validate pair, preserve existing defaults and native attack gating. See ORIGINAL_ROAR_INTERVAL_PREVIEW87.md.

## 1.64.86-preview
- Restore original configurable flaming skull launch speed (0.5 to 8.0), independent of normal skulls. Native Motion, strict config lifecycle and legacy defaults. See ORIGINAL_FLAMING_SKULL_SPEED_PREVIEW86.md.

## 1.64.84-preview
- Restore CWSM 3.3 underground storm audio suppression using native loaded local player sky light and solid-floor heightmap; only storm effects, no music, no other players or terrain changes. Documented adaptation thresholds and iOS pending. See ORIGINAL_CAVE_AUDIO_PREVIEW84.md.

## 1.64.83-preview
- Restore CWSM 3.3 cluster-free terrain near living Withered Symbionts. The original radius is not published; the port uses a conservative 24-block radius, including candidate extents and queued cell rechecks. Native same-dimension UUID validation, no added chunk scans, no change to spells or player attacks. See ORIGINAL_SYMBIONT_ARENA_PREVIEW83.md.

## 1.64.82-preview
- Restore documented CWSM 3.5 issue #2015: actual native projectile owner/target and scoped causing-entity marker prevent Symbiont friendly attacks during vulnerable phases. Preserve player attacks/deflections and admin kill. Impact gate only activates for two tracked Symbionts (or existing listeners). Native 188 tests; iOS pending. See ORIGINAL_SYMBIONT_FRIENDLY_PREVIEW82.md.

## 1.64.81-preview
- Keep terminal storm-group victory records in the native active dimension's persistent attachment and preserve legacy player history. Bounded 64 records; no terminal downgrade or overwrite of malformed typed data. Loads before restoration/adoption and flushes on existing victory events and server stop. Foundation for pet restoration, not yet pet respawning. No gameplay or resource changes. Native 185 tests passed; iOS save/restart pending. See ORIGINAL_VICTORY_STORAGE_PREVIEW81.md.
## 1.64.80-preview
- Restore the original opt-in falling-block to tractor cluster conversion for native ordinary falling sand/gravel/concrete powder. Default OFF, full state and identity guard, bounded four attempts, transactionally replace source with a real exact cluster carrier; no new scanning, no block entity replacement or extra drops. Main mass counts once, fragment carries no root mass. See ORIGINAL_FALLING_CLUSTER_PREVIEW80.md; iOS acceptance pending.

## 1.64.73-preview
- Restore all 18 original sickened spawn egg IDs and creative entries, including sickened snow golem, by using the existing persistent sickness tag and native summon path. Survival uses a strict hand transaction; creative retains the egg. All target body cells must be loaded and collision-free. NCLR uses existing vanilla species egg artwork and tagged vanilla mobs, not original separate entity models. iOS gameplay pending.

## 1.64.72-preview
- Restore the original CWSM 3.5 Command Block passive spawning in the Bowels (author changelog: https://github.com/nonamecrackers2/cwsm-update-info/blob/main/1.19.4-3.5-changelog.md). Only inter-wave ready windows, actual live core and owner, completed loaded arena, nearby survival/adventure player, non-peaceful. Conservative NCLR adaptation: one attempt per 200 ticks per owner, six total loaded owner core mobs including the main wave, four existing sickened variants, native clearance and player distance checks. No extra wave progress, no force-loading, no new IDs, no changes to prior boss encounters or resource files. Exact original random timing and species weights are not documented here; iOS gameplay acceptance pending.

## 1.64.70-preview
- Restore single-amulet lock/unlock in the crafting grid and dynamic type-tracking upgrade. Preserve four existing bindings, lock state, selected color, and other item components. Reject repeated type upgrades and unrelated ingredients; native crafting consumes one per occupied cell. No new controls or assets.

## 1.64.65-preview
- Restore the original phase-4+ main storm movement target priority for players carrying an Amulet (nearest carrier first). Check hotbar, backpack and offhand in the same authoritative inventory read already used for command-block tool checks every four ticks. UUID-keyed snapshot is rebuilt and cleared when inactive, so dropping or moving the amulet out of the inventory revokes priority; no stale IDs or external-container tracking.
- Restrict selection to live same-dimension non-spectator players inside the existing 512-block flight range, preserve resummon grace, ordinary nearest fallback, terrain flight and existing chunk tickets. The attack/impact nearest player remains independent and actual scan rays continue their random slow scan. Native tests cover phase threshold, nearest carrier, removal, slot layout, range, grace, ties and invalid positions. Device behavior pending.
- Original mechanic documented at https://crackerswitherstormmod.wiki.gg/wiki/Targeting_mechanics and https://crackerswitherstormmod.wiki.gg/wiki/Wither_Storm . Full original unlimited-distance pursuit, command overrides, randomized modes, chase timers and amulet linking UI are separate work. No changes to visuals, sounds, resources, recipes or ID.

## 1.64.64-preview
- Restore hold-to-scope phase meter using NCLR's actual custom item-use timer, spyglass pose, first-person FOV and hand suppression. Existing item ID, recipe and texture remain unchanged; vanilla start/stop spyglass sound plays once per observed use transition.
- Read only the first live, real main storm collision box intersected by the eye ray, from the server's bounded storm map. Occluding terrain or an unknown/unloaded ray prevents a read; do not force-load land. Actual sub-phase, Formidibomb eligibility, collapse/resummon state, current movement target presence and open bowels are reported. Release clears the scoped readout. No invented distracted/chase-timer status: those AI systems still need to be restored.
- Original author 3.3 changelog: https://github.com/nonamecrackers2/cwsm-update-info/blob/main/1.19.4-3.3-changelog.md ; official community FAQ: https://crackerswitherstormmod.wiki.gg/wiki/Guide:Frequently_asked_questions . Exact original UI/scope range is not public: use the existing vanilla scope sprite through the GUI API when available, otherwise a simple opaque circular-aperture adaptation, and a 1024-block bounded ray. This is not the upgraded phasometer.
- No changes to storms, scans, visuals, audio, behavior, other recipes or existing IDs. Native tests cover collision/invalid rays and real phase conditions, both orientations and fallback scope geometry; real iOS zoom/aim/GUI requires testing.


## 1.64.63-preview
- Restore the four shipped withered beacon sound events at authoritative root activation, tier increase, support linking and confirmed loaded deactivation. Ambient repeats only while a valid root is active, with a 240-tick cadence adapted to existing OGG durations. Do not emit deactivation on chunk unload; use block sound category. Exact original cadence is not documented. Existing models, sound assets, effects and ritual remain unchanged.

## 1.64.62-preview - Withered beacon beam visuals
- Restore the active Withered Beacon vertical beam and visible colored links from the author's CWSM 2.2 changelog and Withered Beacon documentation. Use the actual validated root and the same winning support of each color as gameplay. Send a bounded authoritative dimension-scoped snapshot every 80 ticks, explicit clear on invalidation, expire after 120 client ticks, remove on disconnect/world unload. No chunk scans beyond existing beacon validation, no force loading and no change to effects or ritual. The native SDK beacon beam renders its scrolling rotating core/glow for 2048 blocks without block-column clipping; foreground depth still occludes it. Support links use two unlit square shells in matching mineral colors, including sloped connections, not the original Java renderer. Original exact color/width undocumented; visual parity, long-distance visibility and FPS require NCLR/iOS testing. No new assets; existing textures unchanged.

## 1.64.61-preview — Withered beacon resummoning
- CWSM author's 2.2 changelog and original Wither Storm documentation: three wither skeleton skulls on an active Withered Beacon, cluster/command core ceremony, phase 4.0 with three minutes of player-attack respite. NCLR adapts the undisclosed exact ceremonial timings/positions with 100-tick converging real native block displays; requires three skulls in the used hand (creative one) until success, no intermediate escrow, interruptions preserve items, no terrain removal during the ceremony. Actual block entity identity, pyramid, difficulty, unobstructed loaded positions, player dimension, storm count and hand reverified. Native summon is tagged stage 9, consumed 18800, independent 3600 loaded ticks persisted in tags. Existing corpse recovery unchanged. Grace suppresses player chase, beam pull/bite, player-specific passive sickness, and projectile splash attacks/new symbiont/fragment spawning; ordinary-mob tractor and growth remain. Device visuals, actual summoning and inventory interactions require NCLR/iOS testing. No GUI or original beam linking visual in this change.

## 1.64.60-preview

- Restore withered beacon foundation structure and active native tick behavior: mandatory 3×3 lapis top, up to four complete mineral pyramid layers; 128-block main radius; homogeneous iron/redstone/diamond/emerald support platforms linked to a valid loaded same-dimension root, one support per color, directional infinite reach for same-dimension online players. The 32-block link range and 45-degree sector are NCLR adaptations where source numbers are not published. Reuse existing effect bundle, refresh only when actual loaded native structures are valid; no manual global coordinate-only cooldown or cross-dimensional leakage. Source GUI effect selection, rendered connecting beams, three-skull resummon and crafting conversions remain separate work; in-game testing pending.

## 1.64.59-preview

- Correct the player-only interpretation of the reported bug. Original CWSM 3.3 author changelog explicitly describes non-player mobs moving towards the center of tractor beams. Real eligible living mobs in the current scanned, clipped, visible ray now pull inward in main and fragment storms; root cache bounded to 64 real entity UUIDs, revalidated each tick, growth only after confirmed swallow. No player-mode fallback, no automatic head target-lock, no effect density changes. Retain all recent infection/trait changes including villager trade memory.

## 1.64.58-preview — Sickened villager trade preservation
- Original CWSM 2.2 author changelog describes conversion of villagers and zombie villagers with saved trades, gossip and trading experience. On a verified sickness death conversion capture only native merchant NBT (no UUID, equipment, inventory or brain); both variants use existing tagged villager template, persist the original trade snapshot in an entity-owned attachment and restore/verify it before clearing sickness. Ordinary villagers are unchanged; sickened villagers cannot open a merchant interaction. Legacy saves without a snapshot do not fabricate data. Actual iOS trade/cure and native conversion behavior pending.

## 1.64.57-preview — Player-only purple beams and sickened animal movement
- User-requested player-only purple tractor beam: both the broad scan and old cached main-head ordinary mob pull paths are removed, and split fragments no longer pull or chomp living nonplayers. Real living survival/adventure players still follow the independent slow scanning rays and collider checks. Existing passive item/small-slime intake, vehicle/object pull, block debris, skull attacks, beam/ring visuals and infection by proximity remain unchanged. Actual iOS mixed-mob test pending.
- Original CWSM 3.5 changelog specifies slightly faster sickened wolves and parrots and sickened animals sprinting after their targets. Real native transient movement/flying speed modifiers restore the speed behavior (+10% species, +30% pursuit, adaptation values where upstream exact values are unpublished). Only converted animals and confirmed actual hostile same-dimension targets, range 2.5–32 blocks; UUID-scoped bounded rechecks, no extra whole-world scans; cure/target expiry/close range removes the owned modifier while preserving base and unrelated modifiers. Native shared sprint animation/true iOS movement still need acceptance.

## 1.64.50-preview — Physical symbiont shulker bullet orbit
- Actual native targetless shulker bullets appear at spell charge start, steer on bounded expanding 80-tick spiral using ordinary velocity and native collision (no teleport/noPhysics). Gravity is compensated only during the active local controller: on interrupted save/reload the orphan falls naturally. UUID-scoped tracking, cap 12 per owner/64 total, launch only surviving real orbit bullets from their actual clear positions using native target/owner UUID and flight state, never respawn bullets destroyed during charge. Old interrupted cast is canceled, no hidden damage. Counts/radius/timing remain NCLR adaptations because source exact values are not published.
- 3.5 changelog says spiraling bullets break blocks they collide with. Native projectile impact hook only for tracked orbit shots, owner/dimension/current cast and recently armed swept segment check, exact event contact, mobGriefing true, loaded breakable ordinary block, no block entity, no core/commands/portals/unbreakable/high-resistance blocks, within 5 blocks of boss and bounded 8 successful breaks per shot. Successful native destruction cancels this impact so bullet continues; other impacts keep native behavior. No bulk terrain clipping, no new projectile IDs/assets. Actual device collision and game rule behavior require testing.

## 1.64.49-preview — Native symbiont shulker bullets
- Author's 3.5 change record references a spiral and extra bullets in phase two. Replace immediate target damage/slowness with native minecraft:shulker_bullet launches from an expanding rotating charge formation. Four/six phase-specific bullets are bounded adaptation values (original counts not published), individual initial tangent, Dir/Steps/TXD/TYD/TZD, Target and Owner UUIDs. Native engine resolves the target and homing flight, real impact/levitation; player may dodge or destroy projectiles.
- Actual loaded clear launch cells and volume, owner verified, scoped UUID cap 12 per boss/64 total, expire tracked bullets after 300 ticks or invalid player/dimension. This is a particle charge spiral and native homing launch, not yet the original full destructive bullet orbit; no extra terrain destruction or automatic damage is introduced. Existing effects/IDs/resources unchanged, device combat validation pending.

## 1.64.48-preview — Symbiont landing smash chain
- Author's 3.5 change record specifies consecutive smashes and larger phase-two explosion radius indicated by flames. Adapted to bounded two/three jumps, 4/6 block radius with 12 tick recovery, true loaded ground and actual descent; failed or interrupted hops do not hit. No instantaneous target damage, forced chunks, or terrain griefing. Impact checks nearby eligible players and attributes damage to the actual boss, with second-phase flame ring. No overlapping casts or premature vulnerability transition; an interrupted chain cancels on reload. Exact original timing and radii are not published. Device gameplay pending.

## 1.64.47-preview — Symbiont fangs and weighted summoning
Based on the author's [3.5 change record](https://github.com/nonamecrackers2/cwsm-update-info/blob/main/1.19.4-3.5-changelog.md) (blob a4d1c73f527fc334ac8003de0857623ed7ca4186): chaotic arrows, random fangs that can summon sickened illagers, two weighted summon pools and the same-faction symbiont damage fix.
- Spawn real native evoker fangs on loaded, supported, clear ground near the eligible target, with native warmup, owner UUID and normal collision. Removed the prior guaranteed instant magic damage for this spell. Bounded randomized group of up to 5/7 early/late fangs, chance of one illager reinforcement (25% adaptation) for true bosses only. If no safe ground exists the spell does not create imaginary hits.
- Randomized actual native arrow positions, aim and flight speed (8/12 arrows, actual native base damage retained); only spawn from loaded clear cells. Owner-attributed arrows/fireballs/skulls use native owner UUID; known tracked symbionts ignore damage caused by another tracked symbiont, without negating administrator/void damage. Exact original weights, counts and spread are not published: these are bounded adaptations.
- Full boss second pool at half remaining health, varied early zombie/skeleton/spider and later illagers; spawn from supported clear ground, reject occupied sites, maintain eight existing UUID-owned adds. Special scripted sickened adds are not treated as free field infection spread and are excluded from the storm's own acquisition. No terrain changes, new assets, IDs or nonboss encounter summon wave changes. Actual device boss combat and visuals need testing.

## 1.64.46-preview — 普通凋灵与患病生物

- 依据原作者 [3.5 更新记录](https://github.com/nonamecrackers2/cwsm-update-info/blob/main/1.19.4-3.5-changelog.md)，普通凋灵主目标选择排除实际已转化的患病生物。原生目标变更时清除新目标；原有五秒疾病扫描中复查已选中的生物，感染后放弃该主目标。不新增全世界扫描、持久标签、资源或注册 ID。
- 保护正常目标和原先患病阵营规则；不改变风暴本体、分体及共生体的攻击行为。引擎侧头独立索敌不经过现有目标变更钩子，暂不声称侧头或间接爆炸伤害免疫已还原。真实游戏战斗仍需验收。

## 1.64.45-preview — Natural vegetation intake

- Original author's [3.5 update](https://github.com/nonamecrackers2/cwsm-update-info/blob/main/1.19.4-3.5-changelog.md) describes vegetation being targeted more often without contributing to consumed mass. Actual vanilla short/tall grass, ferns, flowers and leaves now have priority over ordinary terrain in the existing loaded target search; the direct cell above a collider hit catches flowers that the collider ray skipped. Beam selection permits at most two extra existing candidates after a normal eligible target, preserving bounded budgets, independent ray and fragment behavior. Only known vanilla vegetation names are classified (not grass blocks, soil, logs, potted flowers or unknown mod IDs). Priority is an adaptation, not an upstream exact chance.
- Track real removed blocks independently of growth credit. Both immediate and queued/mixed cluster removal retain the actual visual voxels, particles, bite/animation and the existing progress multiplier for ordinary terrain. Vegetation contributes zero growth even after scaling; failed deletions contribute neither. Fragment visual cluster behavior remains separate from parent progression. No resource, registry ID, saved format or effect density changes. Mobile visual and progression testing still needed.

## 1.64.44-preview — 凋零共生体贡献奖励

- 对照原作者 [3.3 更新记录](https://github.com/nonamecrackers2/cwsm-update-info/blob/main/1.19.4-3.3-changelog.md)：击败真正的凋零共生体 Boss 后，参与战斗的玩家获得命令方块之书。使用原生伤害 Post 的真实生命伤害，以本体和攻击者的 UUID、维度验证，排除吸收、无伤、创意/旁观、管理/虚空伤害；有界记录，按玩家 UUID 累积写入本体持久标签，重复标签取最高值。单人有有效伤害即可；多人至少造成 Boss 最大生命值 10% 的有效伤害（原公开说明没有公布精确数值，此为 NCLR 适配阈值）。
- 死亡前收集最后一次实际命中，只有原生死亡 Post 确认才发放，取消死亡不发。腹腔半血非 Boss 共生体不发；仅实际同维度在线存活玩家领取。走原生 give_stack：优先背包，装不下时原生生成仅本人拾取的物品，不重复发放。命令方块之书可制作已有超级 TNT，进而制作最终炸弹；书不再误触腹腔开洞计时，真正的模组命令方块工具仍正常启用。
- 103 项 native 测试和正式 WASM 校验，保持所有 919 项资源、风暴光柱扫描、非玩家攻击和原版碎屑环不变；单人/多人实机掉落和满背包拾取仍需验收。

## 1.64.41-preview - Original passive absorption spirals

- Original author 1.19.4-3.5 / 1.20.1-4.2 changelog: loose items and small slimes follow an inward tornado curve. Keep the live pull-speed cap and reduce tangent near the collection point; no extra scans, particles or permanent state. Only actual registry slime/magma cube with size-one live dimensions uses passive suction; larger slimes still use normal beams, not a custom display-name test. Curve constants are NCLR adaptation, not claimed source-exact.
- Original 3.5 / 3.5.1 target exclusions: hunchback fish and squid excluded from mob pickup; armor stands excluded in main and fragments. Actual item stack, death, discard and growth confirmation rules unchanged. iOS motion and visual acceptance pending.

## 1.64.39-preview — 幼年风暴危机进化

- 对照 [原作者 3.4 更新记录](https://github.com/nonamecrackers2/cwsm-update-info/blob/main/1.19.4-3.4-changelog.md) 与 [原版风暴阶段说明](https://crackerswitherstormmod.wiki.gg/wiki/Wither_Storm)：幼年 0.0–3.2 阶段生命被正常伤害耗尽时，应强制进化至 4.0，而不是完成最终胜利。此次在真实 NCLR `living_death` 前置钩子确认本体及原生伤害来源，先实际恢复正生命并读回，才取消死亡，避免宿主对零生命被取消实体的 20 tick 自动清理。保持同一实体、UUID、位置、飞行和已有块簇，不进入旧退场/胜利记录/掉落/经验路径，无重复召唤。原版作者未公布精确的提前健康阈值；此处采用公开玩法描述的真实致命伤害，而非猜测非致命阈值。
- 直接进入原已有内部 stage 9（原版 4.0），吞噬量最低 18,800 且不丢失已累计质量，按现有阶段基础属性恢复满生命/护甲（三头受伤和旧射线状态清空、独立头重新索敌），同步真实血条、原生进化动画、既有音效/震动/粒子。原有完全体无敌与腹腔最终胜利路径保留；管理/虚空的 generic_kill/out_of_world、已毁核心、真实崩解、分体及恢复状态均不被复活。若宿主拒绝普通标签/属性写入，保留已救起本体并以其实际 UUID/维度验证后每秒至多一次重试（仅已跟踪本体）；无法确认正生命不假称取消成功。
- 新持久 `ws_emergency_phase4_v1` 标记为强制进化的最低阶段保证，正常阶段及吞噬量标签仍写回；重新加载时不回退、不给重复成就，真正的核心胜利和拆解状态优先。显式阶段调试命令可清除标记。突发断电跨多个宿主属性/标签操作不能声称原子。
- 增加隐藏挑战「糟糕的惊喜 / A Nasty Surprise」，仅实际造成致命近战或真实投射物伤害的同维度玩家获原生进度授予（核实真实伤害标签/来源；非管理指令、非环境伤害）。使用 NCLR 支持的 impossible 手动授予 criterion 和已有风暴核心图标、中英语言；现有进度树只含根节点，故暂以其为父项而非原版完整召唤进度树。没有增加贴图、模型、音乐或改动原有注册 ID。iOS 实际变身、进度提示和战斗仍需实机验收。
- 89 项原生测试，新增覆盖全部幼年阶段强制进化、普通/管理/最终死亡隔离、持久标记恢复、变身状态不重置身份和实际吞噬历史、真实武器来源判断。

## 1.64.38-preview — 患病生物阵营行为

- 依据原作者公开 [3.3](https://github.com/nonamecrackers2/cwsm-update-info/blob/main/1.19.4-3.3-changelog.md) 和 [3.4](https://github.com/nonamecrackers2/cwsm-update-info/blob/main/1.19.4-3.4-changelog.md) 患病生物行为说明：野外患病生物保留生存玩家优先索敌，无玩家目标时在24格内检索普通原版生物；每个维度一次最多32次局部查询，每次最多96个候选，轮换样本；排除同阵营、核心或分体辅助生物、受保护及驯养目标、不扫描其他模组，核心战波次脚本不参与传播。原生目标变动钩子清除患病同阵营目标，近战补偿先检查实际碰撞射线。
- 已选目标的真实伤害Post钩子仅在实际生命值损失且来源匹配时排队；下一tick重新校验攻击者及目标UUID、维度、存活和阵营，附加5秒凋零I（适配参数）。无伤格挡、吸收、其他伤害来源或已死亡不触发；支持已选目标的近战、箭、三叉戟、蜇刺。未选中的自然攻击、特殊爆炸及远距离攻击不保证带该附加效果。
- 传播以真实死亡的前后成对钩子为准，取消死亡无新生；实际来源为存活患病野外生物且仍匹配UUID，真实击杀回复3生命（适配参数）。支持既有可转换模板、原有暴露感染死亡路径，普通铁傀儡不会转化（原作者明确例外）。原版僵尸直接把村民转为僵尸村民时，引擎不走死亡尾部，故不另造第二只实体；这一特殊转换尚不完全等同原版 CWSM。
- 保留原版模板而非新专有AI，正常掉落仍按宿主死亡机制，未改变疾病时钟、全部视觉资源、内部ID及现有存档格式；iOS实际战斗、状态与帧率待用户测试。84项原生测试含阵营、免疫、实际命中、死亡确认及旧病变保护。

## 1.64.37-preview — 五阶段真实天空渐暗

- 对照 [原作者 3.3 更新记录](https://github.com/nonamecrackers2/cwsm-update-info/blob/main/1.19.4-3.3-changelog.md) 与 [天空、云层、雾色说明](https://github.com/nonamecrackers2/crackers-wither-storm-mod/wiki/Advanced-Modification#sky-darken-colors)，修复旧逻辑将阶段5吞噬进度固定为0.5、仅修改雾色的问题。从阶段5（195000）到5.5（273200）按真实服务器吞噬量从无到完整天象；5.5及之后保留此前近处85%最大混合强度，200格内完整、200至400格平滑恢复。多个风暴以最强当地效果为准，不因选择远处高阶段风暴压掉近处气氛。
- 单独可协商的 ambience_v1 每10 tick同步一份当前维度真实根风暴UUID、阶段、吞噬量、位置和崩解状态（至多两只，不把分体误作主风暴）；即使巨型模型尚未被客户端追踪，仍可按真实距离显示天象。显式空快照和45 tick时效、维度检查、单调序号，避免死亡、卸载、换维度及旧消息造成残留。旧同步协议不变；旧服务器只按真实可见阶段近似，不伪造吞噬进度。
- NCLR 原生天空、云层和大气雾色渲染钩子共同插值；夜晚亮度依据游戏已经计算的颜色，保留云层透明度、水/岩浆/细雪雾、昼夜、天气和实际光照。离开或真实胜利崩解逐步恢复；客户端卸载/断开清理状态。天空及云层采用与原有暖灰红雾色一致的暗色近似，并非声称原作者未公开的 RGB 常量完全相同。仅改变客户端画面，不修改服务器天光、时间、天气、怪物燃烧规则。
- 不削减光束、风暴环、触手、原方块簇数量或模型细节，不添加资产、音乐或额外几何。80项原生测试包含真实5→5.5区间、距离、多风暴、协议边界、旧消息、过期、换维度、夜间及平滑恢复；iOS图像呈现及帧率仍待实机。

## 1.64.36-preview — 独立飞升方块簇与拆解坠落

- 对照 [原作者公开的 Block Cluster Revamps](https://github.com/nonamecrackers2/cwsm-update-info/blob/main/1.19.4-3.3-changelog.md)：每簇按自己的实际飞行时间逐步加速，而非风暴的全局存在时间；地形簇绕着质量体吸收点盘旋收拢，光束簇仍独立向各自头部收拢，分体按真实两 tick 间隔推进。已有 24 簇展示容量、完整块形状与原资源不减。
- 最终炸弹确实拆解风暴、命令方块胜利崩解开始时，正在飞升的真实多方块展示簇从吸力脱离，保留原形状及速度并受重力下坠、碰撞产生对应方块粒子。单向状态释放，重复事件不重置；拒绝或未知位置不重复结算，拆解时取消旧目标的未完成地形任务。
- 已真实删除的地形质量原本就是即时结算，坠落簇仍为无掉落的视觉对象。为避免复制物品、写入错误方块或重复进化，不在落地时再放置世界方块。这与原版实体落地还原方块有区别。解绑、死亡、清理按真实 UUID 校验，不移动其他 ID 复用的实体；不请求未加载区块、有限下坠时长。高度异于方块建造上限时，用合法Y核对是否持有X/Z区块，不消失于建造高度处。
- 75 项原生测试通过，包含独立飞行加速、螺旋收敛、光束直行、真正区块高度边界、单向坠落和限时。iOS 实际渲染、碰撞轨迹、帧率仍待用户验收。保持原 ID、存档格式、全部已有特效资源。

## 1.64.35-preview — 三头独立咆哮与咬合

- 主头、左头、右头的咆哮及吞咬状态分别计时，通过 H2 同步独立掩码；受伤、真实发射、玩家咬合、光束吞噬、方块簇吞咬分别对应其实际头。H1 及旧单头分体消息仍可读取。未生成/拆解消失的侧头不参与动画，不改变完整光束、风暴环、触手与方块簇特效。
- 避免同一生物同时在头部近距离及吸收盒被重复吞噬：一次原生伤害事务，确认死亡后才增加吞噬量、回复生命；掉落物销毁成功才计数。保留现有内部 ID 和存档格式。
- 71 项完整原生测试通过；实际 iOS 动画与战斗帧率待实测。

## 1.64.34-preview — 独立牵引光束与目标

- 每个头按实际头部坐标独立寻找可攻击玩家，目标与首个实体方块碰撞点同步到客户端；头部角度、牵引、方块吸取、液体吸取及远程齐射使用同一个服务端射线缓存。光束无遮挡时保留完整原版视觉，遇障碍按实际距离截断并保持锥形比例。兼容旧分体同步，受伤头熄灭。68 项原生测试通过。

## 1.64.33-preview — 三头战斗视觉对齐

- 统一左右头的模型位置、受伤标记、牵引光束、发射头颅、方块回收及吞噬索引。头部锚点使用真实绘制矩阵和头部根骨骼偏移，修正早期高度与侧头错位。独立受伤头才持续甩头，未受伤头不跟着错误摇晃。66 项完整原生测试通过。保留全部既有视觉特效。

## 1.64.32-preview — 真实飞升方块簇

- 用 NCLR 数据声明的静音无 AI、免伤视觉载体承载同一球形采集任务成功删除的全部方块及其真实状态；一簇一个实体、原坐标布局、统一自转，客户端使用 Minecraft 原始烘焙方块渲染。保留吸收、阶段成长、真实地形删除预算和旧显示回退，不额外生成战利品。调色板同步支持晚加入、重进与短暂数据延迟。

## 1.64.31-preview — 最终炸弹完整视觉

- 新放置最终炸弹持续产生环绕紫色粒子（原生区块的计划 tick，可保存），保留普通红石点燃。点燃后粒子轨迹和密度随真实引信加剧，爆炸产生32 tick扩散冲击波。符合实际风暴拆解条件时，追加从质量体飞散、旋转下坠的真实腐化方块模型（纯视觉，不增加战利品或重复吞噬），并触发镜头震动。

## 1.64.30-preview — 完整视觉恢复

- 恢复原尺寸的独立头部紫色牵引光束，保持深度检测，镜头进入光柱时淡化。恢复完整早期环绕碎片与吞噬、进化漩涡密度、原版碎屑环透明度及 24 个飞升方块展示容量。保留阶段模型、区块驻留与移动端缓存优化；实机性能需后续验证。

# 凋零风暴 1.64.29-preview（2026-12-28）

基于 GitHub main 59ef97a05a829ac6d31186a3fa01499e5da5109a（本地 be21b0b）。开发者 codex。针对上一版实机反馈的风暴移动慢/远距离消失，不撤销已有效的性能和遮挡修复。

- 根据 SDK 一般实体渲染源码，恢复无限渲染边界触发特殊剔除旁路，本体、分体召唤/认领时设置。保留阶段模型正确缓存、环重叠修复及移动端地形预算；远景绘制成本可能增加，需实机确认。
- 追踪按阶段设置 12/18/34 格合理水平停留距离，超出后明显推进。早/晚期速度有界、逐步转向并防止越过停留距离，不再依赖旧约 77 格死区或 30 分钟静止计数；保留充能、炸弹恢复、死亡崩解等暂停条件。
- 使用现有临时区块票据 API：最多两只根风暴，各最多当前和相邻目标两格区块，不启用自然刷怪，不持久保存，离开范围、死亡和停服释放。跨未加载区块边界先请求驻留再推进，宿主拒绝移动时不假设已成功。地表扫描校验区块、兼容负高度。
- 紫色光柱仍不渲染；牵引、吞噬、旧资源和存档保持。真实 iOS FPS、远景与驻留行为需设备验证，测试计划见 docs/1.64.29-preview-testing.md。

## 实际验证

- Rust 1.99.1，优化 WASM 构建成功（3m21s）；56 项纯逻辑测试通过，官方 HMOD check 返回 ok:true。
- 917 个资源完全一致，ZIP CRC、清单哈希、WebAssembly.validate、原始导出及 env.memory 均通过；原始导入 2301 / 候选 2300 / 新增 0。源码、清单与编译 staging 和安装包逐字节一致。
- HMOD SHA-256：57bcbb8c2e92d48f5c70976f7e747424a0502a17f4b7138b061a3e53a1ef2905。
- 真实 iOS NCLR 移动、远景渲染、票据及 FPS 未实测，详见 docs/1.64.29-preview-validation.txt。

# 凋零风暴 1.64.28-preview（2026-12-28）

基于 GitHub main 2b965bdfdc15eaba09912e76c357ef3ce87ae3e3（本地 e6b85dc），开发者 codex。修复用户反馈的 iOS 低帧率、持续紫柱遮挡视野。

- 统一预缓存与实际绘制的质量体索引，修复阶段 1..12 逐帧即时大模型回退；缓存分块计数。根据阶段使用保守有限渲染边界，避免无限范围渲染请求。
- 完全关闭世界牵引光柱提交，不删牵引、吸块、头部受伤、攻击或已有资源；碎屑环合并重复面，早期碎屑稀疏化，漩涡粒子模型减少。
- 限制地形查询、方块更新、展示簇数量，去重牵引采样，水/岩浆删除分批执行；保留正常的实际删除进度折算，可能降低地形吞噬速度。
- 保持原模组 ID、全部已有资源、存档数据和单人剧情。本环境不能实测 iOS FPS、边界剔除与游戏效果；详细定位与验收见 docs/1.64.28-preview-testing.md。

## 实际验证

- Rust 1.99.1，真实 WASM 编译成功（2m45s），52 项纯逻辑测试通过；官方 HMOD check ok:true。
- 917 个原有资源逐字节相同；ZIP CRC、清单 SHA-512、WASM validate、原始导入 2301 / 候选 2300 / 新增 0、四个原始 horizon 导出均通过。源文件与编译 staging、包内一致。
- HMOD SHA-256：528507c4946cc64ab0078678356aa542c6df8f3ffdea80ad51552cb9b18fe18e。
- 尚未运行 NCLR/iOS 实机，目标是减轻卡顿，不能宣称已达到指定 FPS。

# 凋零风暴 1.64.27-preview（2026-12-28）

基于 1.64.26-preview（GitHub aa82fbd834e36ac2370e1d769cefe1410d7e16e3，源树与本地 b06dc89 一致）。开发者 codex。本轮优先完成单人最终战胜利流程，以现有用户提供的模型和资源实现独立的 NCLR 崩解表现。

- 维持既有 360 tick 和 13→14→16 序列，持久保存崩解进度，阶段边界、每 20 tick 以及正常停服刷新 checkpoint。重复核心死亡回调不会覆盖更高的已保存进度；旧版只有 ws_core_defeated 的存档从开始恢复。
- 新增有限的单人胜利 UUID 记录（最近 64 个），使核心摧毁不依赖短期实体 ID，晚到的分体、腹腔辅助实体按明确的拥有者和角色清理。记录终态优先，不把未加载或未知实体误判为死亡。
- 崩解期间停止普通攻击、目标追踪和吞噬队列，控制下降和实际血条；确认宿主表面和加载状态再下降或将原本掉落放到地面上方。保持原本掉落物种类、数量及死亡回调，避免另设重复奖励入口。保留管理员/虚空的原有杀死路径。
- 使用已有模型的渐进缩小、倾斜、碎屑环淡出、分体沉降，自现有音效和粒子触发路径加强过场。同步消息只追加一个可选时间字段，不更改旧字段顺序、资源和模组 ID。
- 正常停服保存后清理主要会话内存状态，避免下一世界继承旧实体 ID。旧存档不依赖新数据字段，不增加多人联机功能。玩家数据保存失败、非正常退出或超过 64 个记录的历史孤儿仍需要实机确认；奖励与存档写入非原子操作。

## 实际验证

- Rust 1.99.1，两次真实 WASM 构建成功，最终构建 3m13s，48 项纯逻辑测试全通过；官方 HMOD check 返回 ok:true。
- 原始 WASM 2301 个导入，候选 2300 个；新增 0。WebAssembly.validate、既有 horizon 导出、env.memory 和兼容 profile 校验通过。
- 917 个资源完全一致；清单、ZIP CRC、WASM SHA-512、源文件与实际编译 staging 逐字节一致。HMOD SHA-256：17cf3ab0943fed99d9bca460b86feceb1c72b2786734dad8f6b166991acdf2d8。
- 实际 iOS NCLR 游戏与宿主布局仍未运行，不声称完整通关或游戏内效果已经过实测。具体实机验收与验证输出见 docs/1.64.27-preview-*。

# 凋零风暴 1.64.26-preview（2026-12-28）

基于本地 1.64.25-preview（f0617b401c8f782d154b76b2bf7d22abd0026ed7）。开发者 codex。针对用户最新 iOS 日志报告的 WASM 加载失败，不回退单人玩法，不增加多人功能。

- 重新核对用户原始 HMOD 和 1.64.25 的实际 WASM 导入。新 SDK 的 15 个接口尚不在旧宿主中，现有源码均未调用它们；通过经官方合同校验后处理生成文件的显式 guest profile 移除这些具名导入，误用时明确失败，不给出伪造结果或调用未经验证的数字 ID。
- CALLS 只声明当前源码明确实现的 31 项回调和自动生成的 Hooks::subscribed；避免把未实现的默认回调宣称为模组能力。保持其余宿主调用编号、名称和编码不变。
- 用数值稳定的平面距离计算替换 hypot，消除额外的数学符号导入。
- 旧 SDK 回退尝试因官方生成宿主哈希未通过而放弃；首次 profile 构建虽然编译成功但实际导入检查仍失败，因此未交付；修正 crate 名称后重新真实编译并检查候选产物。

## 实际验证

- Rust 1.99.1，真实 WASM 构建成功（3m20s）；43 项逻辑测试通过，官方 HMOD check 返回 ok:true。
- 原始 WASM 的 2301 项导入与本版 2300 项逐名、逐类比较，新增导入为 0；WebAssembly.validate、既有 horizon 导出与 env.memory 检查通过。
- 917 个资源字节完全相同；ZIP CRC、包内源码与编译 staging 一致、模组 ID/API/配置、清单 SHA-512 校验通过。
- HMOD SHA-256：33b9fa770f715511fc194772cb6b6a935e43091f18bc819c410ba48e9cc88a10。
- 没有用户实际 iOS NCLR 二进制或该设备的标准库，实际游戏加载、宿主布局与游戏内通关未验证。验收计划与具体结果见 docs/1.64.26-preview-*。
- 本地 Git 以 codex 提交源码兼容修复（af035f9）及本版构建记录。GitHub main 已核实仍为 1.64.22-preview（b0be04d），直接 Git 无认证，插件成功建立 1.64.23 的暂存 Git 对象但后续提交授权被拒，未移动远端分支；不宣称已同步。

# 凋零风暴 1.64.25-preview（2026-12-28）

基于本地 1.64.24-preview（2ef593ad0922174e500193b694ca601e6a7a83e9）。开发者 codex。用户要求优先单人游戏内容，不再开发多人联机，交付仅 HMOD。

- 新分配腹腔采用 `ws_layout_3`，保留旧布局 1、2 和已分配区域、返程字段；在已有确定性洞壳内按区域种子生成新的外围高低掩体、灯块和骨堆，保护核心防御环、出生区与中央通道，便于单人绕行。未复制上游关卡；不增加素材或修改旧资源。
- 修复 flat 腹腔的实际地下材质与完成标记冲突：两个原有保留位置（y=124/125）允许从自然硬化血肉设置持久萤石标记，其他非空气方块仍不替换。已完成洞窟不再构造整份生成计划。未成功写入标记时仍使用安全的空气填充，旧版未标记存档可能填回玩家曾挖空位置。
- 波次小怪和共生体的出生候选增加确定性环形备选位置，仍必须由宿主确认区块加载、地面与三格净空，所有候选均失败的情况下保持等待。到达生成时限后每 5 tick 有界重试，避免永久卡在单一封堵位置或无界每 tick 查找。
- 第二波腹腔共生体召唤时直接写稳定核心所有者标记，认领旧保存实体时兼容具有相同父 UUID 和 rush/non-boss 标签的实体；保持血量与施法检查点。只有真正击杀才写入击败标志，缺失不算击杀。已生成但找不到时，核心附近九个区块加载、十次连续成功空扫描后才尝试补生；若后来读到重复者，保留血量较低的实体。发现已加载而偏离竞技场的共生体时可安全移回出生候选；已击杀的不重新生成。核心检查点格式与既有战斗阶段不变。
- 保持模组 ID、API、资源和旧存档的版本字段。不新增联机行为。恢复机制和新外围结构是基于现有代码、现有资源的单人 NCLR 适配，实际游戏表现、低视距及跨重启加载仍须实机测试。

## 实际验证

- Rust 1.99.1，真实 WASM 编译完成（最终增量 14.60 秒，31 条已有警告）。42 项纯逻辑测试全通过（新增标记、布局 3、出生候选、共生体恢复计时）。
- 官方 HMOD 检查 ok: true；ZIP CRC、清单 SHA-512、Node WASM 格式校验、上一版四个 horizon 导出、env.memory 通过；全部 917 项既有资源逐文件字节相同；编译与封包源码逐字节一致。
- HMOD SHA-256：02901f7a0989feb7f2e27cdb839c43bcf54e405568896a3bb61d6c8b88a3c14f。
- 无 NCLR/iOS 实机运行；未声称单人整体通关已通过或已完成原版全部内容。验收步骤和实际输出见 docs 目录。
- 变更保留本地 codex 提交；GitHub 远端写入仍受此前授权问题阻碍，本轮未推送。

# 凋零风暴 1.64.24-preview（2026-12-28）

基于本地 1.64.23-preview（5c93f4957883da47fc0ff475c70e87a880f1950f）。开发者 codex。

- 腹腔触手新增六节共享的曲线几何，一个可受伤根实体与至多六个无独立血条的受击载体；客户端使用共享关节端点绘制，服务端根据关节位置移动实际实体碰撞盒，禁止隔墙放置碰撞载体。已有触手实体 ID 不变，根碰撞高度调整为 1.25 格；新增一个辅助实体注册 ID，不新增模型、贴图或音频。
- 在 NCLR SDK 的实际 living_incoming_damage 钩子中捕获辅助部位命中，取消辅助实体独立伤害，下一 tick 将伤害类型、数值和仍存在的来源转交到根。对同根、同来源、同类伤害，同一 tick 只转发最大值；根已收到同来源的直接命中时不重复转发。无来源环境伤害不转发；辅助实体没有独立波次击杀记录或经验掉落。由于 SDK 没有注册自定义真正 multipart 的接口，弓箭碰撞结果、耐久消耗、原生命中副作用仍可能不同。
- 加入根的持久锚点、击退取消、父 UUID/归属/部位索引标记、加载去重与孤儿清理。根死亡仍使用原本波次检查点，不改变上一版核心血量或返程数据；旧根首次认领当前位置。
- 前摇、固定目标击打和恢复改为持续姿态变化；预警粒子每 5 tick 重绘。第一波实际攻击额外检查玩家 AABB 与共享分段碰撞盒相交，并保留已有遮挡查询；第二波保留原本固定落点冲击区域，攻击频率、伤害及波次推进条件不变。
- 所有新增几何、参数和碰撞逻辑是本次 NCLR 适配，非完整上游 multipart。915 个既有资源字节相同，1 个既有实体注册 JSON 的碰撞尺寸调整，新增 1 个辅助实体注册 JSON；无外部资产或代码增加。保留全部原资源路径和模组 ID。

## 实际验证

- 恢复 Rust 1.99.1 并真实完成基础 SDK WASM 编译（3 分 42 秒）；首次修改版编译发现 EntityRef::uuid 需要可变 ServerHost，修复后真实 WASM 编译成功（13.93 秒，31 条模组警告）。
- 38 项纯逻辑测试通过；官方 HMOD 检查 ok: true；Node WebAssembly.validate、上一版 horizon 导出及 env.memory 导入检查通过。
- ZIP CRC、模组 ID/API/配置及清单 SHA-512 校验通过；两个实体定义与源码文件逐字节相同，编译源码哈希与交付一致。
- HMOD SHA-256：2d7da6a6a92e4f72ba853ea7673f49f060d3236db1a987e5d04d7068b1bd7da9。
- NCLR/iOS 实际游戏未运行，不能保证新实体本地和联网命中、伤害副作用、辅助物理冲突、性能和保存/加载的完整表现。实机测试计划和实际命令结果见 docs 目录。

# 凋零风暴 1.64.23-preview（2026-12-28）

基于 GitHub b0be04d191eb605e1efb8530d18a95f02ef76ad2。开发者 codex。

- 珍珠弩接入 NCLR SDK 的实际物品 use_duration、use_animation、living_entity_use_item_finish 和 tooltip 钩子：由瞬间装填调整为长按装填，快速装填 I/II/III 调整持续时间，完成时从服务端库存消耗珍珠，提前松手不执行装填；保留原有弩的充能字段、发射真实投射物、耐久及洞口传送逻辑。使用 SDK 的作用玩家/集成服务器房主身份识别；客户端仅呈现装填动作和状态，服务端负责物品变化。未实现完整弩改装、所有附魔效果与资源动画；需要实机验证。
- 第一波防御触手改为固定方向的条带预警和击打；第二波改为固定落点范围预警和击打。攻击时不再重新瞄准；使用真实碰撞体射线查询阻止穿墙伤害，缩小垂直判定范围，加入击打姿态和受击颜色反馈。触手生成要求四格净空而非三格。仍使用原有独立死亡状态、六段绘制及单一实体碰撞载体；攻击尺寸、位置、节拍和姿态为此次适配参数。
- 新分配的腹腔区域将写入 layout 2 版本标签，按存档持久区域坐标确定椭圆洞窟轮廓及支柱、骨堆位置变化；返程记录保存布局版本，重载后保持稳定。现有区域和无版本旧存档保持布局 1；沿用原有安全填充和持久完成标记，不更改核心、入口及出生点位置。尚非上游完整随机结构生成。
- 保留原有 ID、数据结构及全部 916 个资源；未新增外部游戏代码、模型、贴图或音频。

## 实际验证

- Rust 1.99.1 恢复成功，SDK 基础 WASM 构建完成（6 分 47 秒）；最终修改版真实 WASM 构建成功（23.72 秒，31 条模组警告）。
- 34 项纯逻辑测试全部通过；官方 HMOD 检查 ok: true；Node WASM 格式校验、前版 horizon 导出及 env memory 导入验证通过。
- 916 个资源与上一版逐文件字节一致，没有新增或删除资源；ZIP CRC、模组 ID/API/配置及清单 SHA-512 校验通过，编译组源码哈希与交付源码相同。
- HMOD SHA-256：60592142361e854264b2d3b14f04846656a22ea8440313c6db2cf21cc25d1fc4。
- 未运行真实 NCLR/iOS 游戏，不能保证长按、实体姿态、粒子预警、地形和存档在实机的表现完全符合预期；验收计划和实际验证输出见 docs 目录。

# 凋零风暴 1.64.22-preview（2026-12-28）

基于 GitHub 2f9db3fc6c51eb4b9e520ab15ae9333ca4e72bb8。开发者 codex。

- 将旧腹腔自动修复改为只填空气，禁止覆盖已有非空气方块以及被占用的完成标记坐标；去重生成计划，保存原洞窟和基座标记。未标记存档中被故意挖空的计划位置仍可能被填充，标记被占用时可能重复安全扫描，建议先备份。
- 原有珍珠弩物品接入双击装填、持久弹药状态、真实末影珍珠投射物、方向/速度和耐久。宿主原生珍珠传送钩子允许直接进入腹腔而不发生第二次普通传送；两次真实位置观测补充高速穿越检测。不具备完整长按装填动画及普通弩附魔规则。
- 新开洞的风暴以 UUID 分配 256 格间隔的同维度独立腹腔区域，隔离生成队列、基座、核心、守卫、共生体和返程归属；已开洞旧存档保持原坐标。加载态槽位冲突回避，独立区域仍复用既有洞窟布局，并非独立维度或完整随机生成；迟加载核心及狭窄世界边界仍需测试。
- 外部本体区块使用 SDK 原生临时票据按所属 UUID 保活；9 个区块随本体移动，重叠不重复释放；玩家离开、断开或正常关服后清理。保存最近所属区块，重启后尝试重新保活；前提是宿主已打开该维度。
- 第一、二波新增可独立击杀的防御触手实体及新编写的六段摆动动画，复用用户已有纹理与绘制代码。触手分别独立预警、攻击、击退并保留各自死亡记录；波次结束清理，第三波守卫机制不动。16/24 HP、攻击节拍及模型尺寸为本次适配参数；完整原版多段碰撞、动画与专用弩行为仍未还原。
- 未新增外部游戏代码、素材或音频；原有模组与物品/方块 ID 不变。新增一份自定义触手实体类型注册 JSON。

## 实际验证
- 初次构建尝试远程 SDK 时 TLS 失败，已改为使用已有 NCLR 源码 SDK 路径；三轮后续实际构建成功，最终 WASM 编译耗时 14.75 秒、30 条模组警告。
- 31 项纯逻辑测试全部通过；官方 HMOD 检查 ok: true；Node WASM 格式、前版 horizon 导出和 env memory 导入校验通过。
- 915 个原有资源字节一致，新增 1 个实体注册 JSON；ZIP CRC、模组 ID/API/配置和 WASM SHA-512 校验通过。
- HMOD SHA-256：c02cd8bdcb3e13bae503303549d1966ac46b08744541b698631e57777fc1c051。
- 实际 NCLR/iOS 游戏未运行，不保证新实体、弩交互、远坐标、区块票据和跨维度存档在实机环境无问题。实机测试计划及命令输出见源码 docs 目录。

# 凋零风暴 1.64.21-preview（2026-12-28）

基于 GitHub `bb54b487eb39bbe43fca26e86e05de1c0ec875f7`。开发者 codex。

- 腹腔入口改为现有主头锚点附近 4.5 格范围；洞口未打开时禁止进入。利用实际 NCLR 投射物查询和撞击事件接入末影珍珠穿越及命中确认，普通末影珍珠仍保留原版宿主行为。弩装填珍珠尚未实现。
- 返程位置绑定所属风暴 UUID，保留旧存档中的坐标与维度字段；对应核心或本体死亡时释放在线玩家，传回时清除速度、跌落距离并附加缓降。主人未加载约 10 秒后兜底撤离，避免无限滞留；非死亡证明。手动退出命令保留。
- 修复洞窟构建队列遇到未加载区块时阻塞的问题；限额轮转重试，完成后不重复重建。洞窟与基座添加持久完成标记，全部基座放置后才允许新核心生成；无标记旧存档可能一次性修复并覆盖局部改造，建议备份。现有固定竞技场仍不能承载多场独立腹腔战。
- 在第一、第二波未开放攻击时增加有预警的范围防御脉冲，造成击退及不同伤害；利用现有粒子、音效与宿主伤害 API，不添加外部资产。周期、范围、伤害与入口距离为本次适配参数。未制作独立的可摧毁触手实体或模型。
- 参考公开机制资料 [Bowels](https://crackerswitherstormmod.wiki.gg/wiki/Bowels_%28Dimension%29)、[Wither Storm](https://crackerswitherstormmod.wiki.gg/wiki/Wither_Storm)，未复制外部游戏代码、模型或音频。

## 实际验证

- 首次构建发现实体 UUID API 需要可变宿主引用，已纠正。最终实际 WASM 构建成功（13.91 秒，30 条模组警告），生成组源码与交付源码哈希一致。
- 26 项纯逻辑测试通过；官方 HMOD 检查 `ok: true`；Node WebAssembly 格式、上一版 horizon 前缀导出与 env memory 导入检查通过。
- 915 个资源与上一版字节一致；ZIP CRC、模组 ID/API/配置及清单 SHA-512 校验通过。
- HMOD SHA-256：`d2c790cde5e67ee342550bb4ebb8fc07c5940fd88b21e63001e3c5aae6dcfaf4`。
- 未运行真实 NCLR/iOS 游戏；不能确认入口碰撞、跨维度、生成和伤害的实际表现。实机验证计划和真实命令输出见源码 docs 目录。

# 凋零风暴 1.64.20-preview（2026-12-28）

基于 GitHub `b1ab76992bd09dc8b0f9ea8ecb4db20067c84cf1`。开发者 codex。

- 腹腔核心在波次未完成时逐步上升约两格、完成时下降到原基座高度；按固定竞技场高度设计，避免四格上升与穹顶冲突。命令方块矿车显示体随实际核心同步，成功扫描实体后修复缺失显示体并去重。
- 第三波增加三个独立的腹腔守卫，有各自编号、24 HP、近距离攻击与拉近玩家机制；使用 NCLR 内置潜影贝模板并配置开壳、地面附着位置和位移后恢复位置。非原版专有头部模型或完整触手 AI；具体血量、距离、速度和位置为本次适配参数。
- 末段必须清除全部三个守卫且小怪生成完成，才开放核心最后一击。死亡编号用位掩码记录至核心标签，兼容旧六字段检查点，旧版已经完成第三波的存档不强制重战。按 UUID 隔离同归属实体，核心死亡后清理自己的守卫。
- 修复原有普通小怪和第二波共生体可能在穹顶上生成的问题：在竞技场内部寻找已加载、下方有支撑且三格净空的位置；没有合适位置则暂不推进生成次数。若玩家全部堵住备选点，仍需实机评估恢复流程。
- 参考公开机制说明 [Wither Storm](https://crackerswitherstormmod.wiki.gg/wiki/Wither_Storm)，未复制外部代码或增加外部游戏资产。固定单竞技场、末段守卫外观、触手战、入口交互和移动端真实游戏验证尚未完善。

## 实际验证

- 恢复 Rust 1.99.1 工具链后，实际完成 SDK 全量 WASM 构建（3 分 58 秒），最终源码重新增量构建成功（11.33 秒，30 条模组警告）。
- 23 项纯逻辑测试全部通过；官方 HMOD 检查 `ok: true`，Node WASM 格式、上一版 horizon 前缀导出及 env memory 导入检查通过。
- 915 个资源与上一版字节一致；ZIP CRC、模组 ID/API/配置及清单 SHA-512 验证通过。
- HMOD SHA-256：`f194bcec8da4b6fd07838f1fb5ef795dc0239238c99e253ee38d0f090407326b`。
- 真实 NCLR/iOS 游戏未运行；守卫模板、生成/清理、实际伤害与存档时序需要实机测试。

# 凋零风暴 1.64.19-preview（2026-12-28）

基于 GitHub `79f8226f77bc320f07c155f1c72c153ca3dcbede`。开发者 codex。

- 修复腹腔核心战未受攻击就自动刷完三波的缺陷：以现有 100 HP 核心的 25 HP 阈值触发逐次战斗波次，正在战斗时阻止继续伤害。第二波在召唤共生体后等待其死亡再开放攻击；第三波仍使用既有小怪战斗机制，尚无独立头部击破条件。
- 核心生命继续由实体保存；战斗波次、生成成功次数、计时、共生体死亡和开放攻击状态新增独立存档检查点。正常关服补写，接管时恢复。仅成功召唤才推进生成计数。
- 为新核心、其显示载体、波次小怪和腹腔共生体增加父本体 UUID 标记；已加载竞技场先查找保存核心再生成，避免同一固定竞技场重复堆叠；旧核心仅在无歧义时迁移。核心死亡后按归属清理，同步记录本体已击败标记。
- 保存洞口倒计时及开启状态，禁止创造/旁观玩家被吞入。保留固定竞技场、现有资源和命令方块工具判定。
- 机制参考公开 Wiki [Wither Storm](https://crackerswitherstormmod.wiki.gg/wiki/Wither_Storm)、[Bowels](https://crackerswitherstormmod.wiki.gg/wiki/Bowels_%28Dimension%29)，未复制原作者代码或增加外部素材。仍缺专用命令方块实体、核心升降、触手/头部战、独立随机竞技场及弩射末影珍珠的入口交互；旧存档缺失阶段历史无法精确恢复，共生体与本体分别卸载的情况还需实机确认。

## 实际验证

- 官方 WASM 最终构建成功（14.18 秒，30 条模组警告）；21 项纯逻辑测试通过。
- 官方 HMOD 检查 `ok: true`，Node WASM 格式、上一版 horizon 前缀导出与 env memory 导入检查通过。
- 915 个资源与上一版字节一致；ZIP CRC、清单 SHA-512、ID/API/配置校验通过。
- HMOD SHA-256：`720803a8cdee9bdac4ab058381554469a79852016c9df6aaf416ac5d0ff21eda`。
- 真实 NCLR/iOS 游戏未运行；未宣称完整移植或实机通过。

# 凋零风暴 1.64.18-preview（2026-12-28）

基于 GitHub `3de7f76e461725b50038389fd586caf920d5ac95`。开发者 codex。

- 保存共生体现有攻击、召唤、易伤状态及相关计数器；生成、阶段或施法切换时及每秒写入持久标签，正常关服补写，接管时恢复无敌状态。
- 修复六次有效法术后阶段切换的边界错误，以及直接易伤时被同一 tick 无敌刷新覆盖的问题。追踪玩家需同维度、45 格内且不是创造/旁观；失去有效目标时不累计施法次数。近身范围技能过滤非生存目标并按三维距离判断。
- 召唤小怪按共生体 UUID 独立计数和清理；新共生体通过本体 UUID 关联，加载旧标签时尽可能迁移。在线多个维度中的注册实体可以接管，正常关服清理运行时状态。
- 存档限制：旧版没有阶段检查点时不能恢复历史阶段；旧无归属小怪保留，避免误杀；旧父级数字 ID 与跨卸载召唤冷却仍需完善。现有十个技能效果、动画和战斗 AI 未进行完全重做，本轮是已有系统修复。

## 实际验证

- 官方 WASM 构建成功（15.01 秒，30 条模组警告）；20 项纯逻辑测试通过。
- 官方 HMOD 检查 `ok: true`，Node WASM 格式、上一版 horizon 前缀导出及 env memory 导入检查通过。
- 915 个资源字节完全一致，ID/API/配置不变。ZIP CRC 与清单哈希一致。
- HMOD SHA-256：`952ea263d4f879c26d6d2074678bd20219a10ee17557b0687decc7457a96ccc8`。
- 真实 NCLR/iOS 游戏未运行；实际宿主 API 调用、存档恢复、多实体战斗与性能待测试。

# 凋零风暴 1.64.17-preview（2026-12-28）

基于 GitHub `29da5a683afbd27f01e2933b19b7f6095b90ee67`。开发者 codex。

- 重写感染时钟：每位在线玩家每秒一次、每个已加载生物每 5 秒一次，按水平范围判断暴露并去重多个风暴。保留原有 600 秒玩家暴露、720 秒潜伏和 360 秒生命衰减节拍，普通生物采用 420 秒暴露。潜伏和已生效感染不因远离风暴立即消失。
- 感染状态保存至玩家 PlayerPersisted 专用键或生物专用标签；兼容旧 ws_infected / ws_mx 标签。普通伤害之外的机制逐步削减最大生命，玩家死亡时重置损失、保留感染。特殊免疫生物和创造/旁观免疫。
- 金苹果煲扣除实际物品并返回碗（单份直接替换，堆叠余量尝试给予）；恢复基础生命属性、清理感染和给予短暂免疫，保存失败时尝试回滚物品。击败最后一个已跟踪的本体时清理已加载目标。
- 支持的感染生物死亡后召唤带独立标签的对应 vanilla 模板个体，额外实现近距离追逐和攻击；患病个体不会重复转化。死亡掉落污浊粉保留在已转化个体。治疗后解除标记与追击。此为利用现有模板的功能实现，不是完整专用模型、专有 AI 或 NBT 原样转化。
- 参考公开 Wiki [Wither Sickness](https://crackerswitherstormmod.wiki.gg/wiki/Wither_Sickness) 与 [Golden Apple Stew](https://crackerswitherstormmod.wiki.gg/wiki/Golden_Apple_Stew)；未复制原作者代码或新增外部资源。未实现原版六次牵引触发、完整紫色覆盖、独立生物模型/特殊能力、离线目标的死亡清理、精确饮食使用动画及跨模组属性兼容。温和的免疫窗口和孵化参数是本轮适配参数。

## 实际验证

- Rust 1.99.1，准备好的 NCLR SDK 本地源码路径，官方 WASM 构建成功（最终增量 12.27 秒，30 条模组警告）。
- 18 项纯逻辑测试全部通过；官方 HMOD 检查 `ok: true`，Node WASM 格式与 ABI 验证通过。
- 915 个资源与上一版字节完全一致，ID/API/配置不变。ZIP CRC 与清单哈希一致。
- HMOD SHA-256：`a8e78b0c3753c03e3059553273eefe3238eabe8e6c79eb9f8a5412181c3c3f5a`。
- 真实 NCLR/iOS 游戏未运行。存档、实体 AI、食物消耗与性能均需实机测试，未宣称完全移植。

---

# 凋零风暴 1.64.16-preview（2026-12-28）

基于 GitHub `d206a4f3c316e7abddfd2de73ccdec41e16d0bb9`（1.64.15-preview）。开发者 codex；保留原有模组 ID、资源和既有存档标签。

## 本轮实现

- 统一服务器侧光束轴向投影与遮挡截断检测。修复本体旧方案仅检测目标附近、未正确判断完整光束长度的问题。目标必须在光束正向、遮挡点之前、渐宽范围内；创造及旁观玩家不参与该牵引和咬合。
- 分体新增真实玩家、生物及普通掉落物牵引，近头咬合；模组关键物品、炸弹、风暴实体及核心受到过滤。不将分体吞噬计入本体进化。分体沿光束每秒最多移除一个可吞噬方块，使用既有方块展示系统独立追踪飞向对应头部；限制查询结果处理数量与总展示上限。
- 分体光束视觉终点随服务器截断点同步，沿用客户端已有紫色光束渲染和数据包格式，以剩余标志位区分分体。不活跃、跨维度或父实体不存在时同步熄灭，清除仍可追踪的所属展示实体。
- 父实体核心生命依次降至 75、50、25 时，分体进入交错的 2、3、4 秒失稳窗口（周期 10 秒），窗口内关闭牵引/射击并向射线检测的地表下降，结束后恢复跟随。
- 新增光束轴向与遮挡、核心失稳窗口、拉力边界三项纯逻辑测试；保留前版测试。

## 参考与限制

参考公开玩法说明 [Wither Storm Segment](https://crackerswitherstormmod.wiki.gg/wiki/Wither_Storm_Segment)、[Block Cluster](https://crackerswitherstormmod.wiki.gg/wiki/Block_Cluster)。只参考公开行为、使用现有 Rust 代码与资源，未复制原版 Java 实现。失稳周期、光束长度和每秒方块预算是本轮 NCLR 适配参数，不宣称与 Java 原版完全一致；尚未实现完整球状独立方块簇、落地还原已吞噬方块、专用分体模型和跨维度跟随。主风暴客户端光束长度未同步逐头遮挡点（本轮仅修正本体服务端判定）。真实 NCLR/iOS 游戏未运行，性能、碰撞、伤害和同步均待实机验证。

## 实际验证

- Rust 1.99.1，已恢复同版本工具链，使用准备好的 NCLR SDK 源码（NCLR `3134fb7c5f18e4008fb592948c0c653c190ec571` / Horizon `2da1c007d805b4090fc10812762944a3d1a59667`）。官方 `cargo horizon-mod build --wasm` 成功，4m10s，30 条模组编译警告，无编译错误。
- 15 项纯逻辑测试通过，Node WASM 格式、ABI 导出、共享内存检查通过，官方包检查 `ok: true`（未签名）。
- 新增可重复使用的 `tools/verify_hmod.py`，验证 ZIP CRC、资源哈希、版本、模组 ID/API、内存配置及 WASM 哈希。正向旧包对照与错误版本、篡改哈希反向验证均通过。
- 915 个原有资源字节完全一致；模组 ID、API 和配置保留。
- HMOD SHA-256：`7185e577388595f0b47d22b286faf417d8c6ee7d9c5a31dd39e53bab5dd4f113`；WASM SHA-512：`5d105487bde57108b10296c5c215d4420de1501a5700a41537f95cf97d82a15c360b4043695e8922896ac2b9f2356df9cec7dad4a1bb0ebd08c518ec6d1b90d5`。
- 实机测试未执行；请参见 docs 内测试清单和实际验证记录。

---

# 凋零风暴 1.64.15-preview（2026-12-28）

基于 GitHub `c6e6c4ba6b92bb9c23ae55aee8b70dd77d4f3e56`（1.64.14-preview）。开发者：codex。保留模组 ID、API 和原有资源，不另行引入外部模型、音频或 Java 源码。

## 本轮实现

- Phase 6（内部阶段 ≥13 且已苏醒）生成左右两个具有各自实体 ID 的分体；以父实体持久 UUID 与左右角色识别、认领和去重，父实体生成标记避免区块切换重复生成。分体复用现有实体注册及阶段 8 渲染资源，不进入本体状态表，不参与本体进化及核心生成。
- 分体沿父实体朝向的左右偏移追随；距离过远时尝试追赶传送，只尝试进入已加载区块。父实体不活跃或不在同一维度时停止追随及攻击。各自瞄准附近生存玩家、发射凋零头颅。普通伤害免疫（1024 生命、6 护甲），管理员击杀后在父实体加载时允许补生；本体死亡时清除已加载的所属分体。主风暴不再吞噬或感染风暴实体。
- 最终炸弹新增物品栏引信：首次检测生存物品栏中的炸弹时初始化 12000 tick，并将剩余 tick 写进物品的 custom_data，保留已有字段。剩 600 tick 时先召唤引燃显示实体，再扣除物品；失败则不扣除或尝试回滚。引燃后复用上一版炸弹系统。旧堆叠物品每次只推出一枚，余量重新计时；创造与旁观者豁免。
- 新增 4 项纯逻辑测试，覆盖引信倒计时、角色/父实体身份、分体出生偏移、追随边界与远距离追赶。

## 公开参考及移植边界

官方公开 Wiki：[Wither Storm Segment](https://crackerswitherstormmod.wiki.gg/wiki/Wither_Storm_Segment)、[Formidibomb](https://crackerswitherstormmod.wiki.gg/wiki/Formidibomb)。参考玩法规则，不复制原作者代码，未取得新的视频实机验证。本轮采用现有资源和 NCLR 已核实的实体、物品组件接口实现；位置、攻击间隔属于适配参数。仍缺少分体专用镜像模型、完整牵引攻击与父实体伤害联动、跨维度跟随和卸载分体的持久清除。分体复用了凋灵模板，默认掉落和 Boss 条效果尚未实机验证。炸弹计时由物品栏首次检测而非合成回调启动；容器、离线及放置方块状态的引信未实现，未声称完全原版一致。

## 实际验证

- Rust 1.99.1，NCLR SDK 本地构建（NCLR `3134fb7c5f18e4008fb592948c0c653c190ec571` / Horizon `2da1c007d805b4090fc10812762944a3d1a59667`）；官方 `cargo horizon-mod build --wasm` 成功，耗时 4m46s，30 条模组警告。首次尝试直接下载固定 SDK 因 TLS 证书失败，改用上游本地源码路径构建；仓库 Cargo 配置仍保持原有 SDK 依赖。
- 12 项纯逻辑测试全部通过，无失败。Node WASM 校验、ABI 导出及共享内存检查通过。官方包检查 `ok: true`（包本身未签名）。
- 915 个现有资源与上一版本字节完全相同，模组 ID、API、side、capabilities、内存配置不变；ZIP CRC、清单 SHA-512 与实际 WASM 匹配。
- HMOD SHA-256：`54b032a1c3a8ed83f70e13d050427615eb30eef56d3b23a26e71344d57201fa4`；WASM SHA-512：`1499833fb10e8a08ce361053f1eeadfacf56dacd7a6e717209ee88948b47cef35d425b65258bc4785079b354af92702e8049e996fcbb0956461b505910c9418e`。
- NCLR/iOS 实机未运行。测试步骤和完整验证记录在 docs/ 中，不应将纯逻辑/包验证视为实机功能通过。

---

# 凋零风暴 1.64.14-preview（2026-12-28）

基于 GitHub `a92e262fa2c7cdc1e3d537c7ab76e171748614bd`（1.64.13-preview）。保留现有模组 ID、API 0.2、915 个原有资源。只修改 Rust、版本清单及记录，不新增外部游戏资产。

## 本轮实现

- 点火请求按维度和坐标去重；只有仍属于对应炸弹的方块才能转化为引燃实体。引燃实体使用已支持的 `minecraft:block_display` 和现有方块模型，不把旧方块直接当作爆炸目标；召唤失败时保留方块。
- 最终炸弹引信 600 tick（20 TPS 下 30 秒），超级 TNT 引信 80 tick（4 秒，移植参数）；引燃后发声、粒子，附近 48 格玩家收到倒计时提示，最终炸弹脉冲间隔缩短。引信实体带模组专属标签，每 20 tick 和正常停止时写入剩余时间，重新加载时按标签认领；未加载时暂停。实体被成功移除后执行一次爆炸，避免重复触发。支持加载区块内的简化垂直下落，不等同于完整原版物理。
- 阶段 12（phase 5.5 对应内部模型）必须通过最终炸弹触发拆解，不再直接吞噬越过。仅该阶段且不处于死亡/恢复流程的风暴能进入拆解阶段，本体成熟阶段不会被再次强制重置；普通爆炸保留原有地形/伤害机制。
- 拆解阶段清除飞行速度，以地形射线确定地表后下降；玩家接近恢复条件要求落地。恢复时清理旧吞噬进度，播放现有音效并重新同步，避免跨阶段溢出。阶段标签先写新、再删除旧；旧存档中有恢复计数时按拆解阶段认领。
- 4 项新增纯逻辑测试：引信时长、检查点与脉冲加速、拆解落地边界、阶段门槛；总计 8 项通过。

## 依据与边界

官方公开 Wiki：https://crackerswitherstormmod.wiki.gg/wiki/Formidibomb 及 https://crackerswitherstormmod.wiki.gg/wiki/Wither_Storm 。只参考公开玩法说明，未取用原作者 Java 源码。原版物品合成后的长倒计时、物品栏自动掉落、完整物理和镜头/材质动画、三个独立分裂实体、暴露命令方块局部碰撞体仍待开发。30 分钟恢复时长与 128 格触发范围延续上一版移植参数，不能宣称与每个 Java 版精确一致。

## 实际验证

- Rust 1.99.1，使用已准备的 NCLR 上游 SDK（`3134fb7c5f18e4008fb592948c0c653c190ec571` / Horizon `2da1c007d805b4090fc10812762944a3d1a59667`）官方工具 `cargo horizon-mod build --wasm` 成功；最终增量编译 15.76s，仍有 30 条模组编译警告。
- `rustc --edition 2024 --test src/logic.rs`：8 passed / 0 failed。Node `WebAssembly.validate` 及 ABI 导出、共享内存通过。官方 `cargo horizon-mod check ... --json`：`ok: true`。
- 915 个资源相对 1.64.13-preview 字节完全一致；ZIP CRC、清单与实际 WASM SHA-512 一致。
- HMOD SHA-256 `ac4244513de687e9182b2f9cf55c453ea10701ede2c27634001e809a1bbef096`；WASM SHA-512 `8b8b74c653ba47724a66c04a1b498fc571b2c0ff58dc663e382a9ae2507bd0459e535223ac5cf77a2b8e48774a7cfd82e3adbd5421dc2b64555f2e4bd5e60d37`。
- 真实 iOS 游戏未运行；引燃显示实体是否持久化、点火事件在各设备上的触发、展示重载、音效、落地与真实游戏中的阶段恢复尚需实机验证。不要在唯一存档中直接测试。

---

# 凋零风暴 1.64.13-preview 移植记录

## 范围

基于用户上传的 1.64.12-preview，而不是从头重做。模组 ID `wither_storm`、API 声明 `0.2`、资源、模型、音频和已有物品/实体/配方 ID 保留。原文件未修改。原文件 SHA-256：`e01423e12d9e65ba9d39a2aef23987767927cc22478892a8fd9e33bdacb660e4`。

## 实际代码改动

- 清除无条件拦截原版 block_display 的行为；清理只作用于本模组标签标识的展示实体。
- 吞噬任务按风暴实体分隔并跟踪维度，清除无效攻击目标；保存事件和退出前刷新阶段标签，避免先移除旧标签造成状态丢失。
- 用已存健康值估算初始充能进度，避免重新进入存档将启动阶段完全重置。
- 腹腔入口/返回点按玩家存储，原有其他玩家存储保留；玩家不在场时暂停新增波次，修正一处重复持有互斥锁的风险；超时清理不依赖风暴仍然存活，命令只让执行者退出。
- 最终炸弹按维度与方块有效性确认，作用距离上限 128 格（当前移植的参数，非宣称原版精确值）；完成阶段 12 后进入拆解阶段 13，再转入阶段 14；新增约 30 分钟恢复计数和近距离条件，恢复计数写入标签。
- 客户端同步超时清理和断线清理，避免残留缓存。
- 增加 `src/logic.rs` 独立逻辑测试。

## 参考资料和版本

- 用户 GitHub NCLR fork：`youdaow/NCLR` @ `b94411c937f778ad8b813295c17f918620868684`（旧版 SDK pin 69ab572；原模组构建失败，不能声称兼容）。
- NCLR 官方上游 @ `3134fb7c5f18e4008fb592948c0c653c190ec571`，Horizon pin `2da1c007d805b4090fc10812762944a3d1a59667`；按启动器脚本顺序应用引擎补丁。
- Cracker's Wither Storm Mod 官方公开仓库及 Wiki，包括 Formidibomb、Wither Storm's Bowels 等说明；游戏视频仅参考公开章节/描述，不等于逐帧观看或运行原 Java Mod。
- Java 官方实现不是公开源码，本轮无合法可取得的完整 Java 源码；没有声称逐函数比对原作者实现。未取用新的第三方模型、音频、游戏代码。

## 仍然存在的差距

- 最终炸弹尚无完整点火倒计时/爆炸演出，拆解阶段没有真实三个独立风暴实体及完整行为；参数为当前移植实现设定。
- 腹腔仍共享现有维度，核心实体与波次的跨重启恢复待实际验证；自动阶段增长、视觉/AI 的剩余差距尚未全部补齐。
- 本轮不能证明既有存档在真实游戏中完全兼容；修改保留 ID 与旧标签并添加新标签，建议使用存档副本验证。
- 未在 NCLR iOS 实际启动或实机跑完整流程，不能承诺通过游戏测试。

## 已执行的单元测试

`rustc --edition 2024 --test src/logic.rs`：4 项全部通过（启动进度恢复、距离边界、拆解恢复条件、客户端同步超时）。仅覆盖纯逻辑，不等同于集成测试。

资源静态验证：原始 ZIP CRC 正常；915 个原有资源/数据/图标文件逐字节无变动；629 个 JSON 文件全部可解析。Rust 源文件总计 10508 行（旧版 10293 行），本轮只改动 `src/lib.rs` 与新增 `src/logic.rs`，其他 Rust 模型/结构数据原样保留。

## 正式构建与验证（已实际执行）

- 官方工具 `cargo horizon-mod build --wasm`：退出码 0，生成新 WASM 和 hmod；构建耗时 7m 57s（不包括最终打包）。普通 Cargo 构建的链接失败源于共享 `horizon_group_state` 未定义，使用官方工具成功解决；不是改名或放宽检查。
- `cargo horizon-mod check ... --json`：退出码 0，`ok: true`；未签名，未声明特定 game 版本。
- Node.js `WebAssembly.validate`：通过；4 个要求的 ABI 导出和 env 共享内存导入存在；2316 项导入，13643 项导出。未在游戏宿主中实例化。
- 新包 16154750 字节，WASM 19352865 字节；ZIP CRC 正常，清单 SHA-512 与实际新 WASM 完全匹配。
- 新 HMOD SHA-256：`56bf3e390766db3c7adc6c0669387381d775839326bb6a056615e1dec8b60c35`。
- 新 WASM SHA-512：`b0ee344d8ab5ae4b9a0bf2141a703838c134f4aad9c6ad3ae0f019bc149b5e89c2506ca678b8de435b9e770cfd3b6bc1a7820d4232973b26d9841c4f4223693b`。
- 编译产生 30 条模组警告（未使用代码等），未将警告处理声称为通过；完整日志在源码 ZIP 的 validation/ 内。

## 建议实机验证顺序（未执行）

1. 使用对应上游版本 NCLR，备份原 hmod 和世界；停用旧版，导入新版，不要同时加载相同 ID。
2. 新建测试世界确认启动、召唤、渲染、原版展示实体及阶段增长；再用旧存档副本测试恢复。
3. 最终炸弹在目标维度和其他维度分别测试；验证拆解/恢复、退出重启后的标签。
4. 两个风暴同时活动，测试吞噬任务互不干扰；腹腔进入、退出、断线与重启后返回位置。
5. 获取 NCLR 游戏日志、设备版本、启动器 commit/构建版本，继续修复实机问题。
