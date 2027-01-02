//! 凋零风暴（wither_storm）v1.62.0-preview：v1.56 完整玩法 + 启动卡死专项修复 + 原版光束吸方块 + 自定义实体 ID。
//!
//! 几何数据由 `tools/extract_cwsm_models.py` 从 CWSM 4.2.1 反编译模型源码逐盒提取：
//! 阶段 0-3 使用原版 Hunchback 等 mass 模型；阶段 4-7 以及拆解/撕裂状态使用原版
//! LowRes mass 模型（含 10× mass 缩放与 3× 三巨头），贴图均为原模组 PNG 运行时 sprite。
//! 服务端按时间自动推进 18 个子阶段，定期清除风暴周围方块，维护 Boss 血条并同步阶段。
//! v1.60：模型按需烘焙/注册（失败退避、独立缓存）、远端渲染 LOD、小屋分 tick 队列、
//! 未加载区块保护、无风暴实体时跳过重负载逻辑、分阶段诊断（/witherstorm diag 可见）。

mod logic;
mod ambience;
mod cave_audio;
mod beacon_visual;
mod beacon_sound;
mod phasometer;
mod amulet;
mod chase;
mod sickened;
mod server_config;
mod sickened_eggs;
mod cluster_audio;
mod falling_cluster;
mod victory_store;
mod village_hero;
mod emergency;
mod tractor_sickness;
mod beacon_ritual;
mod symbiont_reward;
mod symbiont_friendly;
mod symbiont_arena;
mod models;
mod structures;
mod symbiont_model;
mod tentacles;

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, OnceLock};

use mod_api::prelude::*;
use mod_api::*;
use mod_api::{ModelPart, ModelPolygon, ModelVertex, PartPose};
use structures::*;
use tentacles::*;
use symbiont_model::SYMBIONT;
use models::{Box as MBox, Model, Part, HEAD, DISMANTLED, STAGE1, STAGE1_1, STAGE1_2, STAGE2,
    STAGE2_1, STAGE3, STAGE3_1, STAGE3_2, STAGE4, STAGE4_5, STAGE5, STAGE5_5, STAGE6,
    STAGE6_5, STAGE7, TORN};

const SYNC_CHANNEL: &str = "wither_storm:sync";
const CLUSTER_SHAPE_CHANNEL: &str = "wither_storm:cluster_shape_v1";
const FLIGHT_CLUSTER_TYPE: &str = "wither_storm:flight_cluster";
const SICKNESS_CHANNEL: &str = "wither_storm:sickness";
const SICKNESS_SPRITE: &str = "wither_storm:gui/wither_sickness";
const BODY_SPRITE: &str = "wither_storm:block/wither_storm_body";
const EMISSIVE_SPRITE: &str = "wither_storm:block/wither_storm_emissive";
const INVUL_SPRITE: &str = "wither_storm:block/wither_storm_invulnerable";
const DEBRIS_RING_SPRITE: &str = "wither_storm:block/wither_storm_debris_ring";
const RING_PIPELINE_ID:&str="wither_storm:debris_ring_translucent";
static RING_PIPELINE:Mutex<Option<RenderPipelineRef>>=Mutex::new(None);
fn resolve_ring_pipeline(host:&dyn ClientHost){
    *lock(&RING_PIPELINE)=Identifier::parse(RING_PIPELINE_ID).ok().and_then(|id|host.render_assets().render_pipeline(&id).ok());
}
const BEAM_SPRITE: &str = "wither_storm:block/wither_storm_beam";
const SYMBIONT_SPRITE: &str = "wither_storm:entity/withered_symbiont";
const SYMBIONT_EMISSIVE_SPRITE: &str = "wither_storm:entity/withered_symbiont_emissive";
const SYMBIONT_TEX: f32 = 96.0;
const TEX: f32 = 160.0;
const STAGE_COUNT: u8 = 17;
const EVOLVE_TICKS: u64 = 80;
const MAX_STORMS: usize = 2;
const MAX_FRAGMENTS: usize = MAX_STORMS * 2;
const FRAGMENT_MARK: &str = "ws_fragment";
const FRAGMENT_GROUP_PREFIX: &str = "ws_fragment_group_";
const FRAGMENT_ROLE_PREFIX: &str = "ws_fragment_role_";
const FRAGMENT_STAGE: u8 = 8;
const FRAGMENT_HEALTH: f32 = 1024.0;
const FRAGMENT_BEAM_LEN: f64 = 63.0;
const FRAGMENT_SYNC: u8 = 128;
static FRAGMENTS: LazyLock<Mutex<HashMap<u32, logic::FragmentIdentity>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
// 原版 phase 阈值 [0:100,1:400,2:1200,3:18800,4:195000,5:351400,6:580800,7:2125000]，
// 原版 17 个视觉模型（phase0..phase7 及各自子阶段，没有额外的 1,000,000 自造阶段）：
// phase0:0..100；phase1:100/150/250；phase2:400/800；phase3:1200/2350/3500；
// phase4:18800/106900；phase5:195000/273200；phase6:351400/466100；
// phase7:580800..2125000 保持 evolvedDevourer，达到 2125000 进入 torn。
static STAGE_REQ: [u64; 17] = [
    0, 100, 150, 250, 400, 800, 1200, 2350, 3500, 18800,
    106900, 195000, 273200, 351400, 466100, 580800, 2125000,
];
const FINAL_REQ: u64 = 2125000;
/// 移动端实机节奏：原版阈值（最高 2,125,000）按每块 1:1 计入需要数小时；
/// 保留方块真实删除与簇飞行表现，按阶段折算吞噬进度（每个原版 phase 约 20~60 秒）。
fn consume_scale(phase: u8) -> u64 {
    match phase { 0..=2 => 25, 3 => 100, 4..=6 => 300, _ => 1000 }
}
/// 原版 invulnerabilityTime 默认 50 秒：召唤后静止无敌、缓慢回血/进度填充，结束后爆炸苏醒。
const STARTUP_TICKS: u64 = 1000;

const BASE_HEALTH: f32 = 400.0;
const LATE_HEALTH: f32 = 1024.0;

fn max_health_for(stage: u8) -> f32 {
    if stage >= 9 { LATE_HEALTH } else { BASE_HEALTH }
}

fn armor_for(stage: u8) -> f64 {
    // 原版 createAttributes 基础护甲 8；setPhase phase>3 时追加 (phase+1)*2 护甲。
    let phase = STAGE_PHASE[stage.min(16) as usize];
    if phase > 3 { 8.0 + ((phase + 1) * 2) as f64 } else { 8.0 }
}

static SYNC_TOKEN: Mutex<Option<ToClient<String>>> = Mutex::new(None);
static CLUSTER_SHAPE_TOKEN: Mutex<Option<ToClient<String>>> = Mutex::new(None);
static CLUSTER_SHAPE_WIRES: LazyLock<Mutex<HashMap<u32,std::sync::Arc<String>>>> = LazyLock::new(||Mutex::new(HashMap::new()));
struct ClientClusterShape {palette:Vec<(BlockKey,Vec<(String,String)>)>,voxels:Vec<([i16;3],u16)>,signature:u64}
static CLIENT_CLUSTER_SHAPES: LazyLock<Mutex<HashMap<u32,(std::sync::Arc<ClientClusterShape>,u64)>>> = LazyLock::new(||Mutex::new(HashMap::new()));

static SICKNESS_TOKEN: Mutex<Option<ToClient<String>>> = Mutex::new(None);
static CLIENT_SICKNESS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
const SICKNESS_SAVE_KEY: &str = "wither_storm_sickness_v1";
const SICKNESS_TAG: &str = "ws_sickness_v1_";
const SICKENED_TAG: &str = "ws_sickened";
/// 客户端镜头震动：剩余 tick、总时长与强度。
static SHAKE_CLIENT: Mutex<(u8, u8, f32)> = Mutex::new((0, 0, 0.0));
static WITHER_SICKNESS_PNG: &[u8] = include_bytes!("../assets/wither_storm/textures/gui/wither_sickness.png");
#[derive(Clone, Copy, Debug)]
struct ClientHead {
    target: [f32; 3],
    yaw: f32,
    pitch: f32,
    cutoff: Option<f32>,
}
#[derive(Clone, Copy, Default)]
struct ClientStorm {
    stage: u8,
    yaw: f32,
    pitch: f32,
    /// 受击闪红剩余 tick。
    hurt: u8,
    /// 位 0：成形无敌（出生前 100 tick）；位 1：拆解/撕裂死亡过场；
    /// 位 2：咆哮张嘴；位 3：咬合；位 4：下颚断裂；位 5：正在吞噬方块；位 6：进化过场。
    flags: u8,
    /// 头部受伤位掩码：bit0 主头、bit1 左头、bit2 右头（受伤期间该头光束熄灭）。
    injured: u8,
    /// 屏幕震动剩余 tick（原版 ShakeScreenMessage）。
    shake: u8,
    /// 服务端同步的主目标坐标（用于客户端按同一条射线绘制紫色牵引光束）。
    target: Option<[f32; 3]>,
    heads: Option<[Option<ClientHead>;3]>,
    /// H2: independent mouth masks in canonical main/left/right slot order.
    mouth_masks: Option<(u8,u8)>,
    head_flash: [u8;3],
    collapse_tick: u64,
    last_sync: u64,
}
static CLIENT_STORMS: LazyLock<Mutex<HashMap<u32, ClientStorm>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
struct StormAnim {
    last_tick: f32,
    heads: [HeadAnim; 3],
    init: bool,
}
static STORM_ANIM: LazyLock<Mutex<HashMap<u32, StormAnim>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static PARTICLE_KEYS: Mutex<Option<[ParticleKey; 4]>> = Mutex::new(None);
static SMASH_FLAME: Mutex<Option<ParticleKey>> = Mutex::new(None);
static BOMB_FX_KEYS: Mutex<Option<[ParticleKey; 3]>> = Mutex::new(None);
/// 当前这一帧风暴模型使用的整体染色（受击闪红 / 成形紫光 / 崩解灼闪）。
static DRAW_TINT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0xFFFFFF);
static CORE_KEY: Mutex<Option<ItemKey>> = Mutex::new(None);
static TICK_COUNTER: LazyLock<Mutex<u64>> = LazyLock::new(|| Mutex::new(0));
static ADOPT_PLAYER_SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// 每 tick 缓存的在线玩家主手物品 id，用于命令方块核心的 tool tag 判定。
static HELD_ITEMS: LazyLock<Mutex<HashMap<u32, String>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
// UUIDs, not recyclable entity IDs; one read of the real native inventory per player.
static AMULET_PLAYERS: LazyLock<Mutex<std::collections::HashSet<u128>>> = LazyLock::new(|| Mutex::new(std::collections::HashSet::new()));
static BODY_PNG: &[u8] = include_bytes!("../assets/wither_storm/textures/entity/body.png");
static EMISSIVE_PNG: &[u8] = include_bytes!("../assets/wither_storm/textures/entity/emissive_decal.png");
static INVUL_PNG: &[u8] = include_bytes!("../assets/wither_storm/textures/entity/invulnerable.png");
static DEBRIS_RING_PNG: &[u8] = include_bytes!("../assets/wither_storm/textures/entity/debris_ring.png");
static BEAM_PNG: &[u8] = include_bytes!("../assets/wither_storm/textures/entity/beam.png");
static SYMBIONT_PNG: &[u8] = include_bytes!("../assets/wither_storm/textures/entity/withered_symbiont.png");
static SYMBIONT_EMISSIVE_PNG: &[u8] = include_bytes!("../assets/wither_storm/textures/entity/withered_symbiont_emissive.png");
static DRAW_SPRITE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

static STAGE_PHASE: [u8; 17] = [0, 1, 1, 1, 2, 2, 3, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7];
static STAGE_NAME: [&str; 17] = [
    "命令方块", "驼背初生", "驼背成长 I", "驼背成长 II", "成长驼背 I", "成长驼背 II",
    "孕育驼背", "孕育驼背 I", "孕育驼背 II", "毁灭者", "中间进化毁灭者", "进化毁灭者",
    "中间吞噬者", "拆解", "中间进化吞噬者", "进化吞噬者", "撕裂的进化吞噬者",
];

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// 渲染 LOD：0=近距全细节，1=中距跳极小盒，2=远距跳小盒；近距始终保留原版全部立方体。
static DRAW_LOD: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

#[derive(Default)]
struct Diag {
    reg_start: u64,
    reg_end: u64,
    first_client_tick: Option<u64>,
    first_server_tick: Option<u64>,
    bake_first_start: Option<u64>,
    bake_last_end: Option<u64>,
    bake_count: u32,
    keep_first_start: Option<u64>,
    keep_last_end: Option<u64>,
    keep_ok: u32,
    keep_fail: u32,
    hut_start_tick: Option<u64>,
    hut_end_tick: Option<u64>,
    hut_blocks: u32,
    diag_broadcast: bool,
}
static DIAG: LazyLock<Mutex<Diag>> = LazyLock::new(|| Mutex::new(Diag::default()));

fn record_diag_bake(started: u64, ended: u64) {
    let mut d = lock(&DIAG);
    if d.bake_first_start.is_none() { d.bake_first_start = Some(started); }
    d.bake_last_end = Some(ended);
    d.bake_count = d.bake_count.saturating_add(1);
}

fn record_diag_keep(_slot: usize, ok: bool, started: u64, ended: u64, _elapsed: u64) {
    let mut d = lock(&DIAG);
    if d.keep_first_start.is_none() { d.keep_first_start = Some(started); }
    d.keep_last_end = Some(ended);
    if ok { d.keep_ok = d.keep_ok.saturating_add(1); } else { d.keep_fail = d.keep_fail.saturating_add(1); }
}

fn diag_summary() -> String {
    let d = lock(&DIAG);
    format!(
        "[ws diag] reg {}->{}t | first_client={:?} first_server={:?} | bake {:?}->{:?} n={} | keep {:?}->{:?} ok={} fail={} | hut {:?}->{:?} blocks={}",
        d.reg_start, d.reg_end, d.first_client_tick, d.first_server_tick,
        d.bake_first_start, d.bake_last_end, d.bake_count,
        d.keep_first_start, d.keep_last_end, d.keep_ok, d.keep_fail,
        d.hut_start_tick, d.hut_end_tick, d.hut_blocks
    )
}

fn lod_skip_small_box(dx: f32, dy: f32, dz: f32) -> bool {
    let lod = DRAW_LOD.load(std::sync::atomic::Ordering::Relaxed);
    if lod == 0 { return false; }
    let vol = (dx * dy * dz).abs();
    (lod == 1 && vol <= 4.0) || (lod >= 2 && vol <= 16.0)
}

// ---------------------------------------------------------------------------
// 几何渲染
// ---------------------------------------------------------------------------

fn draw_tint() -> u32 {
    DRAW_TINT.load(std::sync::atomic::Ordering::Relaxed)
}

fn body_sprite() -> &'static str {
    if DRAW_SPRITE.load(std::sync::atomic::Ordering::Relaxed) == 1 { INVUL_SPRITE } else { BODY_SPRITE }
}

fn uv_rect(tex: [f32; 2], x: f32, y: f32, w: f32, h: f32, scale: [f32; 2], mirror: bool) -> [f32; 4] {
    let sx = scale[0].max(1e-6);
    let sy = scale[1].max(1e-6);
    let u0 = (tex[0] + x) * 16.0 / (TEX * sx);
    let u1 = (tex[0] + x + w) * 16.0 / (TEX * sx);
    let v0 = (tex[1] + y) * 16.0 / (TEX * sy);
    let v1 = (tex[1] + y + h) * 16.0 / (TEX * sy);
    if mirror { [u1, v0, u0, v1] } else { [u0, v0, u1, v1] }
}

/// 与 MC `ModelPart.Cube` 相同的盒面 UV 展开（down, up, north, south, west, east）。
fn draw_box(draw: &mut dyn BlockEntityDrawContext, b: &MBox, sprite: &str, tint: u32) {
    let [dx, dy, dz] = b.size;
    if lod_skip_small_box(dx, dy, dz) { return; }
    let t = b.tex;
    let sc = b.scale;
    let m = b.mirror;
    let down = CubeFace::new(sprite).with_uv(uv_rect(t, dz, 0.0, dx, dz, sc, m));
    let up = CubeFace::new(sprite).with_uv(uv_rect(t, dz + dx, 0.0, dx, dz, sc, m));
    let north = CubeFace::new(sprite).with_uv(uv_rect(t, dz, dz, dx, dy, sc, m));
    let south = CubeFace::new(sprite).with_uv(uv_rect(t, dz + dx + dz, dz, dx, dy, sc, m));
    let west = CubeFace::new(sprite).with_uv(uv_rect(t, 0.0, dz, dz, dy, sc, m));
    let east = CubeFace::new(sprite).with_uv(uv_rect(t, dz + dx, dz, dz, dy, sc, m));
    let from = b.from;
    let to = [from[0] + dx, from[1] + dy, from[2] + dz];
    draw.cube(
        from,
        to,
        [Some(down), Some(up), Some(north), Some(south), Some(west), Some(east)],
        tint,
    );
}

fn draw_box_slice(draw: &mut dyn BlockEntityDrawContext, boxes: &[MBox], sprite: &str, tint: u32) {
    for b in boxes {
        draw_box(draw, b, sprite, tint);
    }
}

fn pose_of(o: [f32; 3], r: [f32; 3]) -> PartPose {
    PartPose::offset_and_rotation(o[0], o[1], o[2], r[0], r[1], r[2])
}

/// 按 MC `ModelPart.Cube` 的烘焙规则把盒体转成四边面（UV 归一化到 0..1，含镜像/texScale）。
fn bake_box_polys(b: &MBox) -> Vec<ModelPolygon> { bake_box_polys_tex(b, TEX) }

fn bake_box_polys_tex(b: &MBox, tex: f32) -> Vec<ModelPolygon> {
    let [w, h, d] = b.size;
    let [mut x0, mut y0, mut z0] = b.from;
    let (mut x1, mut y1, mut z1) = (x0 + w, y0 + h, z0 + d);
    if b.mirror {
        std::mem::swap(&mut x0, &mut x1);
    }
    let corner = [
        [x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0],
        [x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1],
    ];
    let tu = tex * b.scale[0].max(1e-6);
    let tv = tex * b.scale[1].max(1e-6);
    let [u, v] = b.tex;
    let (u1, u2, u3) = (u + d, u + d + w, u + d + w + w);
    let (u4, u5) = (u + d + w + d, u + d + w + d + w);
    let (v1, v2) = (v + d, v + d + h);
    let faces: [([f32; 3], [usize; 4], [f32; 4]); 6] = [
        ([0.0, -1.0, 0.0], [5, 4, 0, 1], [u1, v, u2, v1]),
        ([0.0, 1.0, 0.0], [2, 3, 7, 6], [u2, v1, u3, v]),
        ([-1.0, 0.0, 0.0], [0, 4, 7, 3], [u, v1, u1, v2]),
        ([0.0, 0.0, -1.0], [1, 0, 3, 2], [u1, v1, u2, v2]),
        ([1.0, 0.0, 0.0], [5, 1, 2, 6], [u2, v1, u4, v2]),
        ([0.0, 0.0, 1.0], [4, 5, 6, 7], [u4, v1, u5, v2]),
    ];
    let mut out = Vec::with_capacity(6);
    for (normal, idx, [ua, va, ub, vb]) in faces {
        let uvs = [(ub, va), (ua, va), (ua, vb), (ub, vb)];
        let mut verts: [ModelVertex; 4] = std::array::from_fn(|k| {
            ModelVertex::new(corner[idx[k]], uvs[k].0 / tu, uvs[k].1 / tv)
        });
        let mut n = normal;
        if b.mirror {
            verts.reverse();
            n[0] = -n[0];
        }
        out.push(ModelPolygon::new(verts, n));
    }
    out
}

fn box_polys(boxes: &[MBox]) -> Vec<ModelPolygon> { box_polys_tex(boxes, TEX) }

fn box_polys_tex(boxes: &[MBox], tex: f32) -> Vec<ModelPolygon> {
    let mut out = Vec::new();
    for b in boxes {
        out.extend(bake_box_polys_tex(b, tex));
    }
    out
}

fn poly_part(polys: Vec<ModelPolygon>, pose: PartPose, children: Vec<(String, ModelPart)>) -> ModelPart {
    ModelPart::new(polys, children, pose)
}

fn boxes_part(boxes: &[MBox], pose: PartPose) -> ModelPart {
    poly_part(box_polys(boxes), pose, Vec::new())
}

fn bake_part(model: &Model, idx: usize) -> ModelPart { bake_part_tex(model, idx, TEX) }

fn bake_part_tex(model: &Model, idx: usize, tex: f32) -> ModelPart {
    let p = &model.parts[idx];
    let children = model.parts.iter().enumerate()
        .filter(|(_, c)| c.parent == idx as i16)
        .map(|(ci, _)| (format!("p{ci}"), bake_part_tex(model, ci, tex)))
        .collect();
    poly_part(box_polys_tex(p.boxes, tex), pose_of(p.offset, p.rot), children)
}

fn bake_model(model: &Model) -> ModelPart { bake_model_tex(model, TEX) }

fn bake_model_tex(model: &Model, tex: f32) -> ModelPart {
    let roots = model.parts.iter().enumerate()
        .filter(|(_, p)| p.parent < 0)
        .map(|(i, _)| (format!("root{i}"), bake_part_tex(model, i, tex)))
        .collect();
    poly_part(Vec::new(), PartPose::ZERO, roots)
}

fn bake_base() -> ModelPart {
    let block = boxes_part(&BLOCK_BOX, PartPose::ZERO);
    let ext = poly_part(box_polys(&RIB_EXT_BOXES), pose_of([1.5, 9.5, -3.5], [0.0; 3]), vec![("block".into(), block)]);
    let rib = poly_part(box_polys(&RIBCAGE_BOXES), pose_of([-2.0, 6.9, -0.5], [0.20420352, 0.0, 0.0]), vec![("ribcageExtension".into(), ext)]);
    let shoulders = boxes_part(&SHOULDERS_BOX, PartPose::ZERO);
    let base_rot = 0.20420352f32;
    let tail = boxes_part(&TAIL_BOX, pose_of(
        [-2.0, 6.9 + base_rot.cos() * 10.0, -0.5 + base_rot.sin() * 10.0],
        [0.83252203, 0.0, 0.0],
    ));
    let center = boxes_part(&CENTER_HEAD_BOX, PartPose::ZERO);
    let right = boxes_part(&SIDE_HEAD_BOX, pose_of([-8.0, 4.0, 0.0], [0.0; 3]));
    let left = boxes_part(&SIDE_HEAD_BOX, pose_of([10.0, 4.0, 0.0], [0.0; 3]));
    poly_part(Vec::new(), PartPose::ZERO, vec![
        ("shoulders".into(), shoulders),
        ("ribcage".into(), rib),
        ("tail".into(), tail),
        ("center_head".into(), center),
        ("right_head".into(), right),
        ("left_head".into(), left),
    ])
}

static BAKED_MODELS: [&Model; 17] = [
    &STAGE1, &STAGE1_1, &STAGE1_2, &STAGE2, &STAGE2_1, &STAGE3, &STAGE3_1, &STAGE3_2,
    &STAGE4, &STAGE4_5, &STAGE5, &STAGE5_5, &STAGE6, &DISMANTLED,
    &STAGE6_5, &STAGE7, &TORN,
];

/// 按子阶段拆分的模型烘焙缓存：未召唤/未用到该阶段时不烘焙，避免启动一次性生成 19 个 ModelPart。
static BAKED_STAGE_LAZY: [OnceLock<ModelPart>; 17] = [const { OnceLock::new() }; 17];
static BAKED_HEAD_LAZY: OnceLock<ModelPart> = OnceLock::new();
static BAKED_BASE_LAZY: OnceLock<ModelPart> = OnceLock::new();

fn baked_stage(i: usize) -> &'static ModelPart {
    let i = i.min(16);
    BAKED_STAGE_LAZY[i].get_or_init(|| {
        let t0 = CLIENT_TICK.load(std::sync::atomic::Ordering::Relaxed);
        let m = bake_model(BAKED_MODELS[i]);
        record_diag_bake(t0, CLIENT_TICK.load(std::sync::atomic::Ordering::Relaxed));
        m
    })
}
fn baked_head() -> &'static ModelPart {
    BAKED_HEAD_LAZY.get_or_init(|| {
        let t0 = CLIENT_TICK.load(std::sync::atomic::Ordering::Relaxed);
        let m = bake_model(&HEAD);
        record_diag_bake(t0, CLIENT_TICK.load(std::sync::atomic::Ordering::Relaxed));
        m
    })
}
fn baked_base() -> &'static ModelPart {
    BAKED_BASE_LAZY.get_or_init(|| {
        let t0 = CLIENT_TICK.load(std::sync::atomic::Ordering::Relaxed);
        let m = bake_base();
        record_diag_bake(t0, CLIENT_TICK.load(std::sync::atomic::Ordering::Relaxed));
        m
    })
}
static BAKED_SYMBIONT_LAZY: OnceLock<ModelPart> = OnceLock::new();
fn baked_symbiont() -> &'static ModelPart {
    BAKED_SYMBIONT_LAZY.get_or_init(|| bake_model_tex(&SYMBIONT, SYMBIONT_TEX))
}
static SYMBIONT_SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SYMBIONT_KEPT: Mutex<Option<KeptModel>> = Mutex::new(None);
static SYMBIONT_KEEP_TRIES: Mutex<(u8, u64)> = Mutex::new((0, 0));
fn ensure_kept_symbiont(host: &mut dyn ClientHost) {
    if lock(&SYMBIONT_KEPT).is_some() { return; }
    let tick = CLIENT_TICK.load(std::sync::atomic::Ordering::Relaxed);
    {
        let st = lock(&SYMBIONT_KEEP_TRIES);
        if st.0 >= 3 || tick < st.1 { return; }
    }
    let Ok(ident) = Identifier::parse("wither_storm:symbiont/main") else { return };
    match host.keep_model(&ident, baked_symbiont()) {
        Ok(k) => { *lock(&SYMBIONT_KEPT) = Some(k); }
        Err(_) => {
            let mut st = lock(&SYMBIONT_KEEP_TRIES);
            st.0 = st.0.saturating_add(1);
            let backoff = (5u64 << st.0.min(5)).min(200);
            st.1 = tick.saturating_add(backoff);
        }
    }
}
fn kept_symbiont() -> Option<KeptModel> { *lock(&SYMBIONT_KEPT) }

const STAGE_CHUNK_FACES: usize = 7000;
const STAGE_MAX_CHUNKS: usize = 5;
const STAGE_KEPT_SLOTS: usize = 17 * STAGE_MAX_CHUNKS;

#[derive(Clone, Copy)]
struct KeptSet {
    /// 17 个阶段，每个阶段最多拆成 5 个 kept_model 分块（单块超过引擎 8192 面上限会被拒绝）。
    models: [Option<KeptModel>; STAGE_KEPT_SLOTS],
    head: Option<KeptModel>,
    base: Option<KeptModel>,
    debris: [Option<KeptModel>; 18],
    rings: [Option<KeptModel>; 6],
    pieces: [Option<KeptModel>; 2],
    tentacles: [Option<KeptModel>; TENTACLE_SHAPE_COUNT],
}
impl KeptSet {
    const fn empty() -> Self {
        Self { models: [None; STAGE_KEPT_SLOTS], head: None, base: None, debris: [None; 18], rings: [None; 6], pieces: [None; 2], tentacles: [None; TENTACLE_SHAPE_COUNT] }
    }
}

struct BakedIdx {
    ribcage: u32,
    rib_ext: u32,
    tail: u32,
    center: u32,
    right: u32,
    left: u32,
    lower_jaw: u32,
    head_root: u32,
}

static BAKED_IDX: OnceLock<BakedIdx> = OnceLock::new();
fn baked_idx() -> &'static BakedIdx {
    BAKED_IDX.get_or_init(|| BakedIdx {
        ribcage: baked_base().part_index("ribcage").unwrap(),
        rib_ext: baked_base().part_index("ribcage/ribcageExtension").unwrap(),
        tail: baked_base().part_index("tail").unwrap(),
        center: baked_base().part_index("center_head").unwrap(),
        right: baked_base().part_index("right_head").unwrap(),
        left: baked_base().part_index("left_head").unwrap(),
        lower_jaw: baked_head().part_index("root2").unwrap(),
        head_root: baked_head().part_index("root0").unwrap_or(0),
    })
}

static KEPT: LazyLock<Mutex<KeptSet>> = LazyLock::new(|| Mutex::new(KeptSet::empty()));
/// 111 个注册槽位：0..84 阶段质量体分块，85 头，86 骨架，87..104 后期碎片云，105..110 烘焙碎片环。
const KEPT_HEAD_SLOT: usize = STAGE_KEPT_SLOTS;
const KEPT_BASE_SLOT: usize = KEPT_HEAD_SLOT + 1;
const KEPT_DEBRIS_SLOT: usize = KEPT_BASE_SLOT + 1;
const KEPT_RING_SLOT: usize = KEPT_DEBRIS_SLOT + 18;
const KEPT_PIECE_SLOT: usize = KEPT_RING_SLOT + 6;
const KEPT_TENTACLE_SLOT: usize = KEPT_PIECE_SLOT + 2;
const TENTACLE_SHAPE_COUNT: usize = 17;
const KEPT_SLOT_COUNT: usize = KEPT_TENTACLE_SLOT + TENTACLE_SHAPE_COUNT;
static KEPT_TRIES: LazyLock<Mutex<[u8; KEPT_SLOT_COUNT]>> = LazyLock::new(|| Mutex::new([0; KEPT_SLOT_COUNT]));
static KEPT_NEXT_RETRY: LazyLock<Mutex<[u64; KEPT_SLOT_COUNT]>> = LazyLock::new(|| Mutex::new([0; KEPT_SLOT_COUNT]));
static CLIENT_TICK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn kept_stage_chunk(i: usize, c: usize) -> Option<KeptModel> {
    lock(&KEPT).models.get(i.min(16) * STAGE_MAX_CHUNKS + c).and_then(|m| *m)
}
fn poly_count_recursive(part: &ModelPart) -> usize {
    part.polygons.len() + part.children().map(|(_, c)| poly_count_recursive(c)).sum::<usize>()
}
static STAGE_CHUNK_COUNTS: [OnceLock<usize>; 17] = [const { OnceLock::new() }; 17];
fn stage_chunk_count(i: usize) -> usize {
    *STAGE_CHUNK_COUNTS[i].get_or_init(|| {
        let total = poly_count_recursive(baked_stage(i));
        ((total + STAGE_CHUNK_FACES - 1) / STAGE_CHUNK_FACES).max(1).min(STAGE_MAX_CHUNKS)
    })
}
/// 超限的后期阶段（STAGE5_5 起，均为单 root0 部件）按面数拆成多个 kept_model 分块。
fn stage_chunk_part(i: usize, c: usize) -> ModelPart {
    let full = baked_stage(i);
    if poly_count_recursive(full) <= STAGE_CHUNK_FACES {
        return full.clone();
    }
    let root = full.get_child("root0").expect("large stage model has root0");
    let pose = root.store_pose();
    let start = c * STAGE_CHUNK_FACES;
    let end = (start + STAGE_CHUNK_FACES).min(root.polygons.len());
    let polys = if start < end { root.polygons[start..end].to_vec() } else { Vec::new() };
    let child = poly_part(polys, pose, Vec::new());
    poly_part(Vec::new(), PartPose::ZERO, vec![("root0".into(), child)])
}

static PIECE_MODELS: [OnceLock<ModelPart>; 2] = [const { OnceLock::new() }; 2];
fn baked_debris_piece(glow: bool) -> &'static ModelPart {
    PIECE_MODELS[glow as usize].get_or_init(|| {
        let uv = if glow { GLOW_UV } else { DEBRIS_UV };
        let mut polys = Vec::new();
        push_cube_polys(&mut polys, [0.0; 3], 16.0, uv);
        poly_part(polys, PartPose::ZERO, Vec::new())
    })
}
fn kept_piece(glow: bool) -> Option<KeptModel> {
    lock(&KEPT).pieces[glow as usize]
}

const TENTACLE_SHAPES: [[f32; 6]; TENTACLE_SHAPE_COUNT] = [
    [18.0,24.0,24.0,24.0,24.0,32.0],
    [23.0,28.0,28.0,28.0,32.0,32.0],
    [12.0,18.0,20.0,23.0,22.0,25.0],
    [12.0,19.0,22.0,24.0,28.0,22.0],
    [12.0,17.0,23.0,22.0,28.0,24.0],
    [12.0,14.0,19.0,20.0,20.0,22.0],
    [12.0,14.0,20.0,21.0,23.0,24.0],
    [12.0,18.0,22.0,23.0,24.0,22.0],
    [18.0,24.0,24.0,28.0,28.0,32.0],
    [18.0,24.0,24.0,24.0,28.0,38.0],
    [18.0,24.0,24.0,28.0,32.0,28.0],
    [18.0,18.0,24.0,24.0,24.0,28.0],
    [18.0,18.0,24.0,28.0,32.0,32.0],
    [18.0,20.0,26.0,28.0,32.0,28.0],
    [18.0,20.0,26.0,28.0,28.0,24.0],
    [16.0,20.0,24.0,28.0,32.0,28.0],
    [20.0,20.0,24.0,24.0,28.0,32.0],
];
fn tentacle_shape_index(len: [f32; 6]) -> Option<usize> {
    TENTACLE_SHAPES.iter().position(|l| *l == len)
}
static TENTACLE_MODELS: [OnceLock<ModelPart>; TENTACLE_SHAPE_COUNT] = [const { OnceLock::new() }; TENTACLE_SHAPE_COUNT];
fn tentacle_box_spec(idx: usize, l: f32) -> (f32, [f32; 2]) {
    match idx {
        0 => (6.0, [36.0 + (24.0 - l), 14.0 + (24.0 - l)]),
        1 => (5.0, [76.0 + (32.0 - l), 32.0 + (32.0 - l)]),
        2 => (4.0, [76.0 + (32.0 - l), 33.0 + (32.0 - l)]),
        3 => (3.0, [77.0 + (32.0 - l), 34.0 + (32.0 - l)]),
        4 => (2.0, [76.0 + (34.0 - l), 36.0 + (34.0 - l)]),
        _ => (1.0, [77.0 + (34.0 - l), 38.0 + (34.0 - l)]),
    }
}
/// 把 6 节触手按嵌套骨架烘焙成单棵 kept_model：每节盒子固定，运行时只传 6 个 PartOverride 姿态。
fn baked_tentacle_shape(si: usize) -> &'static ModelPart {
    TENTACLE_MODELS[si].get_or_init(|| {
        let len = TENTACLE_SHAPES[si];
        let mut child: Option<ModelPart> = None;
        for idx in (0..6).rev() {
            let (half, tex) = tentacle_box_spec(idx, len[idx]);
            let b = MBox { tex, from: [-half, -half, -len[idx]], size: [half * 2.0, half * 2.0, len[idx]], scale: [1.0, 1.0], mirror: false };
            let children = match child.take() {
                Some(c) => vec![(format!("seg{}", idx + 1), c)],
                None => Vec::new(),
            };
            child = Some(poly_part(box_polys(&[b]), PartPose::ZERO, children));
        }
        poly_part(Vec::new(), PartPose::ZERO, vec![("seg0".into(), child.unwrap())])
    })
}
fn kept_tentacle_shape(si: usize) -> Option<KeptModel> {
    lock(&KEPT).tentacles.get(si).and_then(|m| *m)
}

fn ensure_kept_for_stages(host: &mut dyn ClientHost) {
    let tick = CLIENT_TICK.load(std::sync::atomic::Ordering::Relaxed);
    // 只注册当前客户端真实存在的风暴阶段，不预烘焙/预注册全部阶段。
    let stages: Vec<usize> = {
        let map = lock(&CLIENT_STORMS);
        let mut v: Vec<usize> = map.values().map(|st| st.stage.min(16) as usize).collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    if stages.is_empty() { return; }

    // A gameplay stage is NOT a mass model index (stages 1..12 use stage-1).
    let masses: Vec<usize> = stages.iter().filter_map(|&stage| logic::mass_model_index(stage as u8)).collect();
    // Free only models no active stage needs, including when a fragment is present.
    for old in 0..17usize {
        if masses.contains(&old) { continue; }
        let has = { let k = lock(&KEPT); (0..STAGE_MAX_CHUNKS).any(|c| k.models[old * STAGE_MAX_CHUNKS + c].is_some()) };
        if !has { continue; }
        for c in 0..STAGE_MAX_CHUNKS {
            if let Ok(ident) = Identifier::parse(&format!("wither_storm:storm/stage_{old}_{c}")) {
                let _ = host.free_model(&ident);
            }
        }
        {
            let mut k = lock(&KEPT);
            for c in 0..STAGE_MAX_CHUNKS { k.models[old * STAGE_MAX_CHUNKS + c] = None; }
        }
        {
            let mut tries = lock(&KEPT_TRIES);
            for c in 0..STAGE_MAX_CHUNKS { tries[old * STAGE_MAX_CHUNKS + c] = 0; }
        }
        {
            let mut next = lock(&KEPT_NEXT_RETRY);
            for c in 0..STAGE_MAX_CHUNKS { next[old * STAGE_MAX_CHUNKS + c] = 0; }
        }
    }

    let late = stages.iter().any(|&i| i >= 9);
    let mut slots: Vec<usize> = Vec::new();
    for &i in &masses {
        for c in 0..stage_chunk_count(i) { slots.push(i * STAGE_MAX_CHUNKS + c); }
    }
    slots.push(KEPT_HEAD_SLOT);
    slots.push(KEPT_BASE_SLOT);
    // 碎块（普通/发光）与触手骨架全阶段通用。
    slots.push(KEPT_PIECE_SLOT);
    slots.push(KEPT_PIECE_SLOT + 1);
    if stages.iter().any(|&i| tentacles_for(i as u8).is_some()) {
        for i in 0..TENTACLE_SHAPE_COUNT { slots.push(KEPT_TENTACLE_SLOT + i); }
    }
    // 后期（phase>=4）的 100 簇碎片云按 3 个累计阶段×6 个角速度档烘焙为 kept_model，
    // 每帧只需 6 次带旋转的 kept_model 调用；碎片环按整环烘焙（整环同速，与原版逐段计算完全等价）。
    if late {
        for i in 0..18 { slots.push(KEPT_DEBRIS_SLOT + i); }
    }
    // 旧的整环 kept_model 已停用（不透明顶点 alpha 会变成黑色大圆盘），释放其占用。
    {
        let mut k = lock(&KEPT);
        for i in 0..6 {
            if k.rings[i].is_some() {
                if let Ok(ident) = Identifier::parse(&format!("wither_storm:storm/debris_ring_{i}")) {
                    let _ = host.free_model(&ident);
                }
                k.rings[i] = None;
            }
        }
    }
    let mut extra_started = 0u32;
    for slot in slots {
        let already = {
            let k = lock(&KEPT);
            if slot < STAGE_KEPT_SLOTS { k.models[slot].is_some() }
            else if slot == KEPT_HEAD_SLOT { k.head.is_some() }
            else if slot == KEPT_BASE_SLOT { k.base.is_some() }
            else if slot >= KEPT_TENTACLE_SLOT { k.tentacles[slot - KEPT_TENTACLE_SLOT].is_some() }
            else if slot >= KEPT_PIECE_SLOT { k.pieces[slot - KEPT_PIECE_SLOT].is_some() }
            else if slot >= KEPT_RING_SLOT { k.rings[slot - KEPT_RING_SLOT].is_some() }
            else { k.debris[slot - KEPT_DEBRIS_SLOT].is_some() }
        };
        if already { continue; }
        {
            let tries = lock(&KEPT_TRIES)[slot];
            if tries >= 3 { continue; }
            let next = lock(&KEPT_NEXT_RETRY)[slot];
            if tick < next { continue; }
        }
        // 碎片/环模型每 tick 最多处理 3 个，避免进入后期一帧内连续烘焙过多模型造成卡顿。
        // 阶段大模型的所有分块必须同一 tick 注册完毕，否则会回退到逐帧即时 model_part 绘制。
        if slot >= KEPT_DEBRIS_SLOT && slot < KEPT_PIECE_SLOT {
            if extra_started >= 3 { continue; }
            extra_started += 1;
        }
        let id = if slot < STAGE_KEPT_SLOTS {
            format!("wither_storm:storm/stage_{}_{}", slot / STAGE_MAX_CHUNKS, slot % STAGE_MAX_CHUNKS)
        } else if slot == KEPT_HEAD_SLOT {
            "wither_storm:storm/head".to_string()
        } else if slot == KEPT_BASE_SLOT {
            "wither_storm:storm/base".to_string()
        } else if slot >= KEPT_TENTACLE_SLOT {
            format!("wither_storm:storm/tentacle_{}", slot - KEPT_TENTACLE_SLOT)
        } else if slot >= KEPT_PIECE_SLOT {
            format!("wither_storm:storm/piece_{}", slot - KEPT_PIECE_SLOT)
        } else if slot >= KEPT_RING_SLOT {
            format!("wither_storm:storm/debris_ring_{}", slot - KEPT_RING_SLOT)
        } else {
            format!("wither_storm:storm/debris_{}", slot - KEPT_DEBRIS_SLOT)
        };
        let Ok(ident) = Identifier::parse(&id) else { continue };
        let owned = if slot < STAGE_KEPT_SLOTS {
            Some(stage_chunk_part(slot / STAGE_MAX_CHUNKS, slot % STAGE_MAX_CHUNKS))
        } else { None };
        let part: &ModelPart = if let Some(p) = owned.as_ref() {
            p
        } else if slot == KEPT_HEAD_SLOT {
            baked_head()
        } else if slot == KEPT_BASE_SLOT {
            baked_base()
        } else if slot >= KEPT_TENTACLE_SLOT {
            baked_tentacle_shape(slot - KEPT_TENTACLE_SLOT)
        } else if slot >= KEPT_PIECE_SLOT {
            baked_debris_piece(slot - KEPT_PIECE_SLOT == 1)
        } else if slot >= KEPT_RING_SLOT {
            baked_ring(slot - KEPT_RING_SLOT)
        } else {
            baked_debris_group(3 + slot - KEPT_DEBRIS_SLOT)
        };
        let started = tick;
        let res = host.keep_model(&ident, part);
        let elapsed = tick.saturating_sub(started);
        if let Ok(k) = res {
            let mut g = lock(&KEPT);
            if slot < STAGE_KEPT_SLOTS { g.models[slot] = Some(k); }
            else if slot == KEPT_HEAD_SLOT { g.head = Some(k); }
            else if slot == KEPT_BASE_SLOT { g.base = Some(k); }
            else if slot >= KEPT_TENTACLE_SLOT { g.tentacles[slot - KEPT_TENTACLE_SLOT] = Some(k); }
            else if slot >= KEPT_PIECE_SLOT { g.pieces[slot - KEPT_PIECE_SLOT] = Some(k); }
            else if slot >= KEPT_RING_SLOT { g.rings[slot - KEPT_RING_SLOT] = Some(k); }
            else { g.debris[slot - KEPT_DEBRIS_SLOT] = Some(k); }
            drop(g);
            record_diag_keep(slot, true, started, tick, elapsed);
        } else {
            let mut tries = lock(&KEPT_TRIES);
            let t = tries[slot].saturating_add(1);
            tries[slot] = t;
            drop(tries);
            let backoff = (5u64 << t.min(5)).min(200);
            lock(&KEPT_NEXT_RETRY)[slot] = tick.saturating_add(backoff);
            record_diag_keep(slot, false, started, tick, elapsed);
        }
    }
}

fn kept_head() -> Option<KeptModel> { lock(&KEPT).head }
fn kept_base() -> Option<KeptModel> { lock(&KEPT).base }
fn kept_debris(slot: usize) -> Option<KeptModel> { lock(&KEPT).debris.get(slot).and_then(|m| *m) }
fn kept_ring(slot: usize) -> Option<KeptModel> { lock(&KEPT).rings.get(slot).and_then(|m| *m) }

// 原版 WitherStormCommandBlockModel.createBaseMesh 的盒数据。
static SHOULDERS_BOX: [MBox; 1] = [MBox { tex: [0.0, 16.0], from: [-10.0, 3.9, -0.5], size: [20.0, 3.0, 3.0], scale: [1.0, 1.0], mirror: false }];
static RIBCAGE_BOXES: [MBox; 4] = [
    MBox { tex: [0.0, 22.0], from: [0.0, 0.0, 0.0], size: [3.0, 10.0, 3.0], scale: [1.0, 1.0], mirror: false },
    MBox { tex: [24.0, 22.0], from: [-4.0, 1.5, 0.5], size: [11.0, 2.0, 2.0], scale: [1.0, 1.0], mirror: false },
    MBox { tex: [24.0, 22.0], from: [-4.0, 4.5, 0.5], size: [11.0, 2.0, 2.0], scale: [1.0, 1.0], mirror: false },
    MBox { tex: [24.0, 22.0], from: [-4.0, 7.5, 0.5], size: [11.0, 2.0, 2.0], scale: [1.0, 1.0], mirror: false },
];
static RIB_EXT_BOXES: [MBox; 12] = [
    MBox { tex: [128.0, 40.0], from: [-5.5, -2.0, -4.0], size: [2.0, 2.0, 8.0], scale: [1.0, 1.0], mirror: false },
    MBox { tex: [128.0, 40.0], from: [-5.5, -5.0, -4.0], size: [2.0, 2.0, 8.0], scale: [1.0, 1.0], mirror: false },
    MBox { tex: [128.0, 40.0], from: [-5.5, -8.0, -4.0], size: [2.0, 2.0, 8.0], scale: [1.0, 1.0], mirror: false },
    MBox { tex: [128.0, 40.0], from: [3.5, -8.0, -4.0], size: [2.0, 2.0, 8.0], scale: [1.0, 1.0], mirror: false },
    MBox { tex: [128.0, 40.0], from: [3.5, -5.0, -4.0], size: [2.0, 2.0, 8.0], scale: [1.0, 1.0], mirror: false },
    MBox { tex: [128.0, 40.0], from: [3.5, -2.0, -4.0], size: [2.0, 2.0, 8.0], scale: [1.0, 1.0], mirror: false },
    MBox { tex: [140.0, 44.0], from: [-3.5, -8.0, -4.0], size: [1.0, 2.0, 2.0], scale: [1.0, 1.0], mirror: false },
    MBox { tex: [140.0, 44.0], from: [-3.5, -5.0, -4.0], size: [1.0, 2.0, 2.0], scale: [1.0, 1.0], mirror: false },
    MBox { tex: [140.0, 44.0], from: [-3.5, -2.0, -4.0], size: [1.0, 2.0, 2.0], scale: [1.0, 1.0], mirror: false },
    MBox { tex: [140.0, 44.0], from: [2.5, -2.0, -4.0], size: [1.0, 2.0, 2.0], scale: [1.0, 1.0], mirror: false },
    MBox { tex: [140.0, 44.0], from: [2.5, -5.0, -4.0], size: [1.0, 2.0, 2.0], scale: [1.0, 1.0], mirror: false },
    MBox { tex: [140.0, 44.0], from: [2.5, -8.0, -4.0], size: [1.0, 2.0, 2.0], scale: [1.0, 1.0], mirror: false },
];
static BLOCK_BOX: [MBox; 1] = [MBox { tex: [48.0, 0.0], from: [-4.0, -8.0, -3.0], size: [8.0, 8.0, 8.0], scale: [0.5, 0.5], mirror: false }];
static TAIL_BOX: [MBox; 1] = [MBox { tex: [12.0, 22.0], from: [0.0, 0.0, 0.0], size: [3.0, 6.0, 3.0], scale: [1.0, 1.0], mirror: false }];
static CENTER_HEAD_BOX: [MBox; 1] = [MBox { tex: [0.0, 0.0], from: [-4.0, -4.0, -4.0], size: [8.0, 8.0, 8.0], scale: [1.0, 1.0], mirror: false }];
static SIDE_HEAD_BOX: [MBox; 1] = [MBox { tex: [32.0, 0.0], from: [-4.0, -4.0, -4.0], size: [6.0, 6.0, 6.0], scale: [1.0, 1.0], mirror: false }];

/// 头部运行时动画状态（客户端按原版 CWSM HeadModel / setupAnimations 公式推进）。
#[derive(Clone, Copy, Default)]
struct HeadAnim {
    /// 相对身体偏航（弧度）
    yaw: f32,
    /// MC 惯例俯仰（弧度，正 = 朝下）
    pitch: f32,
    /// 原版 mouthAnim（0..2.0）
    mouth: f32,
    /// 原版 jawBrokenAnimation（0..1.5，拆解/撕裂时下颚垂落）
    broken: f32,
    /// 原版 headShakeAnim 相位（0..2.0）
    shake: f32,
}

impl HeadAnim {
    /// 原版 WitherStormHead.getRollAngle：sin(clamp*PI)*sin(clamp*PI*12)*0.05*PI。
    fn roll(&self) -> f32 {
        let c = self.shake.clamp(0.0, 1.0);
        (c * std::f32::consts::PI).sin() * (c * std::f32::consts::PI * 12.0).sin() * 0.05 * std::f32::consts::PI
    }
}

/// 绘制 `createBaseMesh` 骨架（原版 witherBase：肩、肋、肋延伸、尾、三头），用原版 setupAnimations 姿态。
fn base_overrides(tick: f32, heads: &[HeadAnim; 3], center_head: bool, right_head: bool, left_head: bool, rib_ext: bool, tail: bool) -> Vec<PartOverride> {
    let f = (tick * 0.1).cos();
    let rib = (0.065 + 0.05 * f) * std::f32::consts::PI;
    let idx = baked_idx();
    let mut out = Vec::with_capacity(6);
    let rib_pose = pose_of([-2.0, 6.9, -0.5], [rib, 0.0, 0.0]);
    out.push(PartOverride::new(idx.ribcage, rib_pose, true));
    out.push(PartOverride::new(idx.rib_ext, baked_base().get_child("ribcage").and_then(|r| r.get_child("ribcageExtension")).map(|p| p.store_pose()).unwrap_or_default(), rib_ext));
    let tail_pose = pose_of(
        [-2.0, 6.9 + rib.cos() * 10.0, -0.5 + rib.sin() * 10.0],
        [(0.265 + 0.1 * f) * std::f32::consts::PI, 0.0, 0.0],
    );
    out.push(PartOverride::new(idx.tail, tail_pose, tail));
    // 原版：centerHead.yRot = yRot；centerHead/rightHead/leftHead.xRot = headXRot（MC 惯例，正为朝下）。
    // 三头各自平滑追踪玩家（原版 AdditionalHead 独立 lerp），不再用 look*0.6 的近似缩放。
    let h = &heads[0];
    out.push(PartOverride::new(idx.center, pose_of([0.0; 3], [h.pitch, h.yaw, 0.0]), center_head));
    let r = &heads[2];
    out.push(PartOverride::new(idx.right, pose_of([-8.0, 4.0, 0.0], [r.pitch, r.yaw, 0.0]), right_head));
    let l = &heads[1];
    out.push(PartOverride::new(idx.left, pose_of([10.0, 4.0, 0.0], [l.pitch, l.yaw, 0.0]), left_head));
    out
}

fn draw_base(draw: &mut dyn BlockEntityDrawContext, tick: f32, heads: &[HeadAnim; 3], center_head: bool, right_head: bool, left_head: bool, rib_ext: bool, tail: bool) {
    let parts = base_overrides(tick, heads, center_head, right_head, left_head, rib_ext, tail);
    if let Some(k) = kept_base() {
        draw.kept_model(k, &parts, body_sprite(), draw_tint());
        return;
    }
    // 尚未 keep（开局第一帧）时退回逐树绘制。
    let mut base = baked_base().clone();
    if let Some(rib_p) = base.get_child_mut("ribcage") {
        rib_p.x_rot = parts[0].pose.x_rot;
        if let Some(ext) = rib_p.get_child_mut("ribcageExtension") { ext.visible = rib_ext; }
    }
    if let Some(tp) = base.get_child_mut("tail") {
        tp.load_pose(parts[2].pose);
        tp.visible = tail;
    }
    for (name, part) in [("center_head", &parts[3]), ("right_head", &parts[4]), ("left_head", &parts[5])] {
        if let Some(ch) = base.get_child_mut(name) {
            ch.load_pose(part.pose);
            ch.visible = part.visible;
        }
    }
    draw.model_part(&base, body_sprite(), draw_tint());
}

/// 原版 HeadModel.setupAnimations + WitherStormHead.handleAnimations 的逐 1:1 还原。
/// `anim_offset`：主头 0，右头 100，左头 175（原版 configureHeads 设定）。
/// `mirror_sign`：原版 new Random(entity.id) 决定的下颚断裂朝向（±1）。
fn draw_giant_head(
    draw: &mut dyn BlockEntityDrawContext,
    tick: f32,
    pos: [f32; 3],
    scale: f32,
    anim: &HeadAnim,
    anim_offset: f32,
    mirror_sign: f32,
    tint: u32,
    eye_lit: bool,
) {
    // jawHinge = lerp(mouthAnimO, mouthAnim, partial) * 0.3（此处 mouth 已是逐帧平滑值）
    let jaw_hinge = anim.mouth * 0.3;
    let f = ((tick + anim_offset) * 0.1).cos();
    let lower_x = jaw_hinge.cos() * 10.0 - 10.0 + (0.065 + 0.02 * f) * std::f32::consts::PI - 0.5;
    let s = (anim.broken * 0.3).cos();
    let lower_z = (s * 10.0 - 10.0) * mirror_sign;

    let root_pose = pose_of(
        [HEAD.parts[0].offset[0], HEAD.parts[0].offset[1], HEAD.parts[0].offset[2]],
        [-anim.pitch, std::f32::consts::PI + anim.yaw, anim.roll()],
    );
    let lower_pose = pose_of(
        [HEAD.parts[2].offset[0], HEAD.parts[2].offset[1], HEAD.parts[2].offset[2]],
        [lower_x, 0.0, lower_z],
    );
    draw.push();
    draw.scale([scale, scale, scale]);
    // pos 来自原版 PartPose（模型单位，16 单位 = 1 格）；draw.translate 以方块为单位。
    draw.translate([pos[0] / 16.0, pos[1] / 16.0, pos[2] / 16.0]);
    if let Some(k) = kept_head() {
        let idx = baked_idx();
        let parts = [
            PartOverride::new(idx.head_root, root_pose, true),
            PartOverride::new(idx.lower_jaw, lower_pose, true),
        ];
        draw.kept_model(k, &parts, body_sprite(), tint);
        // 原版 emissive decal：同一头模型再用发光贴图全亮叠加一次。
        if eye_lit {
            draw.unlit(true);
            draw.kept_model(k, &parts, EMISSIVE_SPRITE, tint);
            draw.unlit(false);
        }
    } else {
        let mut head = baked_head().clone();
        if let Some(root) = head.get_child_mut("root0") { root.load_pose(root_pose); }
        if let Some(lower) = head.get_child_mut("root2") { lower.load_pose(lower_pose); }
        draw.model_part(&head, body_sprite(), tint);
        if eye_lit {
            draw.unlit(true);
            draw.model_part(&head, EMISSIVE_SPRITE, tint);
            draw.unlit(false);
        }
    }
    draw.pop();
}

fn draw_tentacle_box(draw: &mut dyn BlockEntityDrawContext, idx: usize, l: f32) {
    let (half, tex) = tentacle_box_spec(idx, l);
    let b = MBox {
        tex,
        from: [-half, -half, -l],
        size: [half * 2.0, half * 2.0, l],
        scale: [1.0, 1.0],
        mirror: false,
    };
    draw_box(draw, &b, body_sprite(), draw_tint());
}

fn draw_tentacle_seg(
    draw: &mut dyn BlockEntityDrawContext,
    idx: usize,
    len: [f32; 6],
    f: f32,
    x_ang: f32,
    y_ang: f32,
) {
    // 原版 TentacleModel.setupAnimations：6 节依次叠加 xRot，第 2 节起叠加 yAngularOffset。
    let rx = match idx {
        0 => -0.1 * f,
        1 => 0.1 * f + x_ang,
        2 => 0.075 * f + x_ang,
        3 => 0.05 * f + x_ang,
        _ => 0.1 * f + x_ang,
    };
    let ry = if idx == 0 { 0.0 } else { y_ang };
    draw.push();
    if idx > 0 {
        // 原版子节偏移为模型单位（len），换算成方块。
        draw.translate([0.0, 0.0, -len[idx - 1] / 16.0]);
    }
    // rx/ry 来自原版 TentacleModel，为弧度；draw.rotate_about 接受角度。
    draw.rotate_about([0.0, 1.0, 0.0], ry.to_degrees(), [0.0; 3]);
    draw.rotate_about([1.0, 0.0, 0.0], rx.to_degrees(), [0.0; 3]);
    draw_tentacle_box(draw, idx, len[idx]);
    if idx < 5 {
        draw_tentacle_seg(draw, idx + 1, len, f, x_ang, y_ang);
    }
    draw.pop();
}

fn tentacle_segment_overrides(len: [f32; 6], f: f32, x_ang: f32, y_ang: f32) -> [PartOverride; 6] {
    std::array::from_fn(|idx| {
        let rx = match idx {
            0 => -0.1 * f,
            1 => 0.1 * f + x_ang,
            2 => 0.075 * f + x_ang,
            3 => 0.05 * f + x_ang,
            _ => 0.1 * f + x_ang,
        };
        let ry = if idx == 0 { 0.0 } else { y_ang };
        let z = if idx == 0 { 0.0 } else { -len[idx - 1] };
        // 树内 part 0 是空根，深度优先下去 seg0..seg5 依次为 1..6。
        PartOverride::new((idx + 1) as u32, PartPose::offset_and_rotation(0.0, 0.0, z, rx, ry, 0.0), true)
    })
}

fn draw_tentacles(draw: &mut dyn BlockEntityDrawContext, tick: f32, cfgs: &[TentacleCfg]) {
    for c in cfgs {
        let t = tick + c.offset * 10.0;
        let f = (t * c.speed * 0.1).cos() * c.reach;
        let s = (t * c.speed / 2.0 * 0.1).sin() * c.reach;
        draw.push();
        draw.scale([c.scale, c.scale, c.scale]);
        // TentacleModel 根部件偏移同样来自原版 PartPose（模型单位）。
        draw.translate([c.pos[0] / 16.0, c.pos[1] / 16.0, c.pos[2] / 16.0]);
        draw.rotate_about([0.0, 1.0, 0.0], (s * f * 0.05 + c.y_rot).to_degrees(), [0.0; 3]);
        draw.rotate_about([1.0, 0.0, 0.0], (f * s * 0.05 + c.x_rot).to_degrees(), [0.0; 3]);
        let kept = tentacle_shape_index(c.len).and_then(|si| kept_tentacle_shape(si).map(|k| (si, k)));
        if let Some((_, k)) = kept {
            let ov = tentacle_segment_overrides(c.len, f, c.x_ang, c.y_ang);
            let _ = draw.kept_model(k, &ov, body_sprite(), draw_tint());
        } else {
            draw_tentacle_seg(draw, 0, c.len, f, c.x_ang, c.y_ang);
        }
        draw.pop();
    }
}

fn tentacles_for(stage: u8) -> Option<&'static [TentacleCfg]> {
    match stage {
        6 => Some(T_PREGNANT),
        7 => Some(T_HUNCH3_1),
        8 => Some(T_HUNCH3_2),
        9 => Some(T_DESTROYER),
        10 => Some(T_INT_EVOL_DESTROYER),
        11 => Some(T_EVOL_DESTROYER),
        12 => Some(T_INT_DEVOURER),
        13 => Some(T_DISMANTLED),
        14 => Some(T_INT_EVOL_DEVOURER),
        15 => Some(T_EVOL_DEVOURER),
        16 => Some(T_TORN),
        _ => None,
    }
}

/// 逐帧推进并返回原版头部动画状态（不依赖网络逐帧同步，客户端按 tick 差平滑）。
fn step_head_anim(id: u32, state: &ClientStorm, tick: f32) -> [HeadAnim; 3] {
    let mut map = lock(&STORM_ANIM);
    let entry = map.entry(id).or_insert_with(|| StormAnim { last_tick: tick, heads: [HeadAnim::default(); 3], init: false });
    let mut dt = tick - entry.last_tick;
    if !entry.init || dt < 0.0 {
        let pitch_mc = (-state.pitch).clamp(-55.0, 55.0).to_radians();
        let yaw_rel = state.yaw.clamp(-85.0, 85.0).to_radians();
        let broken = if state.flags & 16 != 0 { 1.5 } else { 0.0 };
        for (i,h) in entry.heads.iter_mut().enumerate() {
            let (y,p)=match state.heads {Some(heads)=>heads[i].map(|a|(a.yaw.to_radians(),-a.pitch.to_radians())).unwrap_or((0.0,0.0)),None=>(yaw_rel,pitch_mc)};
            *h = HeadAnim { yaw: y, pitch: p, mouth: 0.0, broken, shake: 0.0 };
        }
        entry.init = true;
        entry.last_tick = tick;
        dt = 0.0;
    }
    dt = dt.clamp(0.0, 2.0);
    entry.last_tick = tick;

    let look_yaw = state.yaw.clamp(-85.0, 85.0).to_radians();
    let look_pitch = (-state.pitch).clamp(-55.0, 55.0).to_radians();
    let broken_flag = state.flags & 16 != 0;
    let body_shaking = broken_flag || (state.hurt > 0 && state.injured == 0);

    for i in 0..3 {
        let h = &mut entry.heads[i];
        // 追踪：主头紧跟目标；左右头保留少量独立摆动与更慢的缓动（原版 AdditionalHead 各自 lerp）。
        let idle = (tick * 0.011 + i as f32 * 2.1 + (id % 13) as f32 * 0.7).sin();
        let target_yaw = if state.yaw.abs() < 0.5 {
            idle * 0.035 * (1.0 - (tick * 0.004 + i as f32).sin().abs() * 0.3)
        } else {
            look_yaw + idle * (if i == 0 { 0.006 } else { 0.02 })
        };
        let target_pitch = look_pitch + (tick * 0.009 + i as f32 * 1.7).sin() * 0.012;
        let (target_yaw,target_pitch)=match state.heads {
            Some(heads)=>heads[i].map(|a|(a.yaw.to_radians(),-a.pitch.to_radians())).unwrap_or((idle*0.035,0.0)),
            None=>(target_yaw,target_pitch),
        };
        let rate = if i == 0 { 0.22 } else { 0.15 };
        let a = 1.0 - (-dt * rate).exp();
        h.yaw += logic::short_angle(target_yaw - h.yaw) * a;
        h.pitch += (target_pitch - h.pitch) * a;

        // Modern packets preserve per-head mouth state, even when no beam is active.
        // Legacy H1/fragment messages retain their whole-entity flags.
        let (roaring,biting)=match state.mouth_masks {
            Some((r,b))=>(r & (1<<i)!=0,b & (1<<i)!=0),
            None=>(state.flags & 4 != 0,state.flags & 8 != 0),
        };
        // 原版 mouthAnim 状态机（WitherStormHead.handleAnimations）：
        if biting {
            h.mouth += ((1.0 - h.mouth) * 0.16 + 0.1) * dt;
            h.mouth = h.mouth.min(1.4);
        } else if roaring {
            h.mouth += ((1.0 - h.mouth) * 0.15 + 0.04) * dt;
            h.mouth = h.mouth.min(2.0);
        } else {
            h.mouth += (-h.mouth * 0.16 - 0.02) * dt;
            h.mouth = h.mouth.max(0.0);
        }
        // 原版 jawBrokenAnimation：死亡/拆解时下颚垂落。
        let injured = state.injured & (1 << i) != 0;
        let struck = state.head_flash[i] > 0;
        if injured || struck {
            // Only the struck head recoils. Keep the source roll phase running
            // rather than resetting it to 2 each frame (which wrapped to zero).
            h.yaw += ((tick * 0.9 + i as f32).sin() * 0.18 - h.yaw * 0.2) * dt;
        }
        if broken_flag {
            h.broken += ((1.5 - h.broken) * 0.2 + 0.05) * dt;
            h.broken = h.broken.min(1.5);
        } else {
            h.broken += (-h.broken * 0.2 - 0.05) * dt;
            h.broken = h.broken.max(0.0);
        }
        // 原版 headShakeAnim：受击/濒死时头部快速甩动（getRollAngle）。
        if injured || struck || body_shaking {
            h.shake = (h.shake + (if injured || struck { 0.10 } else { 0.04 }) * dt * (1.0 + i as f32 * 0.08)).rem_euclid(2.0);
        } else {
            h.shake = (h.shake - 0.08 * dt).max(0.0);
        }
    }
    entry.heads
}

const DEBRIS_UV: [f32; 4] = [14.4, 12.8, 16.0, 14.4]; // 原版 body.png 0.9..1.0 × 0.8..0.9
const GLOW_UV: [f32; 4] = [5.0, 5.0, 6.0, 6.0];         // 原版 0.3125..0.375

fn hash01(mut x: u64) -> f32 {
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51afd7ed558ccd);
    x ^= x >> 33;
    x = x.wrapping_mul(0xc4ceb9fe1a85ec53);
    x ^= x >> 33;
    (x >> 40) as f32 / 16777216.0
}

fn draw_debris_piece(draw: &mut dyn BlockEntityDrawContext, c: [f32; 3], size: f32, glowing: bool) {
    if let Some(k) = kept_piece(glowing) {
        draw.push();
        draw.translate(c);
        if glowing { draw.unlit(true); }
        draw.scale([size, size, size]);
        let _ = draw.kept_model(k, &[], body_sprite(), 0xFFFFFF);
        if glowing { draw.unlit(false); }
        draw.pop();
        return;
    }
    let uv = if glowing { GLOW_UV } else { DEBRIS_UV };
    let h = (size * 16.0).max(0.3);
    let f = Some(CubeFace::new(BODY_SPRITE).with_uv(uv));
    draw.push();
    draw.translate(c);
    if glowing { draw.unlit(true); }
    draw.cube([-h, -h, -h], [h, h, h], [f, f, f, f, f, f], 0xFFFFFF);
    if glowing { draw.unlit(false); }
    draw.pop();
}

// ---------------------------------------------------------------------------
// 烘焙动画：碎片云（phase 分阶段）与碎片环在首次进入对应阶段时按原版种子公式预生成
// ModelPart，交给引擎 kept_model 缓存为静态网格；运行时每帧只做一次整体绕 Y 旋转，
// 不再逐块 push/translate/cube/pop（后期 800 块/帧 → 3 次 kept_model 调用）。
// ---------------------------------------------------------------------------
static DEBRIS_MODELS: [OnceLock<ModelPart>; 21] = [const { OnceLock::new() }; 21];
const DEBRIS_BIN_SPEEDS: [f32; 6] = [-0.8333333, -0.5, -0.16666667, 0.16666667, 0.5, 0.8333333];
static RING_MODELS: [OnceLock<ModelPart>; 6] = [OnceLock::new(), OnceLock::new(), OnceLock::new(), OnceLock::new(), OnceLock::new(), OnceLock::new()];

fn push_raw_poly(polys: &mut Vec<ModelPolygon>, corners: [[f32; 3]; 4], uv: [f32; 4], normal: [f32; 3]) {
    let [ua, va, ub, vb] = uv;
    let uvs = [(ub, va), (ua, va), (ua, vb), (ub, vb)];
    let verts: [ModelVertex; 4] = std::array::from_fn(|k| ModelVertex::new(corners[k], uvs[k].0, uvs[k].1));
    polys.push(ModelPolygon::new(verts, normal));
}

fn push_cube_polys(polys: &mut Vec<ModelPolygon>, center_texels: [f32; 3], half: f32, uv: [f32; 4]) {
    let [cx, cy, cz] = center_texels;
    let c = [
        [cx - half, cy - half, cz - half], [cx + half, cy - half, cz - half],
        [cx + half, cy + half, cz - half], [cx - half, cy + half, cz - half],
        [cx - half, cy - half, cz + half], [cx + half, cy - half, cz + half],
        [cx + half, cy + half, cz + half], [cx - half, cy + half, cz + half],
    ];
    let faces: [([f32; 3], [usize; 4]); 6] = [
        ([0.0, -1.0, 0.0], [5, 4, 0, 1]),
        ([0.0, 1.0, 0.0], [2, 3, 7, 6]),
        ([-1.0, 0.0, 0.0], [0, 4, 7, 3]),
        ([0.0, 0.0, -1.0], [1, 0, 3, 2]),
        ([1.0, 0.0, 0.0], [5, 1, 2, 6]),
        ([0.0, 0.0, 1.0], [4, 5, 6, 7]),
    ];
    for (n, idx) in faces {
        let corners = [c[idx[0]], c[idx[1]], c[idx[2]], c[idx[3]]];
        push_raw_poly(polys, corners, uv, n);
    }
}

fn bake_debris_piece_polys(polys: &mut Vec<ModelPolygon>, p: [f32; 3], size: f32, glowing: bool) {
    let h = (size * 16.0).max(0.3);
    let uv = if glowing { GLOW_UV } else { DEBRIS_UV };
    push_cube_polys(polys, [p[0] * 16.0, p[1] * 16.0, p[2] * 16.0], h, [uv[0] / 16.0, uv[1] / 16.0, uv[2] / 16.0, uv[3] / 16.0]);
}

fn build_debris_model(group: usize) -> ModelPart {
    let mut polys = Vec::new();
    let seed: u32 = 0x5754_4f52; // 固定种子：烘焙模型与实体 id 无关，保持每簇原版确定性分布。
    if group < 3 {
        let want_rp = (group + 1) as u8;
        let groups: [(u32, f32, f32, f32, f32, f32, f32, f32, u32, f32, bool, u8); 6] = [
            (30, 3.0, 0.0, 1.25, 0.75, 8.0, -4.0, 0.125, 1, 0.1, false, 1),
            (20, 4.0, 0.0, 2.0, 5.0, 12.0, -6.0, 0.25, 1, 0.5, false, 2),
            (5, 4.0, 0.0, 3.75, 1.25, 6.0, -3.0, 0.125, 3, 0.5, true, 2),
            (25, 20.0, -10.0, 5.0, 20.0, 6.0, -3.0, 0.25, 4, 2.5, false, 3),
            (5, 15.0, -5.0, 20.0, 7.5, 2.0, -1.0, 0.125, 8, 1.0, true, 3),
            (15, 10.0, -5.0, 6.0, 24.0, 5.0, -2.5, 1.0, 1, 0.5, false, 3),
        ];
        let mut ci: u64 = 0;
        for (count, yr, ymin, rmin, rr, _sr, smin, smod, pieces, spread, glow, rp) in groups {
            for _ in 0..count {
                ci += 1;
                if rp != want_rp { continue; }
                let b = (seed as u64).wrapping_mul(0x9e3779b97f4a7c15).wrapping_add(ci.wrapping_mul(0xbf58476d1ce4e5b9));
                let ang0 = hash01(b ^ 0x1111) * 360.0;
                let vy = ymin + hash01(b ^ 0x2222) * yr;
                let rad = rmin + hash01(b ^ 0x3333) * rr;
                let _ = smin;
                let ang = ang0.to_radians();
                let cx = ang.cos() * rad;
                let cz = ang.sin() * rad;
                for pi in 0..pieces {
                    let bp = b ^ (pi as u64).wrapping_mul(0x2545f4914f6cdd1d);
                    let x = cx + (hash01(bp) * 2.0 - 1.0) * spread;
                    let y = vy + (hash01(bp ^ 0x5555) * 2.0 - 1.0) * spread;
                    let z = cz + (hash01(bp ^ 0x6666) * 2.0 - 1.0) * spread;
                    let sz = (0.3 + hash01(bp ^ 0x7777) * 0.3) * smod;
                    bake_debris_piece_polys(&mut polys, [x, y, z], sz, glow || hash01(bp ^ 0x8888) < 0.05);
                }
            }
        }
    } else {
        // 后期大碎片云：按累计 renderPhase 分组（phase4/5/6），组内再按角速度分 6 档。
        // 每档只在运行时把整组绕 Y 旋转 tick×档位速度，保留 100 簇各自的公转方向与速度层级，
        // 同时把每帧 300 次即时 cube 降到 6 次 kept_model。
        let late = group - 3;
        let set = (late / 6).min(2);
        let bin = late % 6;
        let max_rp = 4u8 + set as u8;
        let edge = |v: f32| -> usize { (((v + 1.0) * 0.5 * 6.0).floor() as usize).min(5) };
        for ci in 1..=100u64 {
            let b = (seed as u64).wrapping_mul(0x9e3779b97f4a7c15).wrapping_add(ci.wrapping_mul(0xbf58476d1ce4e5b9));
            let ang0 = hash01(b ^ 0x1111) * 360.0;
            let vy = hash01(b ^ 0x2222) * 100.0;
            let rad = 40.0 + hash01(b ^ 0x3333) * 160.0;
            let spd = hash01(b ^ 0x4444) * 2.0 - 1.0;
            let rp = if rad > 80.0 { 6 } else if vy < 60.0 { 4 } else if vy < 80.0 { 5 } else { 6 };
            if rp > max_rp || edge(spd) != bin { continue; }
            let ang = (ang0 as f64).to_radians();
            let cx = ang.cos() as f32 * rad;
            let cz = ang.sin() as f32 * rad;
            let glow = hash01(b ^ 0x9999) < 0.05;
            for pi in 0..3u64 {
                let bp = b ^ pi.wrapping_mul(0x2545f4914f6cdd1d);
                let x = cx + (hash01(bp) * 2.0 - 1.0) * 18.0;
                let y = vy + (hash01(bp ^ 0x5555) * 2.0 - 1.0) * 18.0;
                let z = cz + (hash01(bp ^ 0x6666) * 2.0 - 1.0) * 18.0;
                let sz = 0.3 + hash01(bp ^ 0x7777) * 0.3;
                bake_debris_piece_polys(&mut polys, [x, y, z], sz, glow);
            }
        }
    }
    poly_part(polys, PartPose::ZERO, Vec::new())
}

fn baked_debris_group(group: usize) -> &'static ModelPart {
    let g = group.min(20);
    DEBRIS_MODELS[g].get_or_init(|| build_debris_model(g))
}

fn build_ring_model(idx: usize) -> ModelPart {
    let rings: [(u32, f32, f32, f32, f32, f32, bool, u8); 6] = [
        (12, 100.0, 60.0, 30.0, 25.0, 0.020, true, 4),
        (18, 160.0, 120.0, 10.0, 50.0, 0.005, false, 4),
        (18, 180.0, 100.0, 30.0, 60.0, 0.001, true, 4),
        (18, 130.0, 50.0, 80.0, 10.0, 0.008, false, 4),
        (24, 240.0, 200.0, 0.0, 40.0, 0.002, true, 6),
        (24, 250.0, 210.0, -30.0, 10.0, 0.001, true, 6),
    ];
    let (segments, bot, top, y, top_y, _speed, _cw, _req) = rings[idx.min(5)];
    let theta = std::f64::consts::PI * 2.0 / segments as f64;
    let mut polys = Vec::with_capacity(segments as usize * 2);
    for i in 0..segments {
        let a1 = theta * i as f64;
        let a2 = theta * (i as f64 + 1.0);
        let (s1, c1) = a1.sin_cos();
        let (s2, c2) = a2.sin_cos();
        let corners = [
            [(c1 as f32 * bot) * 16.0, y * 16.0, (s1 as f32 * bot) * 16.0],
            [(c1 as f32 * top) * 16.0, top_y * 16.0, (s1 as f32 * top) * 16.0],
            [(c2 as f32 * top) * 16.0, top_y * 16.0, (s2 as f32 * top) * 16.0],
            [(c2 as f32 * bot) * 16.0, y * 16.0, (s2 as f32 * bot) * 16.0],
        ];
        let n = norm3(corners);
        push_raw_poly(&mut polys, corners, [0.0, 0.0, 1.0, 1.0], n);
        let rev = [corners[3], corners[2], corners[1], corners[0]];
        push_raw_poly(&mut polys, rev, [0.0, 0.0, 1.0, 1.0], [-n[0], -n[1], -n[2]]);
    }
    poly_part(polys, PartPose::ZERO, Vec::new())
}

fn norm3(c: [[f32; 3]; 4]) -> [f32; 3] {
    let a = [c[1][0]-c[0][0], c[1][1]-c[0][1], c[1][2]-c[0][2]];
    let b = [c[2][0]-c[0][0], c[2][1]-c[0][1], c[2][2]-c[0][2]];
    let n = [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]];
    let l = (n[0]*n[0]+n[1]*n[1]+n[2]*n[2]).sqrt().max(1e-6);
    [n[0]/l, n[1]/l, n[2]/l]
}

fn baked_ring(idx: usize) -> &'static ModelPart {
    RING_MODELS[idx.min(5)].get_or_init(|| build_ring_model(idx.min(5)))
}

/// 原版 DebrisCluster（WitherStormEntity.createDebrisClusters + AbstractWitherStormRenderer.renderDebrisClusters）。
/// 100 个碎块群环绕风暴旋转：phase>3 用 100 簇大碎片云（按 renderPhase 随 phase 逐级显现），
/// 否则用原版 hunchbackDebrisClusters 的 100 簇贴体小碎块。
fn draw_debris_cloud(draw: &mut dyn BlockEntityDrawContext, tick: f32, seed: u32, phase: u8) {
    let tick64 = tick as f64;
    draw.unlit(false);
    if phase <= 3 {
        // (count, yRange, yMin, rMin, rRange, speedRange, speedMin, sizeMod, pieces, spread, glowing, renderPhase)
        let groups: [(u32, f32, f32, f32, f32, f32, f32, f32, u32, f32, bool, u8); 6] = [
            (30, 3.0, 0.0, 1.25, 0.75, 8.0, -4.0, 0.125, 1, 0.1, false, 1),
            (20, 4.0, 0.0, 2.0, 5.0, 12.0, -6.0, 0.25, 1, 0.5, false, 2),
            (5, 4.0, 0.0, 3.75, 1.25, 6.0, -3.0, 0.125, 3, 0.5, true, 2),
            (25, 20.0, -10.0, 5.0, 20.0, 6.0, -3.0, 0.25, 4, 2.5, false, 3),
            (5, 15.0, -5.0, 20.0, 7.5, 2.0, -1.0, 0.125, 8, 1.0, true, 3),
            (15, 10.0, -5.0, 6.0, 24.0, 5.0, -2.5, 1.0, 1, 0.5, false, 3),
        ];
        let mut ci: u64 = 0;
        for (count, yr, ymin, rmin, rr, sr, smin, smod, pieces, spread, glow, rp) in groups {
            for _ in 0..count {
                ci += 1;
                if rp > phase { continue; }
                let b = (seed as u64).wrapping_mul(0x9e3779b97f4a7c15).wrapping_add(ci.wrapping_mul(0xbf58476d1ce4e5b9));
                let ang0 = hash01(b ^ 0x1111) * 360.0;
                let vy = ymin + hash01(b ^ 0x2222) * yr;
                let rad = rmin + hash01(b ^ 0x3333) * rr;
                let spd = smin + hash01(b ^ 0x4444) * sr;
                let ang = (ang0 as f64 + tick64 * spd as f64).to_radians();
                let cx = ang.cos() as f32 * rad;
                let cz = ang.sin() as f32 * rad;
                for pi in 0..pieces {
                    let bp = b ^ (pi as u64).wrapping_mul(0x2545f4914f6cdd1d);
                    let x = cx + (hash01(bp) * 2.0 - 1.0) * spread;
                    let y = vy + (hash01(bp ^ 0x5555) * 2.0 - 1.0) * spread;
                    let z = cz + (hash01(bp ^ 0x6666) * 2.0 - 1.0) * spread;
                    let sz = (0.3 + hash01(bp ^ 0x7777) * 0.3) * smod;
                    draw_debris_piece(draw, [x, y, z], sz, glow || hash01(bp ^ 0x8888) < 0.05);
                }
            }
        }
    } else {
        // 原版 100 簇大碎片云：3 个累计阶段 × 6 个角速度档预烘焙为 kept_model。
        // 每个速度档整组旋转，位置由模型内固定的 ang0 决定，运动公式与原版逐簇计算一致。
        let set = (phase.min(6).saturating_sub(4)) as usize;
        for bin in 0..6usize {
            let Some(k) = kept_debris(set * 6 + bin) else { continue; };
            let deg = -(tick64 * DEBRIS_BIN_SPEEDS[bin] as f64);
            draw.push();
            draw.rotate_about([0.0, 1.0, 0.0], deg as f32, [0.0; 3]);
            let _ = draw.kept_model(k, &[], body_sprite(), draw_tint());
            draw.pop();
        }
    }
    draw.unlit(false);
}

/// 吞噬方块 / 进化过场：把原版深紫/发光碎块向风暴体内螺旋吸入（替代此前自造的亮紫小立方漩涡）。
fn draw_vortex(draw: &mut dyn BlockEntityDrawContext, tick: f32, big: bool, _tint: u32, density: usize) {
    let (outer_r, height) = if big { (70.0f32, 96.0) } else { (34.0, 52.0) };
    for i in 0..density {
        let seed = i as f32;
        let p = ((tick * 0.035 + seed * 0.173) % 1.0 + 1.0) % 1.0;
        let r = outer_r * (1.0 - p * 0.86) + 8.0;
        let ang = seed * 1.7 + tick * 0.22 + p * 5.5;
        let y = 6.0 + p * height + (seed % 3.0) * 6.0;
        let sz = (0.9 - p * 0.55).max(0.25);
        let glow = (i % 5) == 0;
        draw_debris_piece(draw, [ang.cos() * r, y, ang.sin() * r], sz, glow);
    }
}

/// 阶段质量体：把超限大模型拆成多个 <=7000 面的 kept_model 分块，全部缓存后一次性绘制；
/// 返回 false 时由调用方回退即时 model_part（仅首次加载的极短窗口或注册失败时）。
fn draw_stage_mass_kept(draw: &mut dyn BlockEntityDrawContext, idx: usize) -> bool {
    let count = stage_chunk_count(idx);
    let mut handles = [None; STAGE_MAX_CHUNKS];
    for c in 0..count {
        let Some(k) = kept_stage_chunk(idx, c) else { return false; };
        handles[c] = Some(k);
    }
    let tint = draw_tint();
    for c in 0..count {
        if let Some(k) = handles[c] { let _ = draw.kept_model(k, &[], body_sprite(), tint); }
    }
    draw.unlit(true);
    for c in 0..count {
        if let Some(k) = handles[c] { let _ = draw.kept_model(k, &[], EMISSIVE_SPRITE, 0xFFFFFF); }
    }
    draw.unlit(false);
    true
}

// Canonical head slots: main (0), left (1), right (2). Keep model, injury,
// tractor beams, projectile origins, swallowing and head animation in one order.
const LATE_HEAD_POS: [[f32; 3]; 3] = [[0., -32., -23.], [32., -60., -24.], [-22., -65., -40.]];
fn head_model_pos(stage: u8, slot: usize) -> [f32; 3] {
    if stage <= 8 { [0.; 3] } else { LATE_HEAD_POS[slot] }
}
fn head_model_scale(stage: u8) -> f32 { if stage <= 3 { 1. } else if stage <= 8 { 0.7 } else { 3. } }

fn head_render_state(flash:u8, injured:bool) -> (u32,bool) {
    let g = 255u32 - u32::from(flash.min(8))*19;
    (0xFF0000 | (g<<8) | g, !injured)
}
fn draw_stage(draw: &mut dyn BlockEntityDrawContext, stage: u8, tick: f32, heads: &[HeadAnim; 3], anim_offset: [f32; 3], mirror: [f32; 3], flash: [u8;3], injured:u8) {
    let stage = stage.min(STAGE_COUNT - 1);

    if stage <= 8 {
        // 原版 AbstractWitherStormModel.render 顺序：heads → tentacles → renderExtra(base) → scaleMass(mass)。
        // 4-5：GrowingHunchback / Hunchback2_1 单头（scale 0.7）；6-8：Hunchback3_x 单头。
        if stage >= 4 {
            let (tint,lit)=head_render_state(flash[0],injured&1!=0);
            draw_giant_head(draw, tick, [0.0, 0.0, 0.0], 0.7, &heads[0], anim_offset[0], mirror[0], tint, lit);
        }
        if let Some(tc) = tentacles_for(stage) {
            draw_tentacles(draw, tick * 1.5, tc);
        }
        // 原版 createBaseMesh 标志：0-3 三头小骷髅；4-5 右+左；6-8 无（Hunchback3 全 false）。
        let (center_h, right_h, left_h) = match stage {
            0..=3 => (true, true, true),
            4 => (false, true, true),   // GrowingHunchback: createBaseMesh(false,true,true)
            5 => (false, true, false),  // Hunchback2_1: createBaseMesh(false,true,false)
            _ => (false, false, false), // Hunchback3_x: 全 false
        };
        draw_base(draw, tick, heads, center_h, right_h, left_h, stage <= 5, stage <= 4);
        let mass_idx = logic::mass_model_index(stage);
        if let Some(mi) = mass_idx {
            let scale = if stage >= 4 && stage <= 5 { 1.001 } else { 1.0 };
            let rot_x = if stage >= 6 { 20.0 } else { 0.0 };
            draw.push();
            if rot_x != 0.0 { draw.rotate_about([1.0, 0.0, 0.0], rot_x, [0.0; 3]); }
            draw.scale([scale, scale, scale]);
            if !draw_stage_mass_kept(draw, mi) {
                let part = baked_stage(mi);
                draw.model_part(part, body_sprite(), draw_tint());
                draw.unlit(true);
                draw.model_part(part, EMISSIVE_SPRITE, 0xFFFFFF);
                draw.unlit(false);
            }
            draw.pop();
        }
    } else {
        // 9+：原版 ThreeHeadedWitherStormModel：先画三巨头，再触手，最后 scaleMass(10) 画质量体。
        // 原版阶段 13（phase 6 前半段，consumed < 466100）只启用主头（areOtherHeadsDisabled）。
        // Preserve source draw order: right, main, left. Slot IDs match server masks.
        for k in [2usize, 0, 1] {
            if k >= active_head_slots(stage) { continue; }
            let (tint,lit)=head_render_state(flash[k],injured&(1<<k)!=0);
            draw_giant_head(draw, tick, head_model_pos(stage, k), head_model_scale(stage), &heads[k], anim_offset[k], mirror[k], tint, lit);
        }
        if let Some(tc) = tentacles_for(stage) {
            draw_tentacles(draw, tick * 1.5, tc);
        }
        // 原版 fetchModel 映射：
        // 9 destroyer → 10 intermediateEvolvedDestroyer → 11 evolvedDestroyer →
        // 12 intermediateDevourer → 13 dismantled → 14 intermediateEvolvedDevourer →
        // 15 evolvedDevourer → 16 torn。
        let mass_idx = logic::mass_model_index(stage).expect("late stage has mass");
        draw.push();
        draw.scale([10.0, 10.0, 10.0]);
        if !draw_stage_mass_kept(draw, mass_idx) {
            let part = baked_stage(mass_idx);
            draw.model_part(part, body_sprite(), draw_tint());
            draw.unlit(true);
            draw.model_part(part, EMISSIVE_SPRITE, 0xFFFFFF);
            draw.unlit(false);
        }
        draw.pop();
    }
}


/// 原版 debris_ring.png 的 4×4 平均色/透明度采样（RGBA，完全来自原贴图）。
/// 块实体绘制路径会把顶点 alpha 强制成 0xFF，无法表现原版 RenderType.entityTranslucent
/// 的半透明烟雾；改用 submit_custom_geometry 的 WorldQuad（无贴图、带 alpha 混合、
/// 不写深度、双面）按原版 6 组圆台环逐片铺色，恢复原版半透明碎屑云带观感。
const RING_TEX_GRID: [[u32; 4]; 4] = [
    [0xA100A110, 0x9D009D10, 0x92009212, 0x8E008E12],
    [0x2500286B, 0x25002869, 0x2500276B, 0x2500276F],
    [0x24002877, 0x25002979, 0x24002671, 0x24002778],
    [0x7E007E15, 0x84008414, 0x84008415, 0x73007318],
];

fn submit_world_debris_rings(host: &dyn ClientHost, view: &WorldRenderView, draw: &mut dyn WorldDrawContext) {
    let visual=cave_audio::visual();
    if !visual.rings_enabled(){return}
    // (segments, bottomRadius, topRadius, y, topY, speedModifier(rad/tick), clockwise, phaseReq)
    let rings: [(u32, f32, f32, f32, f32, f32, bool, u8); 6] = [
        (12, 100.0, 60.0, 30.0, 55.0, 0.020, true, 4),
        (18, 160.0, 120.0, 10.0, 60.0, 0.005, false, 4),
        (18, 180.0, 100.0, 30.0, 90.0, 0.001, true, 4),
        (18, 130.0, 50.0, 80.0, 90.0, 0.008, false, 4),
        (24, 240.0, 200.0, 0.0, 40.0, 0.002, true, 6),
        (24, 250.0, 210.0, -30.0, -20.0, 0.001, true, 6),
    ];
    let states: Vec<(u32, u8, f32)> = lock(&CLIENT_STORMS).iter().map(|(id, st)| (*id, st.stage, if st.flags & 2 != 0 { logic::collapse_pose(st.collapse_tick).2 } else { 1.0 })).collect();
    let camera = view.camera;
    let now=CLIENT_TICK.load(std::sync::atomic::Ordering::Relaxed);
    if states.is_empty()&&!ambience::needs_camera(now){return}
    let dim=host.camera().map(|c|c.dimension);
    let roots=dim.as_deref().map(|d|ambience::ring_roots(d,now,camera)).unwrap_or_default();
    let mut drawn=std::collections::HashSet::new();
    let mut storms:Vec<([f64;3],u8,f32)>=Vec::new();
    for (sid,stage,opacity) in states{
        let Some(ent)=host.entity(sid)else{continue};
        if ent.kind(host).is_none_or(|k|k.id(host)!="wither_storm:wither_storm"){continue}
        if dim.as_deref().is_some_and(|d|ent.level(host).is_none_or(|l|l.dimension_id()!=d)){continue}
        if roots.iter().any(|r|r.id==sid&&ent.known_uuid(host).is_some_and(|u|u!=r.uuid)){continue}
        let Some(pos)=ent.position(host).filter(|p|p.iter().all(|v|v.is_finite()))else{continue};
        drawn.insert(sid);storms.push((pos,stage,opacity));
    }
    // If tracking has dropped the body, the existing authenticated snapshot
    // still gives us its real root position. Never duplicate a live ring or
    // draw a snapshot over a reused ID with a different entity identity.
    for root in roots{
        if drawn.contains(&root.id){continue}
        let pos=if let Some(ent)=host.entity(root.id){
            if ent.kind(host).is_none_or(|k|k.id(host)!="wither_storm:wither_storm")||ent.known_uuid(host)!=Some(root.uuid){continue}
            ent.position(host).filter(|p|p.iter().all(|v|v.is_finite())).unwrap_or(root.pos)
        }else{root.pos};
        storms.push((pos,root.stage,1.));
    }
    if storms.is_empty(){return}
    let tick = view.game_time as f64 + view.partial_tick as f64;
    for (pos, stage, opacity) in storms {
        if opacity < 0.01 { continue; }
        let phase = STAGE_PHASE[stage.min(16) as usize];
        if !visual.rings_for_phase(phase) { continue; }
        let dx = camera[0] - pos[0];
        let dy = camera[1] - pos[1];
        let dz = camera[2] - pos[2];
        let distance = (dx * dx + dy * dy + dz * dz).sqrt();
        // 原版 AbstractWitherStormRenderer.renderDebrisRings：
        // baseAlpha = clamp((400 - distance) * 0.005, 0.2, 0.5)。
        let base_alpha = ((400.0 - distance) * 0.005).clamp(0.2, 0.5) * opacity as f64;
        if base_alpha < 0.01 { continue; }
        // Prefer the real original 256x256 debris texture, preserving every
        // alpha pixel, stippled cloud and faded edge. One actual quad per
        // original ring sector, not a stack of flat-colour bands.
        let pipeline=*lock(&RING_PIPELINE);
        let mut textured:Vec<PipelineQuad>=Vec::with_capacity(114);
        let mut fallback:Vec<WorldQuad>=Vec::new();
        for &(segments,bot,top,y,top_y,speed,clockwise,req) in &rings{
            if phase<req{continue}
            let spin=tick*speed as f64*if clockwise{1.0}else{-1.0};
            let theta=std::f64::consts::TAU/segments as f64;
            let point=|angle:f64,v:f64|-> [f64;3]{
                let rad=bot as f64+(top-bot)as f64*v;let yy=y as f64+(top_y-y)as f64*v;
                [pos[0]+angle.cos()*rad,pos[1]+yy,pos[2]+angle.sin()*rad]
            };
            let alpha=(base_alpha*255.).round().clamp(0.,255.)as u32;
            for i in 0..segments{
                let a1=theta*i as f64+spin;let a2=a1+theta;
                textured.push(PipelineQuad::spanning([point(a1,1.),point(a1,0.),point(a2,0.),point(a2,1.)],(alpha<<24)|0xffffff));
            }
        }
        if let Some(p)=pipeline{
            if !textured.is_empty()&&draw.pipeline_quads(p,&textured).is_ok(){continue}
        }
        // Optional pipeline unavailable on an older GPU/atlas: sample the
        // original texture into distinct circumferential pieces, no overdraw.
        for &(segments,bot,top,y,top_y,speed,clockwise,req) in &rings{
            if phase<req{continue}
            let spin=tick*speed as f64*if clockwise{1.0}else{-1.0};
            let theta=std::f64::consts::TAU/segments as f64;
            let point=|angle:f64,v:f64|-> [f64;3]{
                let rad=bot as f64+(top-bot)as f64*v;let yy=y as f64+(top_y-y)as f64*v;
                [pos[0]+angle.cos()*rad,pos[1]+yy,pos[2]+angle.sin()*rad]
            };
            for i in 0..segments{for gx in 0..2usize{for gy in 0..4usize{
                let a1=theta*(i as f64+gx as f64/2.)+spin;let a2=a1+theta/2.;
                let v0=gy as f64/4.;let v1=(gy+1)as f64/4.;
                let row=RING_TEX_GRID[gy];let color=logic::ring_band_color([row[gx*2],row[gx*2+1],row[gx*2],row[gx*2+1]],base_alpha);
                if color>>24<2{continue}
                fallback.push(WorldQuad::new([point(a1,v1),point(a1,v0),point(a2,v0),point(a2,v1)],color,WorldDepth::Tested));
            }}}
        }
        if !fallback.is_empty(){let _=draw.quads(&fallback);}
    }
}

/// 原版半透明紫色牵引光束：恢复各头完整锥形表面，深度检测；镜头处于锥内时适度淡化，避免整屏紫色。
fn submit_world_tractor_beams(host: &dyn ClientHost, view: &WorldRenderView, draw: &mut dyn WorldDrawContext) {
    let storms: Vec<(u32, ClientStorm)> = lock(&CLIENT_STORMS).iter().map(|(id,s)|(*id,*s)).collect();
    if storms.is_empty() { return; }
    let camera = view.camera;
    let mut quads: Vec<WorldQuad> = Vec::with_capacity(256);
    for (sid, state) in storms {
        let ClientStorm{stage,target,injured,flags,heads,..}=state;
        let phase = STAGE_PHASE[stage.min(16) as usize];
        if phase <= 1 || flags & 3 != 0 { continue; }
        let Some(ent) = host.entity(sid) else { continue; };
        let Some(pos) = ent.position(host) else { continue; };
        let body_yaw = ent.rotation(host).map(|r| r[0] as f64).unwrap_or(0.0);
        let anchors = head_anchors(pos, body_yaw, stage);
        let single = stage <= 8;
        let only_main = single || stage == 13;
        let count = if only_main { 1 } else { 3 };
        let scale: f64 = head_model_scale(stage) as f64;
        let cam_dist = ((camera[0]-pos[0]).powi(2) + (camera[1]-pos[1]).powi(2) + (camera[2]-pos[2]).powi(2)).sqrt();
        // 原版 getDistanceLerp：clamp((distance - 200 * renderDistance) * 0.005, 0, 1)，
        // 以常见 12 区块视距折算，光束末端 alpha = 0.5 * (1 - distLerp)。
        let dist_lerp = ((cam_dist - 150.0) * 0.005).clamp(0.0, 1.0);
        let start_alpha = 0.5f64;
        let end_alpha = 0.5 * (1.0 - dist_lerp);
        let rgb = (128u32 << 16) | (77u32 << 8) | 204u32;
        for hi in 0..count.min(anchors.len()) {
            if injured & (1u8 << hi) != 0 { continue; }
            let (tp,cutoff)=match heads {
                Some(slots)=>{let Some(h)=slots[hi] else {continue};(h.target,h.cutoff.map(f64::from))},
                None=>{let Some(tp)=target else {continue};(tp,None)},
            };
            let tp64=tp.map(f64::from);
            let anchor = anchors[hi];
            let v = [tp64[0]-anchor[0], tp64[1]-anchor[1], tp64[2]-anchor[2]];
            let vl = (v[0]*v[0] + v[1]*v[1] + v[2]*v[2]).sqrt();
            if !vl.is_finite() || vl < 1e-4 { continue; }
            let dir = [v[0]/vl, v[1]/vl, v[2]/vl];
            // 恢复原版比例。分体仍沿其服务端实际截断的吸引射线绘制。
            let fragment=flags & FRAGMENT_SYNC != 0;
            let (full_len, start_half, end_half) = logic::tractor_visual_profile(scale, fragment.then_some(FRAGMENT_BEAM_LEN));
            // Old fragment packets contain a clipped endpoint only; new
            // packets retain the full target and separately carry its cut.
            let cutoff=if fragment&&heads.is_none(){Some(vl.min(FRAGMENT_BEAM_LEN))}else{cutoff};
            let (max_len,end_half)=logic::truncate_visual_beam(full_len,start_half,end_half,cutoff);
            if max_len < 0.01 { continue; }
            let eye_factor = logic::tractor_view_opacity(camera, anchor, dir, max_len, start_half, end_half);
            let start:[f64;3] = std::array::from_fn(|i|anchor[i]+dir[i]*logic::TRACTOR_START);
            let Some((side,up2))=logic::tractor_axes(dir)else{continue};
            let segments = 16usize;
            for seg in 0..segments {
                let t0 = seg as f64 / segments as f64;
                let t1 = (seg as f64 + 1.0) / segments as f64;
                let a = (start_alpha + (end_alpha - start_alpha) * ((t0 + t1) * 0.5)) * eye_factor;
                let a8 = (a * 255.0).round().clamp(0.0, 255.0) as u32;
                if a8 == 0 { continue; }
                let color = (a8 << 24) | rgb;
                let c0 = [start[0]+dir[0]*max_len*t0, start[1]+dir[1]*max_len*t0, start[2]+dir[2]*max_len*t0];
                let c1 = [start[0]+dir[0]*max_len*t1, start[1]+dir[1]*max_len*t1, start[2]+dir[2]*max_len*t1];
                let r0 = start_half + (end_half - start_half) * t0;
                let r1 = start_half + (end_half - start_half) * t1;
                let add = |c: [f64; 3], a: [f64; 3], b: [f64; 3], sa: f64, sb: f64| -> [f64; 3] {
                    [c[0]+a[0]*sa+b[0]*sb, c[1]+a[1]*sa+b[1]*sb, c[2]+a[2]*sa+b[2]*sb]
                };
                let faces = [
                    // +side / -side 面（宽沿 up2）
                    [add(c0, side, up2, r0, r0), add(c0, side, up2, r0, -r0), add(c1, side, up2, r1, -r1), add(c1, side, up2, r1, r1)],
                    [add(c0, side, up2, -r0, -r0), add(c0, side, up2, -r0, r0), add(c1, side, up2, -r1, r1), add(c1, side, up2, -r1, -r1)],
                    // +up2 / -up2 面（宽沿 side）
                    [add(c0, up2, side, r0, -r0), add(c0, up2, side, r0, r0), add(c1, up2, side, r1, r1), add(c1, up2, side, r1, -r1)],
                    [add(c0, up2, side, -r0, r0), add(c0, up2, side, -r0, -r0), add(c1, up2, side, -r1, -r1), add(c1, up2, side, -r1, r1)],
                ];
                for q in faces {
                    quads.push(WorldQuad::new(q, color, WorldDepth::Tested));
                }
            }
        }
    }
    if !quads.is_empty() {
        let _ = draw.quads(&quads);
    }
}

/// 旧版不透明 kept_model 环（保留函数仅作回退参考，不再在 StormRenderer 中调用）。
#[allow(dead_code)]
fn draw_debris_rings(draw: &mut dyn BlockEntityDrawContext, tick: f32, phase: u8) {
    if phase < 4 { return; }
    // (segments, bottomRadius, topRadius, y, +height, speedModifier(rad/tick), clockwise, phaseReq)
    let rings: [(u32, f32, f32, f32, f32, f32, bool, u8); 6] = [
        (12, 100.0, 60.0, 30.0, 25.0, 0.020, true, 4),
        (18, 160.0, 120.0, 10.0, 50.0, 0.005, false, 4),
        (18, 180.0, 100.0, 30.0, 60.0, 0.001, true, 4),
        (18, 130.0, 50.0, 80.0, 10.0, 0.008, false, 4),
        (24, 240.0, 200.0, 0.0, 40.0, 0.002, true, 6),
        (24, 250.0, 210.0, -30.0, 10.0, 0.001, true, 6),
    ];
    let uv = [0.0f32, 0.0, 16.0, 16.0];
    let tint = 0x7C6C9C;
    let tick64 = tick as f64;
    draw.unlit(false);
    for (idx, (segments, bot, top, y, top_y, speed, clockwise, req)) in rings.into_iter().enumerate() {
        if phase < req { continue; }
        let spin = tick64 * speed as f64 * if clockwise { 1.0 } else { -1.0 };
        if let Some(k) = kept_ring(idx) {
            // rotate_about 为绕 +Y 逆时针；模型角按 atan2(z,x) 递增，因此取负号才能与原版 spin 同向。
            draw.push();
            draw.rotate_about([0.0, 1.0, 0.0], -(spin.to_degrees()) as f32, [0.0; 3]);
            let _ = draw.kept_model(k, &[], DEBRIS_RING_SPRITE, tint);
            draw.pop();
            continue;
        }
        let theta = std::f64::consts::PI * 2.0 / segments as f64;
        for i in 0..segments {
            let a1 = theta * i as f64 + spin;
            let a2 = theta * (i as f64 + 1.0) + spin;
            let (s1, c1) = a1.sin_cos();
            let (s2, c2) = a2.sin_cos();
            let corners = [
                [c1 as f32 * bot, y, s1 as f32 * bot],
                [c1 as f32 * top, top_y, s1 as f32 * top],
                [c2 as f32 * top, top_y, s2 as f32 * top],
                [c2 as f32 * bot, y, s2 as f32 * bot],
            ];
            let _ = draw.quad(DEBRIS_RING_SPRITE, corners, uv, tint);
            let rev = [corners[3], corners[2], corners[1], corners[0]];
            let _ = draw.quad(DEBRIS_RING_SPRITE, rev, uv, tint);
        }
    }
}

/// 原版 HeadModel.renderTractorBeam：从每个头部的嘴部沿 -X 射出紫色牵引光束（世界空间，未乘模型缩放）。
/// 原版用半透明无贴图 RenderType，这里用窄四棱锥亮紫色面片近似，避免不透明宽面片遮挡视野。
fn draw_tractor_beams(
    draw: &mut dyn BlockEntityDrawContext,
    body_yaw: f32,
    stage: u8,
    heads: &[HeadAnim; 3],
    injured: u8,
) {
    let phase = STAGE_PHASE[stage.min(16) as usize];
    let single = stage <= 8;
    let only_main = single || stage == 13;
    // 原版各模型 headScale：phase0-2 单头 1.0；phase2-3 GrowingHunchback/Pregnant 0.7；phase4-7 三头 3.0。
    let scale = if single { if stage <= 3 { 1.0f32 } else { 0.7f32 } } else { 3.0f32 };
    let y_off = if single { 34.0f32 } else { 8.0f32 };
    let piv_x = if single { -19.0f32 } else { -4.0f32 };
    let piv_y = if single { 1.85f32 } else { 0.325f32 };
    // (head key, HeadModel.head PartPose 位置)

    let count = if only_main { 1 } else { 3 };
    // 原版 HeadModel.renderTractorBeam：顶点 x=-tractorBeamDistance(-90)，半宽从 startSize(0.1)
    // 线性扩展到 endSize(5.0)，这些值位于 headScale 缩放后的局部空间（3 倍 → 世界长 270 格、末端半宽 15 格）。
    let distance = 90.0f32;
    let start_half = 0.1f32;
    let end_half = 5.0f32;
    let uv = [0.0f32, 0.0, 16.0, 16.0];
    let tint = 0x804DCC; // 原版 ColorSet.DEFAULT.tractorBeamColor = (128,77,204)
    for i in 0..count {
        if injured & (1 << i) != 0 { continue; }
        let (key, pos) = (i, head_model_pos(stage,i));
        if !single && phase < 4 && key != 0 { continue; }
        let h = &heads[key];
        let roll_deg = h.roll().to_degrees();
        let yrot_deg = (std::f32::consts::PI + h.yaw).to_degrees();
        let xrot_deg = (-h.pitch).to_degrees();
        draw.push();
        draw.rotate_about([0.0, 1.0, 0.0], -body_yaw, [0.0; 3]);
        // 原版 renderTractorBeam 的坐标翻转让光束落在模型口部；再按 headScale 缩放。
        draw.translate([
            pos[0] / 8.0 * scale,
            -(pos[1] - y_off) / 8.0 * scale,
            -pos[2] / 8.0 * scale,
        ]);
        draw.scale([scale, scale, scale]);
        draw.rotate_about([0.0, 0.0, 1.0], -roll_deg, [0.0; 3]);
        draw.rotate_about([0.0, 1.0, 0.0], -(yrot_deg + 90.0), [0.0; 3]);
        draw.rotate_about([1.0, 0.0, 0.0], -xrot_deg, [0.0; 3]);
        draw.translate([piv_x / 8.0 * scale, piv_y / 8.0 * scale, 0.0]);

        // 原版 quad 顶点直接位于已 scale 的局部空间，不做 /scale 归一化。
        let s = start_half;
        let e = end_half;
        let d = distance;
        let an = [0.0f32, s, s];
        let bn = [0.0f32, s, -s];
        let cn = [0.0f32, -s, -s];
        let dn = [0.0f32, -s, s];
        let af = [-d, e, e];
        let bf = [-d, e, -e];
        let cf = [-d, -e, -e];
        let df = [-d, -e, e];
        let sides = [
            [an, af, bf, bn],
            [bn, bf, cf, cn],
            [cn, cf, df, dn],
            [dn, df, af, an],
        ];
        draw.unlit(true);
        for q in sides {
            let _ = draw.quad(BEAM_SPRITE, q, uv, tint);
            let rev = [q[3], q[2], q[1], q[0]];
            let _ = draw.quad(BEAM_SPRITE, rev, uv, tint);
        }
        draw.unlit(false);
        draw.pop();
    }
}

/// One data-declared, silent, noninteractive visual anchor carries the actual shape of each cluster.
struct FlightClusterRenderer;
impl EntityRenderer for FlightClusterRenderer {
    fn submit(&self,entity:&EntityRenderState,draw:&mut dyn BlockEntityDrawContext)->Result<(),String>{
        if !cave_audio::visual().clusters{return Ok(())}
        let Some(shape)=lock(&CLIENT_CLUSTER_SHAPES).get(&entity.id).map(|(shape,_)|shape.clone())else{return Ok(());};
        // One rigid-body pose, with a shared state palette. Each block is drawn with its precise
        // original state and vanilla baked model, rather than a made-up cube or a single sample.
        let properties:Vec<Vec<(&str,&str)>>=shape.palette.iter().map(|(_,p)|p.iter().map(|(k,v)|(k.as_str(),v.as_str())).collect()).collect();
        draw.push();
        draw.rotate_about([0.,1.,0.],entity.yaw,[0.;3]);
        draw.rotate_about([1.,0.,0.],entity.pitch,[0.;3]);
        for (p,i) in &shape.voxels{
            let j=*i as usize;
            if let (Some((key,_)),Some(props))=(shape.palette.get(j),properties.get(j)){
                draw.push();draw.translate(p.map(|v|v as f32-0.5));
                let _=draw.block(*key,props);
                draw.pop();
            }
        }
        draw.pop();Ok(())
    }
}
fn handle_cluster_shape(msg:String,context:&mut dyn IPayloadContext)->Result<(),String>{
    use std::hash::{Hash,Hasher};
    let now=CLIENT_TICK.load(std::sync::atomic::Ordering::Relaxed);
    let Some(id)=msg.split('|').next().and_then(|v|v.parse::<u32>().ok())else{return Ok(());};
    let mut h=std::collections::hash_map::DefaultHasher::new();msg.hash(&mut h);let signature=h.finish();
    {
        let mut models=lock(&CLIENT_CLUSTER_SHAPES);
        if let Some((old,last))=models.get_mut(&id){
            if old.signature==signature{*last=now;return Ok(());}
        }
        if models.len()>=128&&!models.contains_key(&id){
            if let Some(oldest)=models.iter().min_by_key(|(_,(_,t))|*t).map(|(id,_)|*id){models.remove(&oldest);}
        }
    }
    let Some((id,parsed))=logic::cluster_shape::decode(&msg)else{return Ok(());};
    let Ok(host)=context.client_host() else{return Ok(());};
    let mut palette=Vec::with_capacity(parsed.palette.len());
    for entry in parsed.palette {
        let mut it=entry.split(',');
        let Some(key)=it.next().and_then(|name|host.block_key(name))else{return Ok(());};
        let mut properties=Vec::new();
        for kv in it{let Some((k,v))=kv.split_once('=')else{return Ok(());};properties.push((k.to_string(),v.to_string()));}
        palette.push((key,properties));
    }
    lock(&CLIENT_CLUSTER_SHAPES).insert(id,(std::sync::Arc::new(ClientClusterShape{palette,voxels:parsed.voxels,signature}),now));
    Ok(())
}
fn send_cluster_shape(host:&mut dyn ServerHost,level:LevelRef,wire:&String){
    if let Some(token)=lock(&CLUSTER_SHAPE_TOKEN).clone(){
        for p in level.online_players(host).unwrap_or_default(){let _=token.send(host,p,wire);}
    }
}
fn sync_cluster_shapes(host:&mut dyn ServerHost,now:u64){
    if now%60!=0{return;}
    let ids:std::collections::HashSet<_>=lock(&CLUSTERS).keys().copied().collect();
    let entries:Vec<_>={
        let mut wires=lock(&CLUSTER_SHAPE_WIRES);wires.retain(|id,_|ids.contains(id));wires.iter().map(|(&id,w)|(id,w.clone())).collect()
    };
    for (id,wire) in entries{if let Some(level)=host.entity(id).and_then(|e|e.level(host)){send_cluster_shape(host,level,&wire);}}
}
fn cluster_shape_from_states(host:&dyn ServerHost,center:[f64;3],blocks:&[([i32;3],BlockState)])->Option<logic::cluster_shape::Shape>{
    let base=center.map(|v|v.floor()as i32);
    let mut shape=Vec::with_capacity(blocks.len());
    let metadata=host.block_states();
    for (p,state) in blocks{
        let relative:[i32;3]=std::array::from_fn(|i|p[i]-base[i]);
        if relative.iter().any(|x|!(-32..=32).contains(x)){return None;}
        let mut key=metadata.name(state.block()).ok()?.to_string();
        state.visit_properties(&metadata,|k,v|{key.push(',');key.push_str(k);key.push('=');key.push_str(v);}).ok()?;
        shape.push((relative.map(|v|v as i16),key));
    }
    logic::cluster_shape::from_blocks(shape)
}

struct BowelsDefenderRenderer;
impl EntityRenderer for BowelsDefenderRenderer {
    fn submit(&self,entity:&EntityRenderState,draw:&mut dyn BlockEntityDrawContext)->Result<(),String>{
        let tint=if entity.living.is_some_and(|l|l.has_red_overlay){0xFF7777}else{0xFFFFFF};
        let old_tint=DRAW_TINT.swap(tint,std::sync::atomic::Ordering::Relaxed);
        let old_sprite=DRAW_SPRITE.swap(0,std::sync::atomic::Ordering::Relaxed);
        let curve=logic::defender_curve(entity.pitch);
        let lengths=[12.,11.,10.,9.,8.,6.];
        draw.push();
        draw.rotate_about([0.,1.,0.],-entity.yaw,[0.;3]);
        // Use a constant UV span, scaling the boxes to the shared joint distances.
        for i in 0..logic::DEFENDER_SEGMENTS{
            let a=curve[i];let b=curve[i+1];let (dz,dy)=(b[0]-a[0],b[1]-a[1]);
            let len=logic::hypot2(dy,dz) as f32;
            if len<0.001{continue}
            draw.push();
            draw.translate([0.,a[1] as f32,a[0] as f32]);
            draw.rotate_about([1.,0.,0.],dy.atan2(-dz).to_degrees() as f32,[0.;3]);
            draw.scale([1.,1.,len*16./lengths[i]]);
            draw_tentacle_box(draw,i,lengths[i]);
            draw.pop();
        }
        draw.pop();
        DRAW_TINT.store(old_tint,std::sync::atomic::Ordering::Relaxed);
        DRAW_SPRITE.store(old_sprite,std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }
}
// The collision helpers are normal server entities but are drawn by the root's renderer.
struct BowelsDefenderPartRenderer;
impl EntityRenderer for BowelsDefenderPartRenderer{
    fn submit(&self,_:&EntityRenderState,_:&mut dyn BlockEntityDrawContext)->Result<(),String>{Ok(())}
}

struct StormRenderer;

impl EntityRenderer for StormRenderer {
    fn submit(
        &self,
        entity: &EntityRenderState,
        draw: &mut dyn BlockEntityDrawContext,
    ) -> Result<(), String> {
        // 刚进存档时服务端还没 sync 到实际阶段前不要拿默认 stage0 冒充实体渲染，
        // 否则读档后会先闪成第一形态再跳到当前阶段。
        let Some(state) = lock(&CLIENT_STORMS).get(&entity.id).copied() else {
            return Ok(());
        };
        let tick = entity.age + entity.partial;
        // 原版靠 hurt_overlay / invulnerable / exploding 贴图做的状态反馈，这里用整体染色近似。
        let flicker = ((tick * 0.9).sin() * 0.5 + 0.5) as f32;
        let tint: u32 = if state.hurt > 0 {
            // 受击：红白闪烁。
            let g = (0x50 as f32 + 0x60 as f32 * flicker) as u32;
            0xFF0000 | (g << 8) | (g << 16)
        } else if state.flags & 1 != 0 {
            // 成形无敌：原版交替使用 invulnerable 贴图与本体贴图闪烁。
            0xFFFFFF
        } else if state.flags & 64 != 0 {
            // 进化过场：亮紫白脉冲。
            let g = (0x70 as f32 + 0x80 as f32 * flicker) as u32;
            0xC8A0FF | (g << 8) | (g << 16)
        } else if state.flags & 2 != 0 {
            // 拆解/撕裂：橙红灼烧闪烁。
            let g = (0x90 as f32 + 0x50 as f32 * flicker) as u32;
            0xFF0000 | (g << 8) | (0x3C << 16)
        } else {
            0xFFFFFF
        };
        DRAW_TINT.store(tint, std::sync::atomic::Ordering::Relaxed);
        // 原版成形无敌期间按 tick 交替显示 invulnerable 贴图。
        let invul = state.flags & 1 != 0 && ((tick * 0.15) as i32) % 2 == 0;
        DRAW_SPRITE.store(if invul { 1 } else { 0 }, std::sync::atomic::Ordering::Relaxed);
        let heads = step_head_anim(entity.id, &state, tick);
        // 原版各头部 animationOffset：主头 0、右头 100、左头 175。
        let anim_offset = [0.0f32, 175.0, 100.0];
        let phase = STAGE_PHASE[state.stage.min(16) as usize];
        // 原版 renderDebrisClusters / renderDebrisRings 在实体世界位姿（未旋转/未缩放）下绘制，先于风暴本体。
        draw.push();
        if state.flags & 2 == 0 && cave_audio::visual().cloud { draw_debris_cloud(draw, tick, entity.id, phase); }
        // 碎屑环改由 submit_custom_geometry 用半透明 WorldQuad 绘制（见 submit_world_debris_rings）。
        draw.pop();
        // 原版尺寸的牵引光束通过世界半透明几何路径提交，吸附机制不受视觉变化影响。
        // 原版 AbstractWitherStormRenderer 姿态：Ry(180-yBodyRot) * S(-1,-1,1) * S(2) * T(0,-1.501,0)。
        // model_part/kept_model 与 draw.cube 内部都按 16 像素=1 格换算，这里不能再额外乘 1/16。
        draw.push();
        draw.rotate_about([0.0, 1.0, 0.0], 180.0 - entity.yaw, [0.0; 3]);
        let (collapse_scale, roll, _) = if state.flags & 2 != 0 { logic::collapse_pose(state.collapse_tick) } else { (1.0, 0.0, 1.0) };
        if roll != 0.0 { draw.rotate_about([0.0, 0.0, 1.0], roll, [0.0; 3]); }
        draw.scale([-2.0 * collapse_scale, -2.0 * collapse_scale, 2.0 * collapse_scale]);
        draw.translate([0.0, -1.501, 0.0]);
        let h = entity.id.wrapping_mul(2654435761);
        let mirror = [
            if (h >> 3) & 1 == 1 { -1.0 } else { 1.0 },
            if (h >> 7) & 1 == 1 { -1.0 } else { 1.0 },
            if (h >> 11) & 1 == 1 { -1.0 } else { 1.0 },
        ];
        // 吞噬方块动画：被吃掉的方块化作螺旋碎块被吸进风暴体内；进化时形成一阵大漩涡。
        if state.flags & 32 != 0 {
            draw_vortex(draw, tick, state.stage >= 9, 0xFFFFFF, if state.stage >= 9 { 18 } else { 10 });
        }
        if state.flags & 64 != 0 {
            draw_vortex(draw, tick * 1.6, state.stage >= 9, 0xFFFFFF, if state.stage >= 9 { 24 } else { 14 });
        }
        draw_stage(draw, state.stage, tick, &heads, anim_offset, mirror, state.head_flash, state.injured);
        draw.pop();
        Ok(())
    }
}

struct SymbiontRenderer;

fn symbiont_overrides(tick: f32, walk: f32, amp: f32) -> Vec<PartOverride> {
    let a = (walk * 0.6662).sin() * 0.55 * amp;
    let mut out = Vec::with_capacity(8);
    // 原版 HumanoidModel 行走摆动：左腿 root4、右腿 root1、右臂 root2（质量体挂在这些原生部件下）。
    for (idx, sign) in [(4usize, 1.0f32), (1usize, -1.0), (2usize, -0.7)] {
        let part = &SYMBIONT.parts[idx];
        let pose = pose_of(part.offset, [part.rot[0] + a * sign, part.rot[1], part.rot[2]]);
        out.push(PartOverride::new(baked_symbiont().part_index(&format!("root{idx}")).unwrap_or(idx as u32), pose, true));
    }
    // 三条触须：原版 TentacleModel 的轻微正弦摆动。
    for (n, idx) in [18usize, 23, 28].into_iter().enumerate() {
        let part = &SYMBIONT.parts[idx];
        let ph = tick * 0.055 + n as f32 * 1.7;
        let rx = part.rot[0] + (ph.sin() * 0.22 + 0.18);
        let rz = part.rot[2] + (ph * 0.83).cos() * 0.20;
        let pose = pose_of(part.offset, [rx, part.rot[1], rz]);
        out.push(PartOverride::new(baked_symbiont().part_index(&format!("root{idx}")).unwrap_or(idx as u32), pose, true));
    }
    out
}

impl EntityRenderer for SymbiontRenderer {
    fn submit(&self, entity: &EntityRenderState, draw: &mut dyn BlockEntityDrawContext) -> Result<(), String> {
        SYMBIONT_SEEN.store(true, std::sync::atomic::Ordering::Relaxed);
        let tick = entity.age + entity.partial;
        let (yaw, red, walk_pos, walk_speed, death) = match &entity.living {
            Some(l) => (l.body_rot, l.has_red_overlay, l.walk_animation_pos, l.walk_animation_speed, l.death_time),
            None => (entity.yaw, false, 0.0, 0.0, 0.0),
        };
        let tint = if red { 0xFF7070 } else { 0xFFFFFF };
        // 原版 LivingEntityRenderer：Ry(180 - bodyRot) · S(-1.8,-1.8,1.8) · T(0,-1.501,0)。
        draw.push();
        draw.rotate_about([0.0, 1.0, 0.0], 180.0 - yaw, [0.0; 3]);
        draw.scale([-1.8, -1.8, 1.8]);
        draw.translate([0.0, -1.501, 0.0]);
        if death > 0.0 {
            draw.rotate_about([1.0, 0.0, 0.0], (-death * 1.2).to_degrees().min(85.0), [0.0; 3]);
        }
        let parts = symbiont_overrides(tick, walk_pos, (walk_speed * 1.8).min(1.8));
        if let Some(k) = kept_symbiont() {
            draw.kept_model(k, &parts, SYMBIONT_SPRITE, tint);
            draw.unlit(true);
            draw.kept_model(k, &parts, SYMBIONT_EMISSIVE_SPRITE, 0xFFFFFF);
            draw.unlit(false);
        } else {
            let model = baked_symbiont();
            draw.model_part(model, SYMBIONT_SPRITE, tint);
            draw.model_part(model, SYMBIONT_EMISSIVE_SPRITE, 0xFFFFFF);
        }
        draw.pop();
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// 服务端阶段推进 / 方块吞噬 / Boss 血条
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct HeadRay {
    target: [f64;3],
    beam: logic::Beam,
    solid: Option<[i32;3]>,
    cutoff: Option<f64>,
    yaw: f32,
    pitch: f32,
}
struct ServerStorm {
    stage: u8,
    age: u64,
    bar_id: String,
    last_hp: f32,
    dimension: String,
    look_yaw: f32,
    look_pitch: f32,
    consumed: u64,
    tagged_consumed: u64,
    final_torn: bool,
    dying: bool,
    death_ticks: u64,
    recovery_ticks: u32,
    resummon_grace: u32,
    lethal_pending: bool,
    core_id: Option<u32>,
    /// 受击闪红剩余 tick，随状态同步给客户端。
    hurt: u8,
    /// 腹腔核心上一次记录的 HP，用于播放开裂/受击音效。
    core_hp: f32,
    /// 咆哮剩余 tick（驱动原版 mouthAnim）。
    head_roar: [u16;3],
    /// 距离下一次咆哮的 tick。
    next_roar: u16,
    /// 咬合剩余 tick（驱动原版 biting 张嘴）。
    head_bite: [u8;3],
    /// 吞噬方块动画剩余 tick。
    eat_anim: u8,
    /// 进化过场剩余 tick。
    evolve_anim: u8,
    /// 原版飞行速度积分（水平/竖直）。
    vx: f64,
    vy: f64,
    vz: f64,
    /// 当前主目标与静止判定（原版 UltimateTargetManager.isTargetStationary 近似）。
    target_id: Option<u32>,
    last_target_pos: Option<[f64; 3]>,
    head_rays: [Option<HeadRay>;3],
    beam_contacts: Vec<(EntityRef,u128)>,
    head_ray_stage: u8,
    chase: chase::Chase,
    /// 原版 phase7 的腹腔洞口：持命令方块工具 6~10 分钟后打开（或 consumed 达最终阈值自动撕开）。
    hole_open: bool,
    hole_timer: u32,
    hole_need: u32,
    /// 头颅齐射冷却。
    shot_cd: u16,
    /// 原版 HeadManager：每个头的受伤剩余、受击计数、所需次数、受击冷却、咆哮冷却。
    head_injury: [u16; 3],
    head_hits: [u8; 3],
    head_need: [u8; 3],
    head_atk_cd: [u16; 3],
    head_roar_cd: [u16; 3],
    /// 每个头下一次沿牵引光束吸取方块的倒计时（原版 WitherStormHead.nextClusterPickup）。
    pickup_cd: [u16; 3],
    /// 镜头震动剩余 tick（原版 ShakeScreenMessage，20 tick）。
    shake: u8,
}

static STORMS: LazyLock<Mutex<HashMap<u32, ServerStorm>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// 每个风暴最近一次测得的地表高度：(采样 age, 最高固体 y)。供飞行悬停与腐化采样复用，避免每 tick 逐列下扫。
static GROUND_CACHE: LazyLock<Mutex<HashMap<u32, (u64, i32)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// 用一次引擎侧方块射线取一列的最高固体方块 y（替代逐格 level.block 下扫）。
fn column_top_solid(host: &mut dyn ServerHost, level: LevelRef, cx: i32, y_start: i32, cz: i32, skip_leaves: bool) -> i32 {
    let Some(hit) = level.clip(
        host,
        [cx as f64 + 0.5, y_start as f64 + 1.0, cz as f64 + 0.5],
        [cx as f64 + 0.5, -64.0, cz as f64 + 0.5],
        ClipBlock::Collider,
        ClipFluid::None,
    ) else { return -1; };
    if hit.miss || hit.world_border || hit.block[1] <= -64 { return -1; }
    let mut y = hit.block[1];
    if skip_leaves {
        if let Some(k) = level.block(host, [cx, y, cz]) {
            if k.id(host).contains("leaves") { y -= 1; }
        }
    }
    if y < -64 { -1 } else { y }
}
/// 被点燃的超级 TNT / 最终炸弹队列：([x,y,z], 是否最终炸弹)。
static PENDING_BLASTS: LazyLock<Mutex<Vec<(String, [i32; 3], bool)>>> = LazyLock::new(|| Mutex::new(Vec::new()));
/// A primed bomb is a tagged block display, separate from the placed block and from debris.
/// Remaining fuse is checkpointed on the entity so chunk unload / restart can resume it.
static PRIMED_BOMBS: LazyLock<Mutex<HashMap<u32, logic::BombFuse>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
const BOMB_TAG: &str = "ws_bomb_fuse";
const BOMB_TIME_PREFIX: &str = "ws_bomb_ticks_";
const BOMB_FORMIDI_TAG: &str = "ws_bomb_formidi";
const MAX_PRIMED_BOMBS: usize = 64;
// Cosmetic pieces from the storm's mass are separate from real consumed blocks and loot.
const BOMB_MASS_TAG: &str = "ws_bomb_mass_visual";
const MAX_MASS_DEBRIS: usize = 48;
#[derive(Clone, Copy)]
struct MassDebris { velocity: [f64;3], age: u16 }
static MASS_DEBRIS: LazyLock<Mutex<HashMap<u32, MassDebris>>> = LazyLock::new(||Mutex::new(HashMap::new()));
static BOMB_SHOCKS: LazyLock<Mutex<Vec<(String,[f64;3],u8)>>> = LazyLock::new(||Mutex::new(Vec::new()));

/// 祭坛召唤时落点那个骷髅（事件触发时方块还没写入，下一 tick 再清掉，顺带消耗手里的头颅）。
static PENDING_ALTAR_CLEAR: LazyLock<Mutex<Vec<(String, [i32; 3])>>> = LazyLock::new(|| Mutex::new(Vec::new()));
/// 超级信标/辅助信标的剩余冷却 tick，按方块坐标记录。
// Observed real loaded native beacon block entities, dimension-scoped.
// Rebuilt from native ticks after load; no full-world block scan.
#[derive(Clone,Copy)]
struct BeaconNode{level:LevelRef,pos:[i32;3],support:bool,seen:u64}
static BEACON_NODES:LazyLock<Mutex<HashMap<(String,[i32;3]),BeaconNode>>>=LazyLock::new(||Mutex::new(HashMap::new()));
/// 当前被卷进风暴腹腔的玩家实体 id。

/// 世界入口处原版 storm_spawn_platform 小屋：中心落脚点、结构原点、所在维度。
static HUT: Mutex<Option<([i32; 3], [i32; 3], String)>> = Mutex::new(None);
/// 小屋放置尝试次数（地形还没加载好时下一轮再试）。
static HUT_ATTEMPTS: Mutex<u32> = Mutex::new(0);
/// 本进程内这间小屋已经用掉（召唤时破壳）或被拆了：不再自动补建。
static HUT_SEALED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// 风暴小屋分 tick 建造任务（地形检测 -> 清障 -> 铺设），每 tick 最多处理 budget 个方块。
struct HutJob {
    player: PlayerRef,
    dim: String,
    feet: [f64; 3],
    fx: i32,
    fy: i32,
    fz: i32,
    blocks: &'static [[i16; 4]],
    palette: &'static [&'static str],
    size: [i32; 3],
    storm_pos: Vec<[f64; 3]>,
    phase: u8,
    candidate: usize,
    fallback: Option<[i32; 3]>,
    origin: [i32; 3],
    cursor: usize,
    total: usize,
    budget: u32,
    ops: u32,
    placed: u32,
    mark: Option<[i32; 3]>,
    center: [i32; 3],
    stall: u32,
}
struct HutResult {
    center: [i32; 3],
    origin: [i32; 3],
    dim: String,
    mark: Option<[i32; 3]>,
    placed: u32,
}
static HUT_JOB: Mutex<Option<HutJob>> = Mutex::new(None);
/// 玩家持久化数据（PlayerPersisted 子 compound）里记小屋位置用的键。
const HUT_SAVE_KEY: &str = "wither_storm_hut";
/// 小屋模板里命令方块的世界坐标（各生物群系变体的相对位置不同，森林变体没有 structure_block），
/// 用它判断小屋还在不在原地。
static HUT_MARK: Mutex<Option<[i32; 3]>> = Mutex::new(None);
/// 上面这些内存状态属于哪个世界（`Level.world_uid`，随存档的维度文件夹持久化）；
/// 同一进程内切换存档/新开世界时靠它清空旧状态。
static HUT_UID: Mutex<Option<u128>> = Mutex::new(None);
/// 每个玩家的风暴核心召唤冷却（实体 id → 下次可用 tick），防止一次点击重复召唤。
static SUMMON_CD: LazyLock<Mutex<HashMap<u32, u64>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
const SUMMON_CD_TICKS: u64 = 200;
/// 全局召唤节流：同一次点击即便被引擎重复派发，也只会召唤一只。
static LAST_SUMMON: Mutex<u64> = Mutex::new(0);

fn stage_at(host: &dyn Host, id: u32) -> u8 {
    host.entity(id)
        .and_then(|e| e.tags(host))
        .and_then(|tags| tags.iter().find_map(|t| t.strip_prefix("ws_stage_")).and_then(|s| s.parse::<u8>().ok()))
        .unwrap_or_else(|| lock(&STORMS).get(&id).map(|s| s.stage).unwrap_or(0))
}

fn phase_label(stage: u8) -> String {
    format!("阶段 {} · {}", STAGE_PHASE[stage.min(16) as usize], STAGE_NAME[stage.min(16) as usize])
}

fn sync_stage(host: &mut dyn ServerHost, id: u32, stage: u8, level: LevelRef) {
    if let Some(token) = lock(&SYNC_TOKEN).clone() {
        let msg = format!("{id},{stage}");
        if let Some(players) = level.online_players(host) {
            for p in players {
                let _ = token.send(host, p, &msg);
            }
        }
    }
}

fn sync_state(host: &mut dyn ServerHost, id: u32, stage: u8, yaw: f32, pitch: f32, level: LevelRef) {
    let (hurt, flags, injured, shake, target, collapse_tick, rays, mouths, flashes) = {
        let map = lock(&STORMS);
        match map.get(&id) {
            Some(st) => {
                let mut flags = 0u8;
                if st.stage == 0 && st.age < STARTUP_TICKS { flags |= 1; }
                if st.dying { flags |= 2; }
                let mouths=if st.dying {(0,0)} else {head_mouth_masks(stage,st.head_roar,st.head_bite)};
                if st.stage >= 1 && mouths.0 != 0 { flags |= 4; } // legacy roaring
                if mouths.1 != 0 { flags |= 8; } // legacy biting
                if st.stage == 14 || st.stage == 16 || st.dying { flags |= 16; } // 下颚断裂
                if st.eat_anim > 0 { flags |= 32; } // 吞噬方块动画
                if st.evolve_anim > 0 { flags |= 64; } // 进化过场动画
                let mut inj = 0u8;
                for i in 0..active_head_slots(stage) { if st.head_injury[i] > 0 { inj |= 1 << i; } }
                let rays:[Option<HeadRay>;3]=std::array::from_fn(|i| if st.head_ray_stage==stage && head_beam_active(stage,i,st.head_injury[i],st.dying) {st.head_rays[i]} else {None});
                let flashes:[u8;3]=std::array::from_fn(|i| if i<active_head_slots(stage) && !st.dying {head_hit_flash(st.head_atk_cd[i])} else {0});
                (st.hurt, flags, inj, st.shake, st.last_target_pos, st.death_ticks.min(logic::COLLAPSE_TICKS), rays,mouths,flashes)
            }
            None => (0u8, 0u8, 0u8, 0u8, None, 0, [None;3],(0,0),[0;3]),
        }
    };
    if let Some(token) = lock(&SYNC_TOKEN).clone() {
        let mut msg = match target {
            Some(t) => format!("{id},{stage},{yaw:.3},{pitch:.3},{hurt},{flags},{injured},{shake},{:.2},{:.2},{:.2},1,{collapse_tick}", t[0], t[1], t[2]),
            None => format!("{id},{stage},{yaw:.3},{pitch:.3},{hurt},{flags},{injured},{shake},0,0,0,0,{collapse_tick}"),
        };
        if STAGE_PHASE[stage.min(16) as usize] > 1 {
            msg.push_str(",H3");
            for ray in rays {
                if let Some(h)=ray {
                    use std::fmt::Write as _;
                    let _=write!(&mut msg,",1,{:.2},{:.2},{:.2},{:.3},{:.3},{:.3}",h.target[0],h.target[1],h.target[2],h.yaw,h.pitch,h.cutoff.unwrap_or(-1.0));
                } else { msg.push_str(",0,0,0,0,0,0,-1"); }
            }
            use std::fmt::Write as _;
            let _=write!(&mut msg,",{},{},{},{},{}",mouths.0,mouths.1,flashes[0],flashes[1],flashes[2]);
        }
        if let Some(players) = level.online_players(host) {
            for p in players {
                let _ = token.send(host, p, &msg);
            }
        }
    }
}

/// 原版方块簇来源（Hunchback / Default / Small）的方块删除与延迟结算。
/// 原版簇生成后会作为实体被拉向风暴、真正到达时才计入 consumed；这里用 PENDING_CONSUMED
/// 按生成距离估算拉入 tick，到达后 1:1 计入吞噬量（不再使用任何自定义倍率）。
static PENDING_CONSUMED: LazyLock<Mutex<HashMap<u32, Vec<(u64, u64)>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// One visual carrier per cluster. Main-storm terrain is already accounted
/// for at successful deletion (count=0). Fragments use count only for bite
/// animation. Never recreate world blocks or items from the cosmetic carrier.
#[derive(Clone,Copy)]
struct FlightCluster { owner:u32, owner_uuid:u128, carrier_uuid:u128, count:u64, head:i8,
    radius:f64, sample:Option<BlockState>, motion:logic::ClusterMotion }
static CLUSTERS: LazyLock<Mutex<HashMap<u32,FlightCluster>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
fn register_cluster(host:&mut dyn ServerHost,cid:u32,owner:u32,count:u64,head:i8,radius:f64,sample:Option<BlockState>)->bool{
    let Some(owner_uuid)=host.entity(owner).and_then(|e|e.uuid(host))else{return false};
    let Some(carrier)=host.entity(cid)else{return false};
    if !carrier.kind(host).is_some_and(|k|matches!(k.id(host).as_str(),FLIGHT_CLUSTER_TYPE|"minecraft:block_display"))
        ||!carrier.tags(host).is_some_and(|tags|tags.iter().any(|t|t=="ws_cluster")){return false}
    let Some(carrier_uuid)=carrier.uuid(host)else{return false};
    lock(&CLUSTERS).insert(cid,FlightCluster{owner,owner_uuid,carrier_uuid,count,head,radius,sample,motion:logic::ClusterMotion::new()});
    true
}
/// Never move/discard a different entity that reuses a vanished carrier ID.
fn cluster_entity(host:&mut dyn ServerHost,cid:u32,cluster:FlightCluster)->Option<EntityRef>{
    let e=host.entity(cid)?;
    if e.uuid(host)!=Some(cluster.carrier_uuid){return None}
    // Type and unique tag were verified at registration. Per-tick UUID
    // identity is sufficient without querying both again for every block group.
    Some(e)
}
fn forget_cluster(cid:u32){
    lock(&CLUSTERS).remove(&cid);
    lock(&CLUSTER_SHAPE_WIRES).remove(&cid);
}
fn retire_cluster(host:&mut dyn ServerHost,cid:u32,cluster:FlightCluster)->bool{
    // Absent/stale carriers need no world operation. A refused discard is
    // retried without a second count, and without touching another entity.
    if let Some(e)=cluster_entity(host,cid,cluster){if !e.discard(host){return false}}
    forget_cluster(cid);true
}
fn release_clusters(host:&mut dyn ServerHost,owner:u32){
    let Some(uuid)=host.entity(owner).and_then(|e|e.uuid(host))else{return};
    for cluster in lock(&CLUSTERS).values_mut(){
        if cluster.owner==owner&&cluster.owner_uuid==uuid{cluster.motion=cluster.motion.release();cluster.count=0;}
    }
}
/// Detached groups keep their exact rotating, multi-block render payload.
/// They are deliberately cosmetic because their deletion was already counted.
fn tick_released_clusters(host:&mut dyn ServerHost){
    let entries:Vec<_>=lock(&CLUSTERS).iter().filter(|(_,c)|!c.motion.pulling()).map(|(&id,&c)|(id,c)).collect();
    for (cid,mut cluster) in entries{
        let Some(ent)=cluster_entity(host,cid,cluster)else{forget_cluster(cid);continue};
        let (Some(level),Some(p))=(ent.level(host),ent.position(host))else{let _=retire_cluster(host,cid,cluster);continue};
        let Some((delta,motion))=cluster.motion.fall()else{let _=retire_cluster(host,cid,cluster);continue};
        let next=std::array::from_fn(|i|p[i]+delta[i]);
        let bounds=level.height(host);
        let bottom=bounds.map(|(y,_)|y).unwrap_or(-64);
        let top=bounds.and_then(|(y,h)|y.checked_add(h)).unwrap_or(320) as f64;
        // Conservative lower extent of the rigid cluster. Use the host's
        // collision ray, and never request a chunk to animate old debris.
        let r=cluster.radius.clamp(0.5,6.0);
        let from=[p[0],p[1]-r,p[2]];let to=[next[0],next[1]-r,next[2]];
        if to[1]<(bottom as f64)
            ||!logic::cluster_probe_cell(next,bounds).is_some_and(|p|level.is_loaded(host,p))
            ||!logic::cluster_probe_cell(to,bounds).is_some_and(|p|level.is_loaded(host,p)){
            let _=retire_cluster(host,cid,cluster);continue;
        }
        // Above the build ceiling cannot encounter a block; keep falling
        // visibly in a held X/Z chunk until the lower extent enters the world.
        if from[1]<top||to[1]<top{
            let Some(hit)=level.clip(host,from,to,ClipBlock::Collider,ClipFluid::None)else{
                let _=retire_cluster(host,cid,cluster);continue
            };
            if !hit.miss||hit.world_border{
                if retire_cluster(host,cid,cluster)&&!hit.world_border{
                    if let Some(st)=cluster.sample{send_block_particles(host,level,hit.location,st,8);}
                    else{send_particles(host,level,0,hit.location,[0.8;3],0.12,8);}
                }
                continue;
            }
        }
        let rot=ent.rotation(host).unwrap_or([0.;2]);
        if ent.teleport_to(host,next,Some([rot[0]+9.0,rot[1]+7.0])){
            cluster.motion=motion;lock(&CLUSTERS).insert(cid,cluster);
        }else{let _=retire_cluster(host,cid,cluster);}
    }
}
/// 展示用方块簇实体上限（进度已即时结算，仅保留少量视觉飞行簇，后期不再刷实体/发包）。
const MAX_CLUSTER_DISPLAYS: usize = 24;
/// 同时在跑的删块任务上限（每个任务候选很多，上限过大只会白占内存与扫描）。
const MAX_BLOCK_JOBS: usize = 32;
/// 原版 FlamingWitherSkull / BlueFlamingWitherSkull：记录自造火焰头颅实体用于尾焰、落地镜头震动与冲击音效。
static FLAMING_SKULLS: LazyLock<Mutex<HashMap<u32, (u32, bool, u32, [f64; 3])>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn rnd64(seed: u64) -> u64 {
    let mut x = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51afd7ed558ccd);
    x ^= x >> 33;
    x
}

fn rnd01(seed: u64) -> f64 {
    (rnd64(seed) >> 11) as f64 / ((1u64 << 53) as f64)
}

fn cluster_blacklisted(name: &str, small: bool) -> bool {
    if name.ends_with("air") || name == "minecraft:water" || name == "minecraft:lava"
        || name == "minecraft:bedrock" || name == "minecraft:barrier"
        || name == "minecraft:structure_void" || name == "minecraft:light"
        || name == "minecraft:end_portal" || name.contains("command_block")
        || name == "minecraft:end_portal_frame"
    {
        return true;
    }
    if small {
        for key in ["stone", "dirt", "sand", "gravel", "clay", "deepslate", "terracotta", "ore",
                    "grass_block", "podzol", "mycelium", "snow", "ice", "netherrack", "calcite", "basalt"] {
            if name.contains(key) { return true; }
        }
    }
    false
}

/// 原版簇大小：phase4/5/6/7 = 3.0 / 3.75 / 4.5 / 5.25；hunchback/small 固定半径 1。
/// 搜索半径：hunchback = min(48, 12 + round(consumed*0.00445))；
/// phase>=4 = entityConsumptionRadius(80) * phaseRadiusMultiplier(1.75/2.0/2.25/2.5)。
fn is_exposed(host: &mut dyn ServerHost, level: LevelRef, bp: [i32; 3]) -> bool {
    for d in [[1,0,0],[-1,0,0],[0,1,0],[0,-1,0],[0,0,1],[0,0,-1]] {
        if let Some(k) = level.block(host, [bp[0]+d[0], bp[1]+d[1], bp[2]+d[2]]) {
            let id = k.id(host);
            if id.ends_with("air") || id.contains("water") || id.contains("lava") {
                return true;
            }
        }
    }
    false
}

fn less_favorable_hunch(name: &str) -> bool {
    let n = name.strip_prefix("minecraft:").unwrap_or(name);
    n == "dirt" || n == "grass_block" || n == "dirt_path" || n == "coarse_dirt"
        || n == "podzol" || n == "mycelium" || n == "moss_block" || n == "mud"
        || n.contains("stone") || n.contains("gravel") || n.contains("sand") || n.contains("terracotta")
}

// Collider rays also skip fire. CWSM 3.5 restored picking it up: use
// actual fire BlockState from the same adjacent loaded cell as foliage.
// Do not extend the collision ray or scan unloaded land.
fn preferred_surface_above(host:&mut dyn ServerHost,level:LevelRef,surface:[i32;3])->Option<[i32;3]>{
    let p=[surface[0],surface[1].checked_add(1)?,surface[2]];
    if p[1]<=-63||p[1]>=319||!level.is_loaded(host,p){return None}
    let key=level.block(host,p)?;
    let name=key.id(host);
    if logic::surface_pickup_preferred(&name)&&!cluster_blacklisted(&name,false)&&is_exposed(host,level,p){Some(p)}else{None}
}

fn eat_cluster_at(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [f64; 3],
    id: u32,
    age: u64,
    seq: u64,
    phase: u8,
    search: i32,
    radius: f64,
    small: bool,
) -> (logic::TerrainIntake, f64, [f64; 3], Option<(String, BlockState)>) {
    let arena=symbiont_arena::snapshot(host,level);
    let _ = small;
    let base_x = pos[0].floor() as i32;
    let base_z = pos[2].floor() as i32;
    // 原版 BlockClusterSource：searchCenter.y = min(levelHeight-1, floor(eyeY+1))
    let center_y = ((pos[1] + 4.0).floor() as i32).min(318);
    let attempts = 6u64; // bounded even when the storm faces unloaded or exhausted terrain
    for attempt in 0..attempts {
        let seed = age.wrapping_mul(6364136223846793005)
            ^ (id as u64).wrapping_mul(1442695040888963407)
            ^ (seq.wrapping_add(1)).wrapping_mul(2654435761)
            ^ (attempt + 1).wrapping_mul(0x9e3779b97f4a7c15);
        let rx = ((rnd01(seed) * 2.0 - 1.0) * search as f64).round() as i32;
        let rz = ((rnd01(seed ^ 0x51ed) * 2.0 - 1.0) * search as f64).round() as i32;
        if rx * rx + rz * rz > search * search { continue; }
        let cx = base_x + rx;
        let cz = base_z + rz;
        // 原版：从 eyeY+1 向下，仅越过空气/水，遇到第一个非空方块即为表面方块。
        // 用一次引擎侧射线取列顶，替代每尝试逐格下扫几十格 air。
        let Some(hit) = level.clip(
            host,
            [cx as f64 + 0.5, center_y as f64 + 1.0, cz as f64 + 0.5],
            [cx as f64 + 0.5, -64.0, cz as f64 + 0.5],
            ClipBlock::Collider,
            ClipFluid::None,
        ) else { continue };
        if hit.miss || hit.world_border || hit.block[1] <= -64 { continue; }
        let surf_y = hit.block[1];
        let Some(key) = level.block(host, [cx, surf_y, cz]) else { continue };
        let sname = key.id(host).to_string();
        if sname.ends_with("air") || sname == "minecraft:water" { continue; }
        let mut cy = surf_y;
        let mut cname = sname;
        if let Some(p)=preferred_surface_above(host,level,[cx,surf_y,cz]){
            if let Some(k)=level.block(host,p){cy=p[1];cname=k.id(host);}
        }
        // Keep exposed foliage/fire instead of burying the sample beneath it.
        // Ordinary material retains the existing random-depth search.
        if radius <= 1.0 && !logic::surface_pickup_preferred(&cname) {
            let depth = ((rnd01(seed ^ 0xa53c) * 11.0) as i32).clamp(0, 10);
            let ry = (surf_y - depth).max(-64);
            if ry != surf_y {
                if let Some(key) = level.block(host, [cx, ry, cz]) {
                    let n = key.id(host);
                    if !n.ends_with("air") && n != "minecraft:water" && !cluster_blacklisted(&n, false) {
                        cy = ry;
                        cname = n;
                    }
                }
            }
        }
        // 原版 phase3 Hunchback 对泥土/石头/沙砾/沙子/陶瓦 99.5% 概率跳过（让结构比地面更容易被吸）。
        if radius <= 1.0 && !small && phase == 3 && less_favorable_hunch(&cname) && rnd01(seed ^ 0x7f31) <= 0.50 {
            continue;
        }
        // 原版 isValidClusterBlock / isBlockExposed 检查。
        if radius <= 1.0 {
            if small {
                if cluster_blacklisted(&cname, true) { continue; }
            } else if cluster_blacklisted(&cname, false) {
                continue;
            }
        } else if cluster_blacklisted(&cname, false) {
            continue;
        }
        if arena.block([cx,cy,cz]) || !is_exposed(host, level, [cx, cy, cz]) { continue; }
        let mut intake = logic::TerrainIntake::default();
        let mut samples: Vec<([i32; 3], String, BlockState)> = Vec::new();
        if radius <= 1.0 {
            let bp = [cx, cy, cz];
            if let Some(key) = level.block(host, bp) {
                let n = key.id(host);
                if !cluster_blacklisted(&n, small) {
                    let st = level.block_state(host, bp);
                    if level.remove_block(host, bp, true) {
                        intake.record(true,logic::natural_vegetation(&n));
                        if let Some(st) = st { samples.push((bp, n, st)); }
                    }
                }
            }
        }
        if intake.removed > 0 {
            for (bp, _name, st) in samples.iter().take(if radius > 2.0 { 6 } else { 2 }) {
                send_block_particles(host, level, [bp[0] as f64 + 0.5, bp[1] as f64 + 0.5, bp[2] as f64 + 0.5], *st, if radius > 2.0 { 8 } else { 4 });
            }
            // The source added small-cluster break audio in CWSM 3.5.
            // A successful native removal is the only sound trigger.
            if let Some((bp, _, st))=samples.first() {
                cluster_audio::small_break(host,level,bp.map(|v|v as f64+0.5),*st,intake.removed);
            }
            let horizontal = ((rx * rx + rz * rz) as f64).sqrt();
            let center = samples.first().map(|(bp, _, _)| [bp[0] as f64 + 0.5, bp[1] as f64 + 0.5, bp[2] as f64 + 0.5]).unwrap_or([0.0; 3]);
            let sample = samples.first().map(|(_, n, st)| (n.clone(), *st));
            return (intake, horizontal, center, sample);
        }
    }
    (logic::TerrainIntake::default(), 0.0, [0.0; 3], None)
}


fn spawn_cluster_display(
    host: &mut dyn ServerHost,
    level: LevelRef,
    center: [f64; 3],
    id: u32,
    count: u64,
    name: &str,
    head: i8,
    blocks: &[([i32;3],BlockState)],
) -> bool {
    if lock(&CLUSTERS).len() >= MAX_CLUSTER_DISPLAYS { return false; }
    if let Some(shape)=cluster_shape_from_states(host,center,blocks){
        let mut nbt=Compound::new();
        for k in ["NoAI","NoGravity","Silent","Invulnerable","PersistenceRequired"] {nbt.insert(k.into(),Tag::Byte(1));}
        nbt.insert("Tags".into(),Tag::List(vec![Tag::String("ws_cluster".into()),Tag::String("ws_cluster_visual".into())]));
        let anchor=host.summon(level.dimension_id(),FLIGHT_CLUSTER_TYPE,center,nbt);
        if let Some(ent)=anchor.and_then(|cid|host.entity(cid)){
            let cid=ent.id();
            if let Some(wire)=logic::cluster_shape::encode(cid,&shape){
                let r=logic::cluster_shape::radius(&shape);
                let _=ent.set_render_bounding_box(host,Some([[-r;3],[r;3]]));
                if !register_cluster(host,cid,id,count,head,r,blocks.first().map(|(_,s)|*s)){
                    let _=ent.discard(host);return false;
                }
                // owner is the actual spawning storm, not the cluster's own network id.
                lock(&CLUSTER_SHAPE_WIRES).insert(cid,std::sync::Arc::new(wire.clone()));
                send_cluster_shape(host,level,&wire);
                return true;
            }
            let _=ent.discard(host);
        }
    }
    let mut nbt = Compound::new();
    let mut bs = Compound::new();
    bs.insert("Name".into(), Tag::String(name.into()));
    bs.insert("Properties".into(), Tag::Compound(Compound::new()));
    nbt.insert("block_state".into(), Tag::Compound(bs));
    let ctag = format!("ws_cluster_{id}");
    nbt.insert("Tags".into(), Tag::List(vec![
        Tag::String("ws_cluster".into()),
        Tag::String(ctag.as_str().into()),
    ]));
    nbt.insert("teleport_duration".into(), Tag::Int(2));
    // 轻微亮度避免夜晚方块簇全黑看不出被吸走。
    nbt.insert("brightness".into(), Tag::Compound({
        let mut b = Compound::new();
        b.insert("sky".into(), Tag::Int(7));
        b.insert("block".into(), Tag::Int(7));
        b
    }));
    let dim = level.dimension_id().to_string();
    if let Some(cid) = host.summon(&dim, "minecraft:block_display", center, nbt) {
        if register_cluster(host,cid,id,count,head,1.0,blocks.first().map(|(_,s)|*s)){true}
        else{if let Some(e)=host.entity(cid){let _=e.discard(host);}false}
    } else { false }
}

#[derive(Clone)]
struct BlockJob {
    id: u32,
    center: [f64; 3],
    sample_name: String,
    head: i8,
    candidates: Vec<[i32; 3]>,
    idx: usize,
    removed: u64,
    first_name: Option<String>,
    first_state: Option<BlockState>,
    first_pos: [i32; 3],
    samples: Vec<([i32; 3], BlockState)>,
    voxels: Vec<([i32;3],BlockState)>,
    is_beam: bool,
}

static BLOCK_JOBS: Mutex<Vec<BlockJob>> = Mutex::new(Vec::new());

fn stop_unstarted_beam_cells(job:&mut BlockJob){
    // Already removed cells must still finish normal display/accounting.
    if job.is_beam {job.candidates.truncate(job.idx);}
}
fn cancel_beam_cluster_jobs(){
    let mut jobs=lock(&BLOCK_JOBS);
    for job in jobs.iter_mut(){stop_unstarted_beam_cells(job);}
    jobs.retain(|job|!job.is_beam||job.removed>0);
}
#[cfg(test)]
#[test]
fn cancelled_beam_job_preserves_removed_cells_and_leaves_ground_job(){
    let mut job=BlockJob{id:1,center:[0.;3],sample_name:"minecraft:stone".into(),head:0,candidates:vec![[0,0,0],[1,0,0],[2,0,0]],idx:1,removed:1,first_name:Some("minecraft:stone".into()),first_state:None,first_pos:[0;3],samples:vec![],voxels:vec![],is_beam:true};
    let mut ground=job.clone();ground.is_beam=false;ground.head=-1;
    stop_unstarted_beam_cells(&mut job); stop_unstarted_beam_cells(&mut ground);
    assert_eq!((job.idx,job.candidates.len(),job.removed),(1,1,1));assert_eq!(ground.candidates.len(),3);
    assert_eq!(job.first_name.as_deref(),Some("minecraft:stone"));
    let mut untouched=ground;untouched.is_beam=true;untouched.idx=0;untouched.removed=0;
    stop_unstarted_beam_cells(&mut untouched);assert!(untouched.candidates.is_empty());
}

fn sphere_positions(center: [i32; 3], radius: f64, include_center: bool) -> Vec<[i32; 3]> {
    let r = radius.max(0.0);
    let rr = r.ceil() as i32;
    let mut out = Vec::new();
    for dy in -rr..=rr {
        for dx in -rr..=rr {
            for dz in -rr..=rr {
                if r > 0.0 && (dx * dx + dy * dy + dz * dz) as f64 > r * r { continue; }
                if !include_center && dx == 0 && dy == 0 && dz == 0 { continue; }
                out.push([center[0] + dx, center[1] + dy, center[2] + dz]);
            }
        }
    }
    out
}

/// 后期 DefaultClusterSource 的半径>1 簇：只做中心采样（少量射线），
/// 真正的逐格删除拆到 `tick_block_jobs` 按每 tick 预算执行，避免单 tick 卡顿。
fn queue_large_cluster(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [f64; 3],
    id: u32,
    age: u64,
    seq: u64,
    phase: u8,
    search: i32,
    radius: f64,
) -> u64 {
    if lock(&BLOCK_JOBS).len() >= MAX_BLOCK_JOBS { return 0; }
    let arena=symbiont_arena::snapshot(host,level);
    let base_x = pos[0].floor() as i32;
    let base_z = pos[2].floor() as i32;
    let center_y = ((pos[1] + 4.0).floor() as i32).min(318);
    for attempt in 0..12u64 {
        let seed = age.wrapping_mul(6364136223846793005)
            ^ (id as u64).wrapping_mul(1442695040888963407)
            ^ (seq.wrapping_add(1)).wrapping_mul(2654435761)
            ^ (attempt + 1).wrapping_mul(0x9e3779b97f4a7c15);
        let rx = ((rnd01(seed) * 2.0 - 1.0) * search as f64).round() as i32;
        let rz = ((rnd01(seed ^ 0x51ed) * 2.0 - 1.0) * search as f64).round() as i32;
        if rx * rx + rz * rz > search * search { continue; }
        let cx = base_x + rx;
        let cz = base_z + rz;
        let Some(hit) = level.clip(
            host,
            [cx as f64 + 0.5, center_y as f64 + 1.0, cz as f64 + 0.5],
            [cx as f64 + 0.5, -64.0, cz as f64 + 0.5],
            ClipBlock::Collider,
            ClipFluid::None,
        ) else { continue };
        if hit.miss || hit.world_border || hit.block[1] <= -64 { continue; }
        let [bx, by, bz] = hit.block;
        if !level.is_loaded(host, [bx, by, bz]) { continue; }
        let Some(key) = level.block(host, [bx, by, bz]) else { continue };
        let name = key.id(host).to_string();
        if name.ends_with("air") || name == "minecraft:water" || cluster_blacklisted(&name, false) { continue; }
        if !is_exposed(host, level, [bx, by, bz]) { continue; }
        if arena.cluster([bx,by,bz],radius) {continue}
        let mut candidates = sphere_positions([bx, by, bz], radius, true);
        // 表层优先删除：从球体上方往下挖，玩家能立刻看到地面被撕开并吸走，而不是先挖看不见的球底。
        candidates.sort_by_key(|p| -p[1]);
        let center = [bx as f64 + 0.5, by as f64 + 0.5, bz as f64 + 0.5];
        lock(&BLOCK_JOBS).push(BlockJob {
            id, center, sample_name: name, head: -1, candidates, idx: 0, removed: 0,
            first_name: None, first_state: None, first_pos: [0; 3], samples: Vec::new(), voxels:Vec::new(), is_beam: false,
        });
        return 0;
    }
    0
}

/// 每 tick 以固定预算处理分片方块删除任务（默认 160 格），完成后再生成展示簇实体。
fn tick_block_jobs(host: &mut dyn ServerHost, level: LevelRef, id: u32, _age: u64, phase: u8) -> logic::TerrainIntake {
    // 后期进度倍率已提高，物理删块数相应下降：phase4-5 每 tick 8 块、phase6 每 tick 5 块、phase7 每 tick 4 块，
    // 保持进化速度不变的同时把区块重建/方块更新压力降 50%~75%。
    let arena=symbiont_arena::snapshot(host,level);
    let mut budget = logic::block_job_budget(phase);
    let mut intake = logic::TerrainIntake::default();
    loop {
        let mut finished: Option<BlockJob> = None;
        {
            let mut jobs = lock(&BLOCK_JOBS);
            // 风暴已不存在的任务直接丢弃。
            jobs.retain(|j| lock(&STORMS).contains_key(&j.id));
            let Some(job_index) = jobs.iter().position(|j| j.id == id) else { break; };
            let job = &mut jobs[job_index];
            if !server_config::current().tractor_beam_cluster_pick_up{stop_unstarted_beam_cells(job);}
            while job.idx < job.candidates.len() && budget > 0 {
                budget -= 1;
                let bp = job.candidates[job.idx];
                job.idx += 1;
                if arena.block(bp) || bp[1] <= -63 || bp[1] >= 319 || !level.is_loaded(host, bp) { continue; }
                let Some(key) = level.block(host, bp) else { continue };
                let name = key.id(host).to_string();
                if cluster_blacklisted(&name, false) { continue; }
                let st = level.block_state(host,bp);
                if level.remove_block(host, bp, true) {
                    job.removed += 1;
                    intake.record(true,logic::natural_vegetation(&name));
                    if job.first_name.is_none() {
                        job.first_name = Some(name.clone());
                        job.first_state = st;
                        job.first_pos = bp;
                    }
                    if let Some(st)=st {
                        job.voxels.push((bp,st));
                        if job.samples.len()<3{job.samples.push((bp,st));}
                    }
                }
            }
            if job.idx >= job.candidates.len() || budget == 0 && job.removed == 0 && job.idx >= job.candidates.len() {
                if job.idx >= job.candidates.len() {
                    finished = Some(jobs.remove(job_index));
                }
            }
        }
        if let Some(job) = finished {
            if job.removed > 0 {
                let sample_name = job.first_name.clone().unwrap_or(job.sample_name);
                let _ = spawn_cluster_display(host, level, job.center, job.id, 0, &sample_name, job.head,&job.voxels);
                if let Some(state)=job.first_state {
                    cluster_audio::small_break(host,level,job.first_pos.map(|v|v as f64+0.5),state,job.removed);
                }
                if job.is_beam {
                    if let Some(st) = lock(&STORMS).get_mut(&job.id) { st.eat_anim = 14; }
                }
                for (bp, st) in job.samples.iter().take(3) {
                    send_block_particles(host, level, [bp[0] as f64 + 0.5, bp[1] as f64 + 0.5, bp[2] as f64 + 0.5], *st, 4);
                }
                if let Some(st) = lock(&STORMS).get_mut(&job.id) { st.eat_anim = st.eat_anim.max(10); }
            }
        }
        if budget == 0 { break; }
    }
    intake
}

fn spawn_cluster(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [f64; 3],
    id: u32,
    age: u64,
    seq: u64,
    phase: u8,
    search: i32,
    radius: f64,
    small: bool,
) -> logic::TerrainIntake {
    let (intake, _dist, center, sample) = eat_cluster_at(host, level, pos, id, age, seq, phase, search, radius, small);
    if intake.removed > 0 {
        // 原版 BlockClusterEntity.populateWithRadius 在生成簇的当 tick 就真实删除地形方块；
        // block_display 只是视觉飞行（有数量上限），绝不能因为展示簇满了就停止吸收地面方块。
        if lock(&CLUSTERS).len() < MAX_CLUSTER_DISPLAYS {
            if let Some((name, state)) = sample.as_ref() {
                let _ = spawn_cluster_display(host, level, center, id, 0, name, -1,&[(center.map(|x|x.floor()as i32),*state)]);
            }
        }
    }
    intake
}

/// Move each active cluster by its own loaded flight time. Ground clusters
/// rotate and spiral inwards, head clusters gravitate to their respective
/// anchors. Main-storm progression remains accounted at actual deletion.
fn tick_clusters(host: &mut dyn ServerHost, level: LevelRef, pos: [f64; 3], id: u32, stage: u8, body_yaw: f64, age: u64,dt:u8) -> u64 {
    let mut gained=0u64;
    let absorption=[pos[0],pos[1]+if stage>=9{34.0}else{6.0},pos[2]];
    let anchors=if stage>=4{head_anchors(pos,body_yaw,stage)}else{Vec::new()};
    let owner_uuid=host.entity(id).and_then(|e|e.uuid(host));
    let bounds=level.height(host);
    let rules=server_config::current();
    let entries:Vec<_>=lock(&CLUSTERS).iter().filter(|(_,c)|c.owner==id&&c.motion.pulling()).map(|(&cid,&c)|(cid,c)).collect();
    for (cid,mut cluster) in entries{
        if owner_uuid!=Some(cluster.owner_uuid){let _=retire_cluster(host,cid,cluster);continue}
        let Some(ent)=cluster_entity(host,cid,cluster)else{forget_cluster(cid);continue};
        let (Some(ep),Some(lv))=(ent.position(host),ent.level(host))else{let _=retire_cluster(host,cid,cluster);continue};
        if lv.dimension_id()!=level.dimension_id()||!ep.iter().all(|x|x.is_finite()){
            let _=retire_cluster(host,cid,cluster);continue
        }
        let head=cluster.head;
        let speed=server_config::beam_cluster_speed(rules,head>=0);
        let dl_abs=logic::distance_sq(absorption,ep).sqrt();
        let target=if head>=0{anchors.get(head as usize).copied()}else{None};
        let dl_head=target.map(|p|logic::distance_sq(p,ep).sqrt()).unwrap_or(f64::MAX);
        // Only a successful one-shot retirement signals a bite. Main
        // world terrain was counted during removal, not here a second time.
        if dl_abs<=3.0||dl_head<=5.0{
            if !retire_cluster(host,cid,cluster){continue}
            gained=gained.saturating_add(cluster.count);
            if let Some(st)=lock(&STORMS).get_mut(&id){
                if head>=0&&dl_head<=5.0&&(head as usize)<active_head_slots(stage){st.head_bite[head as usize]=8}
                else if stage<9{st.head_bite[0]=8}
                st.eat_anim=10;
            }
            if ((age as u32).wrapping_add(cid))%3==0{
                play_sound(host,level,"wither_storm:wither_storm_bite",ep,1.6,0.95);
                send_particles(host,level,0,ep,[0.4;3],0.2,6);
            }
            continue;
        }
        let reverse=server_config::reverse_cluster(rules,cluster.carrier_uuid,head>=0);
        let Some((delta,motion))=cluster.motion.pull_with(ep,target.unwrap_or(absorption),head>=0,dt,speed,reverse)else{continue};
        let next=std::array::from_fn(|i|ep[i]+delta[i]);
        // Faster cosmetic flight may cross several chunks at a diagonal.
        // Extra probes only for non-default fast steps; never load terrain.
        let steps=if speed>1.{(delta.iter().map(|v|v*v).sum::<f64>().sqrt()/2.).ceil().clamp(1.,6.) as u8}else{1};
        let loaded=(1..=steps).all(|i|{
            let q=if i==steps{next}else{std::array::from_fn(|j|ep[j]+delta[j]*f64::from(i)/f64::from(steps))};
            logic::cluster_probe_cell(q,bounds).is_some_and(|p|level.is_loaded(host,p))
        });
        if !loaded{let _=retire_cluster(host,cid,cluster);continue}
        let rot=ent.rotation(host).unwrap_or([0.;2]);
        if ent.teleport_to(host,next,Some([rot[0]+7.0*f32::from(dt),rot[1]+5.0*f32::from(dt)])){
            cluster.motion=motion;lock(&CLUSTERS).insert(cid,cluster);
        }else{let _=retire_cluster(host,cid,cluster);}
    }
    gained
}

/// 原版 WitherStormEntity.createClusterFromLook：每个头的牵引光束沿视线做 200 格射线，
/// 命中点附近按阶段散布采样并取一个“暴露面”的可吞噬方块为球心，按阶段半径挖掉方块簇，
/// 生成 block_display 方块簇实体并标记来自对应头（随后飞回头部吸收）。
fn pickup_cd_for(phase: u8, done: bool, rnd: u64) -> u16 {
    if !done { return 4; }
    match phase {
        0..=2 => 24,
        3 => 15,
        4 => 5 + (rnd % 20) as u16,
        5 => 5 + (rnd % 15) as u16,
        6.. => (rnd % 15) as u16,
        _ => 45,
    }
}

/// 原版 WitherStormHead.doServerAi + WitherStormEntity.createClusterFromLook：
/// 每个未受伤的头部各自独立冷却，沿牵引光束（从头部指向同步目标）做 200 格射线，
/// 命中点附近按阶段散布采样并取一个暴露面的可吞噬方块为球心，按阶段半径挖掉方块簇，
/// 生成 block_display 方块簇并飞回对应头部（高阶段唯一的地形吞噬入口）。
fn beam_pickup_original(
    host: &mut dyn ServerHost,
    level: LevelRef,
    id: u32,
    _pos: [f64; 3],
    _body_yaw: f64,
    stage: u8,
    age: u64,
    injury: [u16; 3],
    dying: bool,
) -> u64 {
    if !server_config::current().tractor_beam_cluster_pick_up{return 0}
    let phase = STAGE_PHASE[stage.min(16) as usize];
    let cds = {
        let mut map = lock(&STORMS);
        let Some(st) = map.get_mut(&id) else { return 0; };
        for c in st.pickup_cd.iter_mut() { *c = c.saturating_sub(1); }
        st.pickup_cd
    };
    // Do not perform raycasts or try terrain candidates against a saturated queue.
    if lock(&BLOCK_JOBS).len() >= MAX_BLOCK_JOBS || !cds.iter().enumerate().any(|(hi,&cd)| cd == 0 && head_beam_active(stage, hi, injury[hi], dying)) { return 0; }
    let arena=symbiont_arena::snapshot(host,level);
    let rays=head_rays(id,stage);
    let mut next_cds = cds;
    let mut touched = false;
    let base_rnd = age.wrapping_mul(6364136223846793005) ^ (id as u64).wrapping_mul(1442695040888963407);
    // One terrain search per tick, rotating priority among eligible heads.
    let count=active_head_slots(stage);
    for offset in 0..count {
        let hi=(age as usize+offset)%count;
        if !head_beam_active(stage,hi,injury[hi],dying)||cds[hi]!=0{continue}
        if touched{break}
        touched=true;
        let rnd=base_rnd^(hi as u64+1).wrapping_mul(0x9e3779b97f4a7c15);
        let Some(base)=rays[hi].and_then(|h|h.solid) else{next_cds[hi]=pickup_cd_for(phase,false,rnd);continue};
        if !level.is_loaded(host,base)||level.block(host,base).map(|k|k.id(host).ends_with("air")).unwrap_or(true){next_cds[hi]=pickup_cd_for(phase,false,rnd);continue}
        // 命中点附近采样：phase<=3 偏移 ±1；phase>3 偏移 ±2.25（单位球内随机取整）。
        let scatter = if phase <= 3 { 1.0 } else { 2.25 };
        let mut chosen=preferred_surface_above(host,level,base).filter(|p|!arena.block(*p));
        let mut fallback:Option<([i32;3],u64)>=None;
        let mut visited = Vec::with_capacity(10);
        for attempt in 0..10u64 {
            if chosen.is_some()||fallback.is_some_and(|(_,first)|attempt>first+2){break}
            let s1 = rnd01(rnd ^ attempt.wrapping_mul(0x9e3779b97f4a7c15));
            let s2 = rnd01(rnd.rotate_left(17) ^ attempt.wrapping_mul(0xbf58476d1ce4e5b9));
            let s3 = rnd01(rnd.rotate_left(33) ^ attempt.wrapping_mul(0x94d049bb133111eb));
            let u = s1 * 2.0 - 1.0;
            let th = s2 * std::f64::consts::TAU;
            let sr = (1.0 - u*u).max(0.0).sqrt();
            let off = if phase <= 3 {
                [(s1*2.0-1.0).round() as i32, (s3*2.0-1.0).round() as i32, (s2*2.0-1.0).round() as i32]
            } else {
                [(sr*th.cos()*scatter * s3.sqrt()).round() as i32,
                 (u*scatter * s3.sqrt()).round() as i32,
                 (sr*th.sin()*scatter * s3.sqrt()).round() as i32]
            };
            let cand = [base[0]+off[0], base[1]+off[1], base[2]+off[2]];
            if visited.contains(&cand) { continue; }
            visited.push(cand);
            if cand[1] <= -63 || cand[1] >= 319 { continue; }
            if arena.block(cand) || !level.is_loaded(host, cand) { continue; }
            let Some(key) = level.block(host, cand) else { continue };
            let name = key.id(host).to_string();
            if cluster_blacklisted(&name, false) { continue; }
            let exposed = [[1,0,0],[-1,0,0],[0,1,0],[0,-1,0],[0,0,1],[0,0,-1]].iter().any(|d| {
                level.block(host, [cand[0]+d[0], cand[1]+d[1], cand[2]+d[2]])
                    .map(|k| { let n = k.id(host); n.ends_with("air") || n.contains("water") || n.contains("lava")
                        || n.contains("grass") || n.contains("flower") || n.contains("fern") || n.contains("snow")
                        || n.contains("vine") || n.contains("torch") })
                    .unwrap_or(false)
            });
            if exposed{
                if logic::surface_pickup_preferred(&name){chosen=Some(cand);break}
                if fallback.is_none(){fallback=Some((cand,attempt));}
            }
        }
        let Some(center) = chosen.or_else(||fallback.map(|(p,_)|p)) else { next_cds[hi] = pickup_cd_for(phase, true, rnd); continue; };
        let r1 = rnd01(rnd.rotate_left(7));
        let radius = if phase <= 3 { 0.0 } else {
            match phase {
                4 => 1.0 + 0.125 * r1,
                5 => 1.0 + 0.5 * r1,
                6 => 1.0 + 0.75 * r1,
                _ => 1.5 + 1.25 * r1,
            }
        };
        if arena.cluster(center,radius){next_cds[hi]=pickup_cd_for(phase,false,rnd);continue}
        let center_name = level.block(host, center).map(|k| k.id(host).to_string()).unwrap_or_else(|| "minecraft:stone".into());
        if lock(&BLOCK_JOBS).len() >= MAX_BLOCK_JOBS { next_cds[hi] = pickup_cd_for(phase, false, rnd); continue; }
        let candidates = if radius > 0.0 {
            let mut v = sphere_positions(center, radius, true);
            v.sort_by_key(|p| -p[1]);
            v
        } else {
            vec![center]
        };
        let cpos = [center[0] as f64 + 0.5, center[1] as f64 + 0.5, center[2] as f64 + 0.5];
        lock(&BLOCK_JOBS).push(BlockJob {
            id, center: cpos, sample_name: center_name, head: hi as i8, candidates,
            idx: 0, removed: 0, first_name: None, first_state: None, first_pos: [0; 3],
            samples: Vec::new(), voxels:Vec::new(), is_beam: true,
        });
        next_cds[hi] = pickup_cd_for(phase, true, rnd);
    }
    if touched {
        if let Some(st) = lock(&STORMS).get_mut(&id) { st.pickup_cd = next_cds; }
    }
    0
}

/// 每 tick 驱动原版方块簇来源：
/// - phase0..3 HunchbackClusterSource：间隔 max(1, 60 - round(consumed*0.00375))，
///   multiClusters = phase1:3 / phase2:9 / phase3:18，半径 1；
/// - phase4..7 DefaultClusterSource：每 40 tick 1 个半径 3.0/3.75/4.5/5.25 的簇；
/// - SmallClusterSource：每 30/25/20/15 tick 生成 4/5/6/8 个半径 1 的簇。
fn tick_cluster_sources(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [f64; 3],
    id: u32,
    phase: u8,
    consumed: u64,
    age: u64,
) -> (u64, logic::TerrainIntake) {
    let mut ready = 0u64;
    {
        let mut map = lock(&PENDING_CONSUMED);
        if let Some(list) = map.get_mut(&id) {
            let mut keep = Vec::with_capacity(list.len());
            for (due, count) in list.drain(..) {
                if due <= age { ready = ready.saturating_add(count); } else { keep.push((due, count)); }
            }
            *list = keep;
        }
    }
    let mut intake = logic::TerrainIntake::default();
    if phase <= 3 {
        // 原版 HunchbackClusterSource：interval=max(1,60-round(consumed*0.00375))，
        // 多簇 phase1=3/2=9/3=18，半径 1.0，仅排除 WITHER_STORM_BLOCK_BLACKLIST（不能套 small 黑名单）。
        let interval = ((60.0 - consumed as f64 * 0.00375).round() as i64).max(1) as u64;
        let search = (12.0 + (consumed as f64 * 0.00445).round()).min(48.0) as i32;
        let multi = match phase { 1 => 3u64, 2 => 9, 3 => 18, _ => 1 };
        // 多簇摊到多个 tick（每 tick 最多 1 次射线采样）；interval 太小时按每 tick 1 个持续补。
        let slot = age % interval;
        let per_slot = if interval >= multi { 1 } else { 1 };
        if slot < multi.min(interval) {
            let wave = age / interval;
            let _ = per_slot;
            intake.add(spawn_cluster(host, level, pos, id, age, wave * multi + slot, phase, search, 1.0, false));
        } else if interval < multi {
            // interval==1 时 slot 恒为 0，上面只生 1 个；保持每 tick 1 个即可。
        }
        // 原版 SmallClusterSource：phase<=3 每 64 tick 生成 1 个半径 1 的小簇，使用 SMALL_CLUSTER_BLACKLIST。
        if age % 64 == 32 {
            let search = (12.0 + (consumed as f64 * 0.00445).round()).min(48.0) as i32;
            intake.add(spawn_cluster(host, level, pos, id, age, 100, phase, search, 1.0, true));
        }
    } else {
        // 高阶段按用户要求：关闭风暴周围 360° 的 Default/Small 随机地面簇吸块，
        // 所有地面方块只通过头部紫色牵引光束（beam_pickup_original）沿射线吸走。
    }
    (ready, intake)
}

fn has_command_block_tool_in_inventory(host: &mut dyn ServerHost, players: &[PlayerRef]) -> bool {
    for p in players {
        let Some(slots) = p.inventory_slots(host) else { continue };
        for (_, stack) in slots {
            let n = stack.item().id(host);
            if symbiont_reward::command_tool(&n) {
                return true;
            }
        }
    }
    false
}

fn particles() -> Option<[ParticleKey; 4]> {
    *lock(&PARTICLE_KEYS)
}

fn core_item_key() -> Option<ItemKey> {
    *lock(&CORE_KEY)
}

fn play_sound(host: &mut dyn ServerHost, level: LevelRef, sound: &str, pos: [f64; 3], volume: f32, pitch: f32) {
    let _ = level.play_sound(host, sound, pos, SoundSource::Hostile, volume, pitch);
}

/// 音乐类音效：走 Music 声道，受玩家的音乐音量条控制。
fn play_music(host: &mut dyn ServerHost, level: LevelRef, sound: &str, pos: [f64; 3], volume: f32, pitch: f32) {
    let _ = level.play_sound(host, sound, pos, SoundSource::Music, volume, pitch);
}

/// 方块类音效：走 Blocks 声道。
fn play_block_sound(host: &mut dyn ServerHost, level: LevelRef, sound: &str, pos: [f64; 3], volume: f32, pitch: f32) {
    let _ = level.play_sound(host, sound, pos, SoundSource::Blocks, volume, pitch);
}


/// 26.3 的 CustomName 走文本组件 NBT，纯字符串会被当成字面量原样显示。
fn text_component(s: &str) -> Tag {
    let mut c = Compound::new();
    c.insert("text".into(), Tag::String(s.into()));
    Tag::Compound(c)
}

fn summon_storm_core(host: &mut dyn ServerHost, storm_id: u32, pos: [f64; 3], dimension: &str) -> Option<u32> {
    let mut nbt = Compound::new();
    nbt.insert("CustomName".into(), text_component("风暴命令方块"));
    nbt.insert("CustomNameVisible".into(), Tag::Byte(1));
    let parent_tag = format!("ws_parent_{storm_id}");
    let uuid=host.entity(storm_id)?.uuid(host)?;
    let owner=logic::core_owner_tag(uuid);
    nbt.insert("Tags".into(), Tag::List(vec![
        Tag::String("ws_core".into()),
        Tag::String(parent_tag.as_str().into()),
        Tag::String(owner.as_str().into()),
    ]));
    nbt.insert("NoAI".into(), Tag::Byte(1));
    nbt.insert("Silent".into(), Tag::Byte(1));
    nbt.insert("Glowing".into(), Tag::Byte(1));
    nbt.insert("Invulnerable".into(), Tag::Byte(0));
    nbt.insert("PersistenceRequired".into(), Tag::Byte(1));
    nbt.insert("Health".into(), Tag::Float(100.0f32.to_bits()));
    let mut attr = Compound::new();
    attr.insert("id".into(), Tag::String("minecraft:max_health".into()));
    attr.insert("base".into(), Tag::Double(100.0f64.to_bits()));
    attr.insert("modifiers".into(), Tag::List(vec![]));
    nbt.insert("Attributes".into(), Tag::List(vec![Tag::Compound(attr)]));
    nbt.insert("NoGravity".into(), Tag::Byte(1));
    let cp = pos;
    let core_id = host.summon(dimension, "minecraft:husk", cp, nbt)?;
    // 原版腹腔核心是命令方块本体：用无重力命令方块矿车作可见模型，实际伤害载体是隐形 husk。
    let mut vis = Compound::new();
    let vis_tag = format!("ws_core_vis_{storm_id}");
    vis.insert("Tags".into(), Tag::List(vec![Tag::String(vis_tag.as_str().into()),Tag::String(owner.as_str().into()),Tag::String("ws_core_visual".into())]));
    vis.insert("NoGravity".into(), Tag::Byte(1));
    vis.insert("Invulnerable".into(), Tag::Byte(1));
    vis.insert("Silent".into(), Tag::Byte(1));
    let _ = host.summon(dimension, "minecraft:command_block_minecart", cp, vis);
    let f=logic::CoreCheckpoint::initial();
    if let Some(e)=host.entity(core_id) {
        if let Some(l)=host.living(e) {
            let _=l.set_attribute_base(host,"minecraft:max_health",100.0);
            let _=l.set_health(host,100.0);
        }
        save_core_fight(host,e,f);
    }
    lock(&CORE_FIGHTS).insert(storm_id,f);
    Some(core_id)
}

// ---------------------------------------------------------------------------
// 原版 CWSM 4.2.1 凋零共生体（WitheredSymbiontEntity）
// 独立实体 wither_storm:withered_symbiont：60 血 / 16 攻 / 45 追击 / 6 次法术后
// 进入召唤阶段并转为可受击的 vulnerable 阶段；技能组与原版 10 个法术对应。
// 最终腹腔核心战按原版 BowelsBossFightStages 三波小怪，第二波结束刷半血非 Boss 冲锋共生体。
// ---------------------------------------------------------------------------
const SYMBIONT_TYPE: &str = "wither_storm:withered_symbiont";
const SYMBIONT_MAX_HP: f32 = 60.0;
const SYMBIONT_HALF_HP: f32 = 30.0;

// 法术编号（与 cast 时长表对应）
const SPELL_FANGS: u8 = 1;
const SPELL_SHULKER: u8 = 2;
const SPELL_ARROWS: u8 = 3;
const SPELL_SMASH: u8 = 4;
const SPELL_FIREBALLS: u8 = 5;
const SPELL_SKULLS: u8 = 6;
const SPELL_PULL: u8 = 7;
const SPELL_THROW: u8 = 8;
const SPELL_BOMBING: u8 = 9;
const SPELL_PULSE: u8 = 10;

fn spell_time(spell: u8) -> u16 {
    match spell {
        SPELL_FANGS => 20, SPELL_SHULKER => 80, SPELL_ARROWS => 120, SPELL_SMASH => 40,
        SPELL_FIREBALLS => 120, SPELL_SKULLS => 220, SPELL_PULL => 240, SPELL_THROW => 240,
        SPELL_BOMBING => 60, SPELL_PULSE => 160, _ => 20,
    }
}

#[derive(Clone)]
struct SymbiontState {
    storm_id: u32,
    /// 0 = ATTACKING（无敌），1 = SUMMONING，2 = VULNERABLE（可受击且原地僵直）
    stage: u8,
    stage_ticks: u32,
    spells_used: u8,
    spell_cd: u16,
    casting: u8,
    cast_left: u16,
    target_id: Option<u32>,
    non_boss: bool,
    rush: bool,
    half_limit: bool,
    bar_id: Option<String>,
    last_hp: f32,
    summon_cd: u16,
    summon_left: u8,
    ambient_cd: u16,
    added_bar_players: u64,
    // Transient only: a partially completed chain cancels on world reload.
    smash: Option<(u128,String,logic::SymSmash)>,
}

impl SymbiontState {
    fn checkpoint(&self) -> logic::SymCheckpoint {
        logic::SymCheckpoint { stage:self.stage,stage_ticks:self.stage_ticks,spells_used:self.spells_used,
            spell_cd:self.spell_cd,casting:self.casting,cast_left:self.cast_left,
            summon_cd:self.summon_cd,summon_left:self.summon_left,half_limit:self.half_limit }
    }
    fn restore(&mut self,c:logic::SymCheckpoint) {
        self.stage=c.stage;self.stage_ticks=c.stage_ticks;self.spells_used=c.spells_used;
        self.spell_cd=c.spell_cd;self.casting=c.casting;self.cast_left=c.cast_left;
        self.summon_cd=c.summon_cd;self.summon_left=c.summon_left;self.half_limit=c.half_limit;
    }
}
const SYM_CHECKPOINT_TAG: &str = "ws_symstate_";
fn sym_save_checkpoint(host:&mut dyn ServerHost,ent:EntityRef,st:&SymbiontState) {
    let tag=format!("{SYM_CHECKPOINT_TAG}{}",st.checkpoint().encode());
    let Some(tags)=ent.tags(host) else{return};
    if !tags.iter().any(|t|t==&tag) && !ent.add_tag(host,&tag){return}
    for old in tags.iter().filter(|t| t.starts_with(SYM_CHECKPOINT_TAG)&&*t!=&tag) {
        let _=ent.remove_tag(host,old);
    }
}
fn sym_parent_uuid(tags:&[String])->Option<u128>{
    tags.iter().find_map(|t|t.strip_prefix("ws_sym_parent_").and_then(|v|u128::from_str_radix(v,16).ok()))
}
fn sym_parent_id(host:&mut dyn ServerHost,tags:&[String],storm_ids:&[u32])->u32 {
    // Never fall back to a recycled numeric ID when a stable UUID is known.
    if let Some(uuid)=sym_parent_uuid(tags){
        return storm_ids.iter().copied().find(|id|host.entity(*id).and_then(|e|e.uuid(host))==Some(uuid)).unwrap_or(0)
    }
    tags.iter().find_map(|t|t.strip_prefix("ws_parent_").and_then(|v|v.parse::<u32>().ok()))
        .filter(|id|storm_ids.contains(id)).unwrap_or(0)
}
fn sym_player_eligible(host:&mut dyn ServerHost,p:PlayerRef,level:LevelRef)->bool{
    !p.is_creative(host).unwrap_or(true) && !p.is_spectator(host).unwrap_or(true)
        && p.entity().level(host).map(|l|l.dimension_id()==level.dimension_id()).unwrap_or(false)
}

// Original CWSM 3.5 excludes symbionts, storm parts and command blocks.
fn sym_pulse(host:&mut dyn ServerHost,level:LevelRef,boss:EntityRef,center:[f64;3],release:bool){
    if !center.iter().all(|v|v.is_finite()){return}
    let radius=if release{10.0}else{6.0};
    let players=level.online_players(host).unwrap_or_default();
    let player_ids:std::collections::HashSet<_>=players.iter().map(|p|p.entity().id()).collect();
    let eligible=|e:EntityRef,h:&dyn ServerHost| {
        e.id()!=boss.id()&&e.level(h).is_some_and(|l|l.dimension_id()==level.dimension_id())
        &&h.living(e).is_some_and(|l|l.health(h).is_some_and(|hp|hp.is_finite()&&hp>0.))
        &&e.tags(h).is_some_and(|ts|!logic::sym_pulse_protected(&ts)
            &&core_guard_slot(&ts).is_none()&&defense_slot(&ts).is_none()&&defense_part(&ts).is_none())
    };
    let mut targets=Vec::new();
    for p in players{
        if !sym_player_eligible(host,p,level){continue}
        let e=p.entity();
        if eligible(e,host){if let Some(v)=e.position(host).and_then(|at|logic::sym_pulse_velocity(center,at,radius,release)){targets.push((e,v));}}
    }
    let mut nearby=Vec::new();
    for e in level.entities_in(host,center.map(|v|v-radius),center.map(|v|v+radius)).unwrap_or_default(){
        if player_ids.contains(&e.id())||!eligible(e,host){continue}
        let Some(kind)=e.kind(host).map(|k|k.id(host))else{continue};
        if !logic::sym_pulse_mob_kind(&kind){continue}
        if let Some(at)=e.position(host){if let Some(v)=logic::sym_pulse_velocity(center,at,radius,release){
            nearby.push((e,v,logic::distance_sq(center,at)));
        }}
    }
    // Do not scan a whole dimension or overload crowded worlds.
    nearby.sort_unstable_by(|a,b|a.2.total_cmp(&b.2).then(a.0.id().cmp(&b.0.id())));
    nearby.dedup_by_key(|v|v.0.id());
    targets.extend(nearby.into_iter().take(64).map(|(e,v,_)|(e,v)));
    for (e,v) in targets{
        let _=e.set_velocity(host,v);
        if release{let _=e.hurt(host,"minecraft:magic",6.0,Some(boss),Some(boss));}
    }
}

static SYMBIONTS: LazyLock<Mutex<HashMap<u32, SymbiontState>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static SUM_NEXT_CHECK: LazyLock<Mutex<HashMap<u32, u64>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
#[derive(Clone)]
struct SymBullet{uuid:u128,owner:u128,target:u128,dimension:String,expires:u64}
static SYM_BULLETS:LazyLock<Mutex<HashMap<u32,SymBullet>>>=LazyLock::new(||Mutex::new(HashMap::new()));
#[derive(Clone)]
struct SymOrbit{uuid:u128,owner:u128,sid:u32,target:u128,dimension:String,index:usize,second:bool,expires:u64,armed:u64,last:[f64;3],velocity:[f64;3],breaks:u8}
static SYM_ORBIT:LazyLock<Mutex<HashMap<u32,SymOrbit>>>=LazyLock::new(||Mutex::new(HashMap::new()));
fn sym_orbit_entity(host:&mut dyn ServerHost,id:u32,b:&SymOrbit)->Option<EntityRef>{
 let e=host.entity(id)?;
 (e.uuid(host)==Some(b.uuid)&&e.kind(host).is_some_and(|k|k.id(host)=="minecraft:shulker_bullet")&&e.level(host).is_some_and(|l|l.dimension_id()==b.dimension.as_str())).then_some(e)
}
fn sym_orbit_remove(host:&mut dyn ServerHost,id:u32,b:&SymOrbit)->bool{
 if let Some(e)=sym_orbit_entity(host,id,b){if !e.discard(host){return false}}
 lock(&SYM_ORBIT).remove(&id);true
}
fn sym_orbit_for(owner:u128)->Vec<(u32,SymOrbit)>{
 lock(&SYM_ORBIT).iter().filter(|(_,b)|b.owner==owner).map(|(&id,b)|(id,b.clone())).collect()
}
fn sym_bullet_space(host:&mut dyn ServerHost,l:LevelRef,p:[f64;3])->bool{
 if !p.iter().all(|v|v.is_finite()){return false}
 let bp=p.map(|x|x.floor()as i32);
 if !l.is_loaded(host,bp)||!l.block(host,bp).is_some_and(|b|logic::repair_can_fill(&b.id(host))){return false}
 l.has_collisions(host,[p[0]-0.16,p[1]-0.16,p[2]-0.16,p[0]+0.16,p[1]+0.16,p[2]+0.16])==Some(false)
}
fn sym_bullet_target(host:&mut dyn ServerHost,l:LevelRef,tid:u32)->Option<u128>{
 l.online_players(host).unwrap_or_default().into_iter().find(|p|p.entity().id()==tid&&sym_player_eligible(host,*p,l)&&host.living(p.entity()).is_some_and(|v|v.alive(host)==Some(true))).and_then(|p|p.entity().uuid(host))
}
fn sym_orbit_start(host:&mut dyn ServerHost,l:LevelRef,boss:EntityRef,tid:u32,pos:[f64;3],second:bool,now:u64){
 let (Some(owner),Some(target))=(boss.uuid(host),sym_bullet_target(host,l,tid))else{return};
 if !sym_orbit_for(owner).is_empty(){return}
 let dim=l.dimension_id().to_string();
 let (total,own)={let g=lock(&SYM_BULLETS);(g.len(),g.values().filter(|b|b.owner==owner).count())};
 let allowed=64usize.saturating_sub(total+lock(&SYM_ORBIT).len()).min(12usize.saturating_sub(own));
 for (index,(p,_,_,_)) in logic::sym_shulker_ring(pos,second,0,sym_bullet_seed(boss.id())).into_iter().take(allowed).enumerate(){
  if !sym_bullet_space(host,l,p){continue}
  let mut nbt=Compound::new();
  nbt.insert("Owner".into(),uuid_array(owner));
  nbt.insert("HasBeenShot".into(),Tag::Byte(1));
  // Deliberately no Target or NoGravity flag: an interrupted/reloaded orbit
  // falls naturally, rather than creating an immortal suspended entity.
  nbt.insert("Motion".into(),Tag::List([0.,0.04f64,0.].map(|n|Tag::Double(n.to_bits())).to_vec()));
  nbt.insert("Tags".into(),Tag::List(vec![Tag::String("ws_symbiont_proj".into()),Tag::String("ws_symbiont_orbit".into())]));
  let Some(id)=host.summon(&dim,"minecraft:shulker_bullet",p,nbt)else{continue};
  let Some(e)=host.entity(id)else{continue};
  let Some(uuid)=e.uuid(host)else{let _=e.discard(host);continue};
  if !host.projectile(e).is_some_and(|v|v.set_owner(host,Some(boss))){let _=e.discard(host);continue}
  lock(&SYM_ORBIT).insert(id,SymOrbit{uuid,owner,sid:boss.id(),target,dimension:dim.clone(),index,second,expires:now.saturating_add(85),armed:now,last:p,velocity:[0.,0.04,0.],breaks:0});
 }
}
fn sym_orbit_step(host:&mut dyn ServerHost,l:LevelRef,boss:EntityRef,tid:Option<u32>,pos:[f64;3],age:u16,now:u64){
 let Some(owner)=boss.uuid(host)else{return};
 let target=tid.and_then(|id|sym_bullet_target(host,l,id));
 for (id,mut b) in sym_orbit_for(owner){
  let Some(e)=sym_orbit_entity(host,id,&b)else{lock(&SYM_ORBIT).remove(&id);continue};
  if target!=Some(b.target)||b.sid!=boss.id()||b.dimension!=l.dimension_id()||now>=b.expires{sym_orbit_remove(host,id,&b);continue}
  let ring=logic::sym_shulker_ring(pos,b.second,age,sym_bullet_seed(boss.id()));
  let (Some((to,_,_,_)),Some(from))=(ring.get(b.index),e.position(host))else{sym_orbit_remove(host,id,&b);continue};
  if !l.is_loaded(host,to.map(|x|x.floor()as i32)){sym_orbit_remove(host,id,&b);continue}
  let Some(v)=logic::sym_orbit_velocity(from,*to)else{sym_orbit_remove(host,id,&b);continue};
  if !e.set_velocity(host,v){sym_orbit_remove(host,id,&b);continue}
  b.armed=now;b.last=from;b.velocity=v;lock(&SYM_ORBIT).insert(id,b);
 }
}
fn sym_orbit_impact(host:&mut dyn ServerHost,event:&ProjectileImpactEvent<'_>)->Flow{
 if event.cancelled||event.kind!="minecraft:shulker_bullet"{return Flow::Continue}
 let Some(b)=lock(&SYM_ORBIT).get(&event.projectile).cloned()else{return Flow::Continue};
 let now=*lock(&TICK_COUNTER);
 if event.owner!=b.sid||event.dimension!=b.dimension.as_str()||now<b.armed||now.saturating_sub(b.armed)>1||now>=b.expires||!logic::sym_orbit_contact(b.last,b.velocity,event.at){return Flow::Continue}
 let Some(boss)=host.entity(b.sid).filter(|e|e.uuid(host)==Some(b.owner)&&e.kind(host).is_some_and(|k|k.id(host)==SYMBIONT_TYPE))else{return Flow::Continue};
 let Some(l)=boss.level(host).filter(|l|l.dimension_id()==event.dimension)else{return Flow::Continue};
 if !lock(&SYMBIONTS).get(&b.sid).is_some_and(|s|s.casting==SPELL_SHULKER){return Flow::Continue}
 // The native impacted projectile may already have left the live list. If
 // present, require its UUID; if absent, only its last armed path, owner,
 // native event kind/ID and same-dimension current cast can authorize it.
 if let Some(e)=host.entity(event.projectile){if e.uuid(host)!=Some(b.uuid){return Flow::Continue}}
 if event.entity==Some(b.sid){return Flow::Cancel}
 if event.entity.is_some()||event.face.iter().map(|v|v.abs()).sum::<i32>()!=1||b.breaks>=8{return Flow::Continue}
 if l.game_rule(host,"minecraft:mob_griefing")!=Ok(Some(GameRuleValue::Bool(true))){return Flow::Continue}
 let p=event.block;
 if !l.is_loaded(host,p)||!boss.position(host).is_some_and(|at|logic::in_range(at,event.at,5.0)){return Flow::Continue}
 let Some(state)=l.block_state(host,p)else{return Flow::Continue};let id=state.block().id(host);let meta=host.block_states();
 if !logic::sym_orbit_breakable(&id,meta.destroy_speed(state),meta.explosion_resistance(state),meta.has_block_entity(state)){return Flow::Continue}
 if !matches!(l.destroy_block_with_entity(host,p,false,Some(boss),None,false),Ok(Some(_))){return Flow::Continue}
 if let Some(slot)=lock(&SYM_ORBIT).get_mut(&event.projectile){if slot.uuid==b.uuid{slot.breaks=slot.breaks.saturating_add(1);}}
 Flow::Cancel
}
fn uuid_array(u:u128)->Tag{Tag::IntArray(vec![(u>>96)as i32,(u>>64)as i32,(u>>32)as i32,u as i32])}
fn sym_bullet_seed(sid:u32)->u64{rnd64(u64::from(sid).wrapping_mul(0x9e3779b97f4a7c15))}
fn sym_bullet_visual(host:&mut dyn ServerHost,l:LevelRef,pos:[f64;3],sid:u32,second:bool,age:u16){
 for (p,_,_,_) in logic::sym_shulker_ring(pos,second,age,sym_bullet_seed(sid)){
  if l.is_loaded(host,p.map(|v|v.floor()as i32)){send_particles(host,l,0,p,[0.08,0.08,0.08],0.02,2);}
 }
}
fn sym_shulker_launch(host:&mut dyn ServerHost,l:LevelRef,boss:EntityRef,tid:u32,pos:[f64;3],_second:bool,now:u64){
 let Some(owner)=boss.uuid(host)else{return};
 let target=sym_bullet_target(host,l,tid);
 let dim=l.dimension_id().to_string();
 let mut launched=0;
 for (id,b) in sym_orbit_for(owner){
  let Some(e)=sym_orbit_entity(host,id,&b)else{lock(&SYM_ORBIT).remove(&id);continue};
  let Some(p)=e.position(host)else{sym_orbit_remove(host,id,&b);continue};
  let valid=target==Some(b.target)&&b.sid==boss.id()&&b.dimension==dim&&now<b.expires&&sym_bullet_space(host,l,p);
  if !sym_orbit_remove(host,id,&b)||!valid{continue}
  let ring=logic::sym_shulker_ring(pos,b.second,80,sym_bullet_seed(boss.id()));
  let Some((_,v,dir,steps))=ring.get(b.index).copied()else{continue};
  let mut nbt=Compound::new();
  nbt.insert("Owner".into(),uuid_array(owner));nbt.insert("Target".into(),uuid_array(b.target));
  nbt.insert("Dir".into(),Tag::Byte(dir));nbt.insert("Steps".into(),Tag::Int(steps));
  for (key,n) in [("TXD",v[0]),("TYD",v[1]),("TZD",v[2])]{nbt.insert(key.into(),Tag::Double(n.to_bits()));}
  nbt.insert("Motion".into(),Tag::List(v.map(|x|Tag::Double(x.to_bits())).to_vec()));
  nbt.insert("HasBeenShot".into(),Tag::Byte(1));
  nbt.insert("Tags".into(),Tag::List(vec![Tag::String("ws_symbiont_proj".into()),Tag::String("ws_symbiont_bullet".into())]));
  let Some(id)=host.summon(&dim,"minecraft:shulker_bullet",p,nbt)else{continue};
  let Some(e)=host.entity(id)else{continue};
  let Some(uuid)=e.uuid(host)else{let _=e.discard(host);continue};
  if !host.projectile(e).is_some_and(|v|v.set_owner(host,Some(boss))){let _=e.discard(host);continue}
  lock(&SYM_BULLETS).insert(id,SymBullet{uuid,owner,target:b.target,dimension:dim.clone(),expires:now.saturating_add(300)});launched+=1;
 }
 // Never replace bullets destroyed during the charge, or respawn a lost cast.
 if launched>0{play_sound(host,l,"minecraft:entity.shulker.shoot",[pos[0],pos[1]+2.2,pos[2]],2.,0.85);}
}

fn sym_bullet_cleanup(host:&mut dyn ServerHost,now:u64){
 if now%10!=0{return}
 let tracked:Vec<_>=lock(&SYM_BULLETS).iter().map(|(&id,b)|(id,b.clone())).collect();
 for (id,b) in tracked{
  let Some(e)=host.entity(id)else{lock(&SYM_BULLETS).remove(&id);continue};
  if e.uuid(host)!=Some(b.uuid)||!e.kind(host).is_some_and(|k|k.id(host)=="minecraft:shulker_bullet"){lock(&SYM_BULLETS).remove(&id);continue}
  let Some(l)=e.level(host)else{continue};
  let eligible=l.dimension_id()==b.dimension.as_str()&&l.online_players(host).unwrap_or_default().into_iter().any(|p|p.entity().uuid(host)==Some(b.target)&&sym_player_eligible(host,p,l));
  if now>=b.expires||!eligible {
   if e.discard(host){lock(&SYM_BULLETS).remove(&id);}
  }
 }
}

fn sym_nearest_player(host: &mut dyn ServerHost, level: LevelRef, pos: [f64; 3], max_dist: f64) -> Option<(u32, [f64; 3])> {
    let dim = level.dimension_id().to_string();
    let mut best: Option<(u32, [f64; 3], f64)> = None;
    for p in level.online_players(host).unwrap_or_default() {
        if !sym_player_eligible(host,p,level) { continue; }
        let pe = p.entity();
        let Some(pp) = pe.position(host) else { continue };
        if pe.level(host).map(|l| l.dimension_id().to_string() != dim).unwrap_or(true) { continue; }
        let d = ((pp[0]-pos[0]).powi(2) + (pp[1]-pos[1]).powi(2) + (pp[2]-pos[2]).powi(2)).sqrt();
        if d <= max_dist && best.map(|(_,_,bd)| d < bd).unwrap_or(true) {
            best = Some((pe.id(), pp, d));
        }
    }
    best.map(|(id, p, _)| (id, p))
}

fn sym_add_players_to_bar(host: &mut dyn ServerHost, bar_id: &str, level: LevelRef) {
    let players: Vec<PlayerRef> = level.online_players(host).unwrap_or_default();
    if let Some(bar) = host.boss_bar(bar_id) {
        for p in players { let _ = bar.add_player(host, p); }
    }
}

fn sym_ensure_bar(host: &mut dyn ServerHost, sid: u32, storm_id: u32, level: LevelRef) -> Option<String> {
    let bar_id = format!("wither_storm:sym_{sid}");
    let bar = match host.boss_bar(&bar_id) {
        Some(b) => b,
        None => match host.create_boss_bar(&bar_id, Text::literal("凋零共生体")) {
            Ok(Some(b)) => b,
            _ => return None,
        },
    };
    let _ = bar.set_color(host, BossBarColor::Purple);
    let _ = bar.set_overlay(host, BossBarOverlay::Progress);
    let _ = bar.set_darken_screen(host, false);
    let _ = bar.set_play_boss_music(host, false);
    let _ = bar.set_create_world_fog(host, false);
    let _ = bar.set_name(host, Text::literal(if storm_id == 0 { "凋零共生体" } else { "凋零共生体" }));
    sym_add_players_to_bar(host, &bar_id, level);
    Some(bar_id)
}

/// 召唤一只真正的原版凋零共生体实体。
fn spawn_symbiont(
    host: &mut dyn ServerHost,
    level: LevelRef,
    dim: &str,
    pos: [f64; 3],
    storm_id: u32,
    non_boss: bool,
    rush: bool,
) -> Option<u32> {
    let mut nbt = Compound::new();
    nbt.insert("CustomName".into(), text_component("凋零共生体"));
    nbt.insert("CustomNameVisible".into(), Tag::Byte(1));
    nbt.insert("PersistenceRequired".into(), Tag::Byte(1));
    nbt.insert("Invulnerable".into(), Tag::Byte(1));
    let mut tags = vec![Tag::String("ws_symbiont".into())];
    if storm_id != 0 { let pt = format!("ws_parent_{storm_id}"); tags.push(Tag::String(pt.as_str().into())); }
    if let Some(uuid)=host.entity(storm_id).and_then(|e|e.uuid(host)) {
        tags.push(Tag::String(format!("ws_sym_parent_{uuid:032x}").as_str().into()));
        // Bind the interior miniboss at summon time rather than a separate fallible tag write.
        if dim==BOWELS_DIM&&non_boss&&rush{tags.push(Tag::String(logic::core_owner_tag(uuid).as_str().into()));}
    }
    if non_boss { tags.push(Tag::String("ws_symbiont_nb".into())); }
    if rush { tags.push(Tag::String("ws_symbiont_rush".into())); }
    nbt.insert("Tags".into(), Tag::List(tags));
    let sid = host.summon(dim, SYMBIONT_TYPE, pos, nbt)?;
    let max_hp = if non_boss { SYMBIONT_HALF_HP } else { SYMBIONT_MAX_HP };
    if let Some(ent) = host.entity(sid) {
        if let Some(l) = host.living(ent) {
            let _ = l.set_attribute_base(host, "minecraft:max_health", max_hp as f64);
            let _ = l.set_attribute_base(host, "minecraft:attack_damage", 16.0);
            let _ = l.set_attribute_base(host, "minecraft:follow_range", 45.0);
            let _ = l.set_attribute_base(host, "minecraft:movement_speed", if rush { 0.22 } else { 0.15 });
            let _ = l.set_attribute_base(host, "minecraft:knockback_resistance", 0.6);
            let _ = l.set_health(host, max_hp);
        }
    }
    let now = *lock(&TICK_COUNTER);
    let seed = rnd64(now ^ (sid as u64).wrapping_mul(0x9e3779b97f4a7c15));
    let bar_id = if non_boss { None } else { sym_ensure_bar(host, sid, storm_id, level) };
    let st = SymbiontState {
        storm_id, stage: 0, stage_ticks: 0, spells_used: 0,
        spell_cd: if rush { 60 + (seed % 60) as u16 } else { 100 + (seed % 120) as u16 },
        casting: 0, cast_left: 0, target_id: None, non_boss, rush,
        half_limit: !non_boss, bar_id, last_hp: max_hp,
        summon_cd: 0, summon_left: 0, ambient_cd: 50 + (seed % 80) as u16, added_bar_players: 0, smash:None,
    };
    if let Some(e)=host.entity(sid){symbiont_friendly::mark(host,e);sym_save_checkpoint(host,e,&st);}
    lock(&SYMBIONTS).insert(sid, st);
    play_sound(host, level, "wither_storm:withered_symbiont_spawn", [pos[0], pos[1] + 1.5, pos[2]], 2.5, if non_boss { 1.15 } else { 0.9 });
    send_particles(host, level, 1, [pos[0], pos[1] + 1.5, pos[2]], [0.8, 1.2, 0.8], 0.25, 30);
    Some(sid)
}

fn sym_projectile(
    host: &mut dyn ServerHost,
    boss:EntityRef,
    dim: &str,
    kind: &str,
    from: [f64; 3],
    target: [f64; 3],
    speed: f64,
    blue: bool,
    extra_damage: Option<f64>,
) {
    let mut v = [target[0]-from[0], target[1]-from[1], target[2]-from[2]];
    let len = (v[0]*v[0]+v[1]*v[1]+v[2]*v[2]).sqrt().max(0.001);
    v = [v[0]/len*speed, v[1]/len*speed, v[2]/len*speed];
    let mut nbt = Compound::new();
    nbt.insert("Motion".into(), Tag::List(vec![
        Tag::Double(v[0].to_bits()), Tag::Double(v[1].to_bits()), Tag::Double(v[2].to_bits()),
    ]));
    if kind.contains("wither_skull") && blue { nbt.insert("dangerous".into(), Tag::Byte(1)); }
    let Some(u)=boss.uuid(host).filter(|u|*u!=0)else{return};
    nbt.insert("Owner".into(),Tag::IntArray(vec![(u>>96) as i32,(u>>64) as i32,(u>>32) as i32,u as i32]));
    nbt.insert("HasBeenShot".into(),Tag::Byte(1));
    if let Some(d) = extra_damage { nbt.insert("damage".into(), Tag::Double(d.to_bits())); }
    nbt.insert("Tags".into(), Tag::List(vec![Tag::String("ws_symbiont_proj".into())]));
    if let Some(id)=host.summon(dim,kind,from,nbt){if let Some(e)=host.entity(id){
        let owned=host.projectile(e).is_some_and(|p|p.owner(host)==Some(boss)||p.set_owner(host,Some(boss)));
        // A refused native owner must not leave a stray newly spawned shot.
        if !owned{let _=e.discard(host);}
    }}
}

/// 释放一个共生体法术（对应原版 WitheredSymbiontSpellTypes 的 10 个技能）。
fn cast_symbiont_spell(
    host: &mut dyn ServerHost,
    level: LevelRef,
    sid: u32,
    spell: u8,
    target_id: Option<u32>,
    second:bool,
    non_boss:bool,
    storm_id:u32,
    now:u64,
) {
    let Some(boss) = host.entity(sid) else { return };
    let Some(bpos) = boss.position(host) else { return };
    let dim = level.dimension_id().to_string();
    let tinfo = level.online_players(host).unwrap_or_default().into_iter()
        .find(|p|Some(p.entity().id())==target_id && sym_player_eligible(host,*p,level))
        .and_then(|p|p.entity().position(host).filter(|pos|logic::in_range(bpos,*pos,45.0)).map(|pos|(p.entity().id(),pos)));
    let target = tinfo.or_else(|| sym_nearest_player(host, level, bpos, 45.0));
    let eye = [bpos[0], bpos[1] + 2.0 * 1.8, bpos[2]];
    let Some((tid, tpos)) = target else { return };
    let taim = [tpos[0], tpos[1] + 1.0, tpos[2]];
    let flat = ((tpos[0]-bpos[0]).powi(2) + (tpos[2]-bpos[2]).powi(2)).sqrt().max(0.01);
    match spell {
        SPELL_FANGS => {
            // Native fangs have real warmup, visible rise and collision at
            // bite time. A player can step away; no direct magic hit is added.
            let seed=rnd64(now^u64::from(sid).rotate_left(27)^u64::from(tid));
            if let Some(owner)=boss.uuid(host){
                for (pos,delay) in logic::sym_fang_pattern(tpos,second,seed){
                    let Some(site)=sym_ground_site(host,level,pos,1)else{continue};
                    let mut nbt=Compound::new();
                    nbt.insert("Warmup".into(),Tag::Int(delay));
                    nbt.insert("Owner".into(),Tag::IntArray(vec![(owner>>96)as i32,(owner>>64)as i32,(owner>>32)as i32,owner as i32]));
                    nbt.insert("Tags".into(),Tag::List(vec![Tag::String("ws_symbiont_proj".into())]));
                    let _=host.summon(&dim,"minecraft:evoker_fangs",site,nbt);
                }
                if !non_boss&&logic::sym_fang_illager(rnd64(seed.wrapping_add(33))){
                    sym_summon_adds(host,level,sid,storm_id,second,true,now);
                }
            }
        }
        SPELL_SHULKER => {
            // Native Target/Owner UUID and flight step state; no remote damage.
            sym_shulker_launch(host,level,boss,tid,bpos,second,now);
        }
        SPELL_ARROWS => {
            let seed=rnd64(now^u64::from(sid).rotate_left(19)^u64::from(tid));
            for (from,aim,speed) in logic::sym_arrow_pattern(bpos,tpos,second,seed){
                let bp=from.map(|v|v.floor() as i32);
                if !level.is_loaded(host,bp)||!level.block(host,bp).is_some_and(|b|logic::repair_can_fill(&b.id(host))){continue}
                sym_projectile(host,boss,&dim,"minecraft:arrow",from,aim,speed,false,Some(4.0));
            }
            play_sound(host, level, "minecraft:entity.arrow.shoot", eye, 2.0, 1.0);
        }
        // Smash is scheduled and resolved by tick_symbiont_one on landing.
        SPELL_SMASH => {}
        SPELL_FIREBALLS => {
            for i in 0..3 {
                let spread = (i as f64 - 1.0) * 0.8;
                let from = [eye[0] + spread * 0.4, eye[1] + i as f64 * 0.15, eye[2] - spread * 0.4];
                sym_projectile(host, boss, &dim, "minecraft:small_fireball", from, [taim[0] + spread, taim[1], taim[2] + spread * 0.6], 1.2, false, None);
            }
            play_sound(host, level, "minecraft:entity.blaze.shoot", eye, 2.0, 0.9);
        }
        SPELL_SKULLS => {
            for i in 0..4 {
                let spread = (i as f64 - 1.5) * 0.75;
                let from = [eye[0] + spread * 0.6, eye[1] + (i % 2) as f64 * 0.4, eye[2]];
                sym_projectile(host, boss, &dim, "minecraft:wither_skull", from, [taim[0] + spread, taim[1], taim[2] + spread * 0.4], 1.25, i % 2 == 1, None);
            }
            play_sound(host, level, "wither_storm:wither_storm_shoot", eye, 3.0, 0.85);
        }
        SPELL_PULL => {
            let dx = (bpos[0]-tpos[0])/flat;
            let dz = (bpos[2]-tpos[2])/flat;
            if let Some(t) = host.entity(tid) {
                let _ = t.set_velocity(host, [dx * 1.15, 0.38, dz * 1.15]);
            }
            play_sound(host, level, "wither_storm:withered_symbiont_pull", eye, 2.5, 1.0);
            send_particles(host, level, 0, taim, [0.4, 0.6, 0.4], 0.1, 18);
        }
        SPELL_THROW => {
            let players: Vec<(u32, [f64; 3])> = level.online_players(host).unwrap_or_default().iter().filter_map(|p| {
                if !sym_player_eligible(host,*p,level) { return None; }
                let e = p.entity(); let pp = e.position(host)?;
                let d2 = (pp[0]-bpos[0]).powi(2) + (pp[1]-bpos[1]).powi(2) + (pp[2]-bpos[2]).powi(2);
                if d2 < 12.0 * 12.0 { Some((e.id(), pp)) } else { None }
            }).collect();
            for (pid, pp) in players {
                if let Some(pe) = host.entity(pid) {
                    let dx = pp[0]-bpos[0]; let dz = pp[2]-bpos[2];
                    let dl = (dx*dx+dz*dz).sqrt().max(0.5);
                    let _ = pe.set_velocity(host, [dx/dl * 1.1, 0.85, dz/dl * 1.1]);
                    let _ = pe.hurt(host, "minecraft:magic", 3.0, Some(boss), Some(boss));
                }
            }
            play_sound(host, level, "wither_storm:withered_symbiont_launch_mob", eye, 2.5, 1.0);
        }
        SPELL_BOMBING => {
            for i in 0..5 {
                let a = i as f64 * 0.9;
                let from = [taim[0] + a.cos() * 2.0, taim[1] + 6.0, taim[2] + a.sin() * 2.0];
                let off = [taim[0] + a.sin() * 1.0, taim[1], taim[2] + a.cos() * 1.0];
                sym_projectile(host, boss, &dim, "minecraft:small_fireball", from, off, 1.0, false, None);
            }
            play_sound(host, level, "minecraft:entity.blaze.shoot", eye, 2.0, 0.7);
        }
        SPELL_PULSE => {
            sym_pulse(host,level,boss,bpos,true);
            play_sound(host, level, "minecraft:entity.generic.explode", bpos, 2.0, 0.7);
            send_particles(host, level, 0, [bpos[0], bpos[1]+1.0, bpos[2]], [2.2, 1.2, 2.2], 0.35, 35);
        }
        _ => {}
    }
}

// Only use a real, loaded solid floor and empty volume around the requested
// feet height. Do not force chunks, spawn in walls, or use the bowels-specific Y.
fn sym_ground_site(host:&dyn ServerHost,level:LevelRef,pos:[f64;3],height:i32)->Option<[f64;3]>{
    if !pos.iter().all(|v|v.is_finite())||!(1..=3).contains(&height){return None}
    let [x,base,z]=pos.map(|v|v.floor()as i32);
    for dy in [0,-1,1,-2,2,-3,3,-4,4]{
        let y=base.saturating_add(dy);
        let floor=[x,y.saturating_sub(1),z];
        if !level.is_loaded(host,floor)||level.block_face_sturdy(host,floor,BlockFace::Up,SupportType::Full)!=Some(true){continue}
        if (0..height).all(|h|{let p=[x,y.saturating_add(h),z];level.is_loaded(host,p)&&level.block(host,p).is_some_and(|b|logic::repair_can_fill(&b.id(host)))}){
            return Some([pos[0],y as f64,pos[2]]);
        }
    }
    None
}

fn sym_summon_adds(host: &mut dyn ServerHost, level: LevelRef, sid: u32, storm_id: u32, second:bool, illager_only:bool, now:u64) {
    let Some(boss) = host.entity(sid) else { return };
    let Some(pos) = boss.position(host) else { return };
    let dim = level.dimension_id().to_string();
    let Some(uuid)=boss.uuid(host) else{return};
    let owner=logic::sym_owner_tag(uuid);
    let Some(ents)=level.all_entities(host) else{return};
    let existing=ents.iter().filter(|e|e.tags(host).map(|t|t.iter().any(|x|x==&owner)).unwrap_or(false)).count();
    if existing >= 8 { return; }
    let seed=rnd64(now^u64::from(sid).rotate_left(11)^(existing as u64).wrapping_mul(0x9e3779b97f4a7c15));
    let kind=logic::sym_add_kind(second,illager_only,seed);
    let angle=rnd01(seed)*std::f64::consts::TAU;
    let Some(sp)=(0..6).find_map(|i|{
        let a=angle+i as f64*std::f64::consts::TAU/6.;
        let site=sym_ground_site(host,level,[pos[0]+a.cos()*4.,pos[1],pos[2]+a.sin()*4.],2)?;
        let nearby=level.entities_in(host,[site[0]-0.8,site[1],site[2]-0.8],[site[0]+0.8,site[1]+2.,site[2]+0.8])?;
        if nearby.iter().any(|e|host.living(*e).is_some()&&e.is_alive(host)==Some(true)){return None}
        Some(site)
    })else{return};
    let mut nbt = Compound::new();
    let mut tags = vec![Tag::String("ws_symbiont_add".into()),Tag::String(SICKENED_TAG.into()),Tag::String(owner.as_str().into())];
    if storm_id != 0 { let pt = format!("ws_parent_{storm_id}"); tags.push(Tag::String(pt.as_str().into())); }
    nbt.insert("Tags".into(), Tag::List(tags));
    nbt.insert("PersistenceRequired".into(), Tag::Byte(1));
    if let Some(eid) = host.summon(&dim, kind, sp, nbt) {
        if let Some(ent) = host.entity(eid) {
            sickened::refresh_spawned_environment(host,ent);
            if let Some(l) = host.living(ent) {
                let _ = l.set_attribute_base(host, "minecraft:max_health", 24.0);
                let _ = l.set_health(host, 24.0);
            }
        }
        send_particles(host, level, 0, [sp[0], sp[1]+1.0, sp[2]], [0.5, 0.8, 0.5], 0.2, 14);
    }
}

fn sym_enter_vulnerable(host: &mut dyn ServerHost, ent: EntityRef, level: LevelRef, sid: u32) {
    let _ = ent.set_invulnerable(host, false);
    if let Some(pos) = ent.position(host) {
        play_sound(host, level, "wither_storm:withered_symbiont_power_down", [pos[0], pos[1]+1.5, pos[2]], 2.5, 0.85);
        send_particles(host, level, 1, [pos[0], pos[1]+1.0, pos[2]], [0.8, 1.0, 0.8], 0.2, 24);
    }
    let _ = sid;
}

fn sym_enter_attacking(host: &mut dyn ServerHost, ent: EntityRef, level: LevelRef) {
    let _ = ent.set_invulnerable(host, true);
    if let Some(pos) = ent.position(host) {
        play_sound(host, level, "wither_storm:withered_symbiont_prepare_spell", [pos[0], pos[1]+1.5, pos[2]], 2.5, 0.8);
    }
}

fn sym_smash_grounded(host:&dyn ServerHost,level:LevelRef,pos:[f64;3])->bool{
 sym_ground_site(host,level,pos,2).is_some_and(|p|(p[1]-pos[1]).abs()<=0.18)
}
fn sym_launch_smash(host:&mut dyn ServerHost,boss:EntityRef,level:LevelRef,pos:[f64;3],target:[f64;3])->bool{
 if !logic::in_range(pos,target,16.0)||!sym_smash_grounded(host,level,pos){return false}
 let dx=target[0]-pos[0];let dz=target[2]-pos[2];let d=(dx*dx+dz*dz).sqrt().max(0.5);
 let speed=(d/15.0).clamp(0.25,0.95);
 boss.set_velocity(host,[dx/d*speed,0.62,dz/d*speed])
}
fn sym_smash_impact(host:&mut dyn ServerHost,level:LevelRef,boss:EntityRef,center:[f64;3],smash:&logic::SymSmash){
 let radius=smash.radius();
 play_sound(host,level,"minecraft:entity.generic.explode",[center[0],center[1]+0.3,center[2]],2.5,0.8);
 send_particles(host,level,1,[center[0],center[1]+0.3,center[2]],[radius*0.45,0.35,radius*0.45],0.3,28);
 if smash.second {
  if let Some(key)=*lock(&SMASH_FLAME){
   let opts=ParticleOptions::simple(key);
   for i in 0..16 {let a=i as f64*std::f64::consts::TAU/16.;let p=[center[0]+radius*a.cos(),center[1]+0.2,center[2]+radius*a.sin()];
    let _=level.send_particles(host,&opts,None,p,[0.18,0.15,0.18],0.08,2);
   }
  }
 }
 for p in level.online_players(host).unwrap_or_default(){
  if !sym_player_eligible(host,p,level){continue}
  let e=p.entity();let Some(pp)=e.position(host)else{continue};
  if !logic::sym_smash_hits(center,pp,radius){continue}
  let dx=pp[0]-center[0];let dz=pp[2]-center[2];let d=(dx*dx+dz*dz).sqrt().max(0.5);
  if e.hurt(host,"minecraft:explosion",10.0,Some(boss),Some(boss))==Some(true){
   let _=e.set_velocity(host,[dx/d*0.8,0.45,dz/d*0.8]);
  }
 }
}
fn tick_symbiont_one(host: &mut dyn ServerHost, sid: u32, now: u64) {
    let Some(ent) = host.entity(sid) else {
        let st = lock(&SYMBIONTS).remove(&sid);
        if let Some(bar_id) = st.and_then(|s| s.bar_id) {
            if let Some(bar) = host.boss_bar(&bar_id) { let _ = bar.remove(host); }
        }
        return;
    };
    let Some(pos) = ent.position(host) else { return };
    let Some(level) = ent.level(host) else { return };
    let Some(snap) = lock(&SYMBIONTS).get(&sid).cloned() else { return };
    let hp = host.living(ent).and_then(|l| l.health(host)).unwrap_or(snap.last_hp);
    if hp <= 0.0 { return; }
    let max_hp = host.living(ent).and_then(|l| l.max_health(host)).unwrap_or(if snap.non_boss { SYMBIONT_HALF_HP } else { SYMBIONT_MAX_HP });
    let mut st = snap.clone();
    st.last_hp = hp;
    let bar_id = st.bar_id.clone();
    if let Some(ref bid) = bar_id {
        if now % 10 == 0 {
            if let Some(bar) = host.boss_bar(bid) {
                let _ = bar.set_max(host, max_hp.ceil().max(1.0) as i32);
                let _ = bar.set_value(host, hp.ceil().max(0.0) as i32);
            }
            sym_add_players_to_bar(host, bid, level);
        }
    }
    let target = sym_nearest_player(host, level, pos, 45.0);
    // Keep an eligible target through a cast; do not credit a spell with no eligible target.
    st.target_id = if st.casting!=0 {
        st.target_id.filter(|tid|level.online_players(host).unwrap_or_default().into_iter()
            .any(|p|p.entity().id()==*tid&&sym_player_eligible(host,p,level)
                &&p.entity().position(host).map(|q|logic::in_range(pos,q,45.0)).unwrap_or(false)))
            .or_else(||target.map(|(tid,_)|tid))
    } else {target.map(|(tid,_)|tid)};

    // 环境音
    st.ambient_cd = st.ambient_cd.saturating_sub(1);
    if st.ambient_cd == 0 {
        let r = rnd64(now ^ (sid as u64) << 7);
        st.ambient_cd = 140 + (r % 180) as u16;
        play_sound(host, level, "wither_storm:withered_symbiont_ambient", [pos[0], pos[1]+2.0, pos[2]], 2.0, 0.85 + (r % 30) as f32 * 0.01);
    }

    if st.stage == 0 {
        // Keep a chain local to the actual boss UUID and dimension.
        if let Some((uuid,dim,mut smash))=st.smash.take(){
            if ent.uuid(host)==Some(uuid)&&level.dimension_id()==dim.as_str()&&ent.kind(host).is_some_and(|k|k.id(host)==SYMBIONT_TYPE){
                let grounded=sym_smash_grounded(host,level,pos);
                let mut keep=true;
                match smash.tick(pos,grounded){
                    logic::SmashStep::Wait=>{},
                    logic::SmashStep::Impact=>{sym_smash_impact(host,level,ent,pos,&smash);keep=smash.remaining>0;},
                    logic::SmashStep::Relaunch=>{keep=target.is_some_and(|(_,p)|sym_launch_smash(host,ent,level,pos,p));if keep{smash.begin_jump(pos);}},
                    logic::SmashStep::Cancel=>keep=false,
                }
                if keep {st.smash=Some((uuid,dim,smash));}
            }
        }
        if st.spell_cd > 0 { st.spell_cd -= 1; }
        if st.casting != 0 {
            if st.cast_left > 0 { st.cast_left -= 1; }
            if st.casting==SPELL_SHULKER&&st.cast_left>0{
                let age=80u16.saturating_sub(st.cast_left);
                sym_orbit_step(host,level,ent,st.target_id,pos,age,now);
                if st.cast_left%4==0&&st.target_id.is_some(){sym_bullet_visual(host,level,pos,sid,logic::sym_second_phase(st.non_boss,hp,max_hp),age);}
            }
            // PulseSpell 的保护期：施法期间持续推开 6 格内实体。
            if st.casting == SPELL_PULSE && st.cast_left > 0 && now % 2 == 0 {
                sym_pulse(host,level,ent,pos,false);
            }
            if st.cast_left == 0 {
                let spell = st.casting;
                st.casting = 0;
                if st.target_id.is_none() {
                    st.spell_cd=20;
                } else {
                let second=logic::sym_second_phase(st.non_boss,hp,max_hp);
                if spell==SPELL_SMASH {
                    if let (Some(uuid),Some((_,p)))=(ent.uuid(host),target){
                        if sym_launch_smash(host,ent,level,pos,p){st.smash=Some((uuid,level.dimension_id().to_string(),logic::SymSmash::new(pos,second)));}
                    }
                } else {cast_symbiont_spell(host,level,sid,spell,st.target_id,second,st.non_boss,st.storm_id,now);}

                st.spells_used = st.spells_used.saturating_add(1).min(6);
                // 原版 setAndCastSpell：施法后若血量已到半血以下，解除半血锁（非最终波 Boss 模式）。
                if st.half_limit && hp <= max_hp * 0.5 {
                    st.half_limit = false;
                }
                let r = rnd64(now ^ (sid as u64).wrapping_mul(0x51ed));
                st.spell_cd = if st.rush { 100 + (r % 100) as u16 } else { 200 + (r % 200) as u16 };
                play_sound(host, level, "wither_storm:withered_symbiont_cast_spell", [pos[0], pos[1]+2.0, pos[2]], 2.5, 1.0);
                }
            }
        } else if st.spell_cd == 0 && st.smash.is_none() && target.is_some() {
            let r = rnd64(now.wrapping_mul(3) ^ (sid as u64).wrapping_mul(0x9e37));
            let spell = match r % 10 { 0 => SPELL_FANGS, 1 => SPELL_SHULKER, 2 => SPELL_ARROWS, 3 => SPELL_SMASH, 4 => SPELL_FIREBALLS, 5 => SPELL_SKULLS, 6 => SPELL_PULL, 7 => SPELL_THROW, 8 => SPELL_BOMBING, _ => SPELL_PULSE };
            st.casting = spell;
            st.cast_left = spell_time(spell);
            if spell==SPELL_SHULKER {if let Some((tid,_))=target{sym_orbit_start(host,level,ent,tid,pos,logic::sym_second_phase(st.non_boss,hp,max_hp),now);}}
            play_sound(host, level, "wither_storm:withered_symbiont_prepare_spell", [pos[0], pos[1]+2.0, pos[2]], 2.5, 1.0);
        }
        // 六次法术后进入召唤/易伤循环
        if st.smash.is_none() && logic::sym_should_transition(st.spells_used,st.casting) {
            if st.non_boss {
                st.stage = 2; st.stage_ticks = 0;
                st.half_limit = false;
                sym_enter_vulnerable(host, ent, level, sid);
            } else {
                st.stage = 1; st.stage_ticks = 0; st.summon_left = 4; st.summon_cd = 0;
            }
        }
        if st.stage != 2 && now % 20 == 0 { let _ = ent.set_invulnerable(host, true); }
    } else if st.stage == 1 {
        let _ = ent.set_invulnerable(host, true);
        st.stage_ticks += 1;
        if st.summon_cd == 0 && st.summon_left > 0 {
            sym_summon_adds(host,level,sid,st.storm_id,logic::sym_second_phase(st.non_boss,hp,max_hp),false,now);
            st.summon_left -= 1;
            st.summon_cd = 14;
        } else if st.summon_cd > 0 { st.summon_cd -= 1; }
        if st.stage_ticks >= 70 {
            st.stage = 2; st.stage_ticks = 0;
            st.half_limit = false;
            sym_enter_vulnerable(host, ent, level, sid);
        }
    } else {
        // VULNERABLE：原地僵直、可受击 4800 tick；到期回到攻击循环。
        st.stage_ticks += 1;
        let _ = ent.set_invulnerable(host, false);
        if now % 10 == 0 {
            if let Some(k) = host.effect_key("minecraft:slowness") {
                if let Some(l) = host.living(ent) { let _ = l.add_effect(host, &ActiveEffect::new(k, 25, 255, false, false, true)); }
            }
        }
        let _ = ent.set_velocity(host, [0.0, -0.08, 0.0]);
        if st.stage_ticks >= 4800 {
            st.stage = 0; st.stage_ticks = 0; st.spells_used = 0; st.spell_cd = 80;
            sym_enter_attacking(host, ent, level);
        }
    }

    if now%20==0 || st.stage!=snap.stage || st.casting!=snap.casting || st.spells_used!=snap.spells_used {
        sym_save_checkpoint(host,ent,&st);
    }
    // 写回状态；若实体在回调期间已死亡移除，不要复活记录。
    let mut map = lock(&SYMBIONTS);
    if let Some(slot) = map.get_mut(&sid) { *slot = st; }
}

fn adopt_symbionts(host: &mut dyn ServerHost, now: u64) {
    let storm_ids: Vec<u32> = lock(&STORMS).keys().copied().collect();
    let mut dims: Vec<(LevelRef, String)> = Vec::new();
    // Scan every online dimension even if a storm is active elsewhere.
    for p in host.players().server_players().to_vec() {
        if let Some(lv)=p.entity().level(host) {
            let d=lv.dimension_id().to_string();
            if !dims.iter().any(|(_,x)|x==&d){dims.push((lv,d));}
        }
    }
    for id in &storm_ids {
        if let Some(ent) = host.entity(*id) {
            if let Some(lv) = ent.level(host) {
                let d = lv.dimension_id().to_string();
                if !dims.iter().any(|(_, x)| x == &d) { dims.push((lv, d)); }
            }
        }
        if let Some(cid) = lock(&STORMS).get(id).and_then(|s| s.core_id) {
            if let Some(core) = host.entity(cid) {
                if let Some(lv) = core.level(host) {
                    let d = lv.dimension_id().to_string();
                    if !dims.iter().any(|(_, x)| x == &d) { dims.push((lv, d)); }
                }
            }
        }
    }
    for (level, _) in dims {
        let Some(ents) = level.all_entities(host) else { continue };
        for e in ents {
            if !e.kind(host).map(|k|k.id(host)==SYMBIONT_TYPE).unwrap_or(false){continue}
            symbiont_friendly::mark(host,e);
            let Some(tags) = e.tags(host) else { continue };
            let storm_id=sym_parent_id(host,&tags,&storm_ids);
            if storm_id!=0 && sym_parent_uuid(&tags).is_none(){
                if let Some(uuid)=host.entity(storm_id).and_then(|p|p.uuid(host)){
                    let _=e.add_tag(host,&format!("ws_sym_parent_{uuid:032x}"));
                }
            }
            if let Some(st)=lock(&SYMBIONTS).get_mut(&e.id()) {
                st.storm_id=storm_id;
                continue;
            }
            // Also support the existing registered entity when summoned directly.
            if !tags.iter().any(|t|t=="ws_symbiont") && !e.add_tag(host,"ws_symbiont"){continue}

            let non_boss = tags.iter().any(|t| t == "ws_symbiont_nb");
            let rush = tags.iter().any(|t| t == "ws_symbiont_rush");
            let hp = host.living(e).and_then(|l| l.health(host)).unwrap_or(if non_boss { SYMBIONT_HALF_HP } else { SYMBIONT_MAX_HP });
            let max_hp = if non_boss { SYMBIONT_HALF_HP } else { SYMBIONT_MAX_HP };
            let bar_id = if non_boss { None } else { sym_ensure_bar(host, e.id(), storm_id, level) };
            let seed = rnd64(now ^ (e.id() as u64).wrapping_mul(0x9e37));
            let mut st=SymbiontState {
                storm_id, stage: 0, stage_ticks: 0, spells_used: 0,
                spell_cd: 80 + (seed % 100) as u16, casting: 0, cast_left: 0, target_id: None,
                non_boss, rush, half_limit: !non_boss && hp > SYMBIONT_HALF_HP + 0.01,
                bar_id, last_hp: hp, summon_cd: 0, summon_left: 0,
                ambient_cd: 80 + (seed % 80) as u16, added_bar_players: 0, smash:None,
            };
            if let Some(c)=tags.iter().find_map(|t|t.strip_prefix(SYM_CHECKPOINT_TAG).and_then(logic::SymCheckpoint::decode)){
                st.restore(c);
            }
            let _=e.set_invulnerable(host,st.stage!=2);
            sym_save_checkpoint(host,e,&st);
            lock(&SYMBIONTS).insert(e.id(),st);
            let _ = max_hp;
        }
    }
}

/// 原版 SymbiontSummoningManager：风暴达到阶段 5 末段（consumed ≥ 351400）后，
/// 若附近没有共生体则约每 60~180 秒检查一次，召唤后在 10~20 分钟内不再召唤。
fn cancel_symbiont_summon_schedule(){lock(&SUM_NEXT_CHECK).clear();}
fn tick_symbiont_summon_manager(host: &mut dyn ServerHost, now: u64) {
    // Only optional storm summons, never the mandatory bowels recovery,
    // manual summon command or existing entities.
    if !server_config::current().can_summon_symbiont{return}
    let storm_ids: Vec<u32> = lock(&STORMS).keys().copied().collect();
    for sid in storm_ids {
        let Some((stage, consumed, dying)) = lock(&STORMS).get(&sid).map(|s| (s.stage, s.consumed, s.dying)) else { continue };
        if stage < 13 || consumed < 351400 || dying || grace_active(sid) { continue; }
        if lock(&SYMBIONTS).values().any(|s| s.storm_id == sid) { continue; }
        let due = { let mut m = lock(&SUM_NEXT_CHECK); let v = m.entry(sid).or_insert_with(|| now + 1200 + (rnd64(now ^ sid as u64) % 2400)); *v };
        if now < due { continue; }
        let Some(storm) = host.entity(sid) else { continue };
        let Some(level) = storm.level(host) else { continue };
        let Some(spos) = storm.position(host) else { continue };
        let dim = level.dimension_id().to_string();
        // 不在未加载区块强制加载；找最近的玩家作为方向/落点参考。
        let Some((_pid, ppos)) = sym_nearest_player(host, level, spos, 256.0) else {
            lock(&SUM_NEXT_CHECK).insert(sid, now + 1200);
            continue;
        };
        let dx = ppos[0] - spos[0]; let dz = ppos[2] - spos[2];
        let dl = (dx*dx+dz*dz).sqrt().max(0.01);
        let x = spos[0] + dx/dl * 30.0;
        let z = spos[2] + dz/dl * 30.0;
        let ix = x.floor() as i32; let iz = z.floor() as i32; let iy = ppos[1].floor() as i32;
        if !level.is_loaded(host, [ix, iy, iz]) {
            lock(&SUM_NEXT_CHECK).insert(sid, now + 600);
            continue;
        }
        let gy = surface_y(host, level, ix, iz, iy).map(|y| y as f64 + 1.0).unwrap_or(ppos[1] + 0.2);
        let spawn_pos = [ix as f64 + 0.5, gy, iz as f64 + 0.5];
        if spawn_symbiont(host, level, &dim, spawn_pos, sid, false, false).is_some() {
            play_sound(host, level, "wither_storm:withered_symbiont_summon", [spos[0], spos[1]+20.0, spos[2]], 5.0, 0.8);
            for p in level.online_players(host).unwrap_or_default() {
                let _ = p.action_bar(host, Text::literal("风暴深处传来嘶吼：一只凋零共生体在附近苏醒了！"));
            }
            let r = rnd64(now ^ (sid as u64).wrapping_mul(17));
            lock(&SUM_NEXT_CHECK).insert(sid, now + 12000 + (r % 12000));
        } else {
            lock(&SUM_NEXT_CHECK).insert(sid, now + 1200);
        }
    }
}

fn tick_symbionts(host: &mut dyn ServerHost, now: u64) {
    sym_bullet_cleanup(host,now);
    if now%10==0{
        let old:Vec<_>=lock(&SYM_ORBIT).iter().filter(|(_,b)|now>=b.expires).map(|(&id,b)|(id,b.clone())).collect();
        for (id,b) in old{sym_orbit_remove(host,id,&b);}
    }
    // 没有共生体时每 tick 只做一次轻量空判断；周期任务（召唤检查/孤儿血条/接管扫描）都在 20 的倍数执行。
    if now % 20 != 0 && lock(&SYMBIONTS).is_empty() { return; }
    if now % 200 == 0 && (lock(&SYMBIONTS).is_empty() || now % 600 == 0) {
        adopt_symbionts(host, now);
    }
    let ids: Vec<u32> = lock(&SYMBIONTS).keys().copied().collect();
    for sid in ids { tick_symbiont_one(host, sid, now); }
    if now % 200 == 0 {
        // 清理存档里残留、但对应实体已不存在的共生体 Boss 条。
        for bar in host.boss_bars() {
            if let Some(id) = bar.id(host) {
                if let Some(rest) = id.strip_prefix("wither_storm:sym_") {
                    let sid = rest.parse::<u32>().unwrap_or(0);
                    if sid == 0 || host.entity(sid).is_none() {
                        let _ = bar.remove(host);
                    }
                }
            }
        }
    }
    if now % 20 == 0 { tick_symbiont_summon_manager(host, now); }
}

// ---------------------------------------------------------------------------
// 原版 BowelsBossFightStages：腹腔核心战三波凋零病小怪，第二波结束出共生体
// ---------------------------------------------------------------------------
type CoreFight=logic::CoreCheckpoint;
static CORE_FIGHTS: LazyLock<Mutex<HashMap<u32, CoreFight>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
// Consecutive confirmed missing observations (an ephemeral recovery timer, never a defeat flag).
static CORE_SYM_MISSING:LazyLock<Mutex<HashMap<u32,u16>>>=LazyLock::new(||Mutex::new(HashMap::new()));
const CORE_STATE_TAG:&str="ws_corestate_";
fn save_core_fight(host:&mut dyn ServerHost,core:EntityRef,f:CoreFight){
    let tag=format!("{CORE_STATE_TAG}{}",f.encode());
    let Some(tags)=core.tags(host) else{return};
    if !tags.iter().any(|t|t==&tag)&&!core.add_tag(host,&tag){return}
    for old in tags.iter().filter(|t|t.starts_with(CORE_STATE_TAG)&&*t!=&tag){let _=core.remove_tag(host,old);}
}
fn core_owner_uuid(tags:&[String])->Option<u128>{
    tags.iter().find_map(|t|t.strip_prefix("ws_core_owner_").and_then(|x|u128::from_str_radix(x,16).ok()))
}
fn restore_core(host:&mut dyn ServerHost,storm_id:u32,core:EntityRef,tags:&[String]){
    let hp=host.living(core).and_then(|l|l.health(host)).unwrap_or(100.0);
    let mut f=tags.iter().find_map(|t|t.strip_prefix(CORE_STATE_TAG).and_then(logic::CoreCheckpoint::decode))
        .unwrap_or_else(||{
            let mut c=CoreFight::initial();c.begin(logic::core_wave_for_health(hp));c
        });
    if f.ready {f.begin(logic::core_wave_for_health(hp));}
    if let Some(st)=lock(&STORMS).get_mut(&storm_id){st.core_id=Some(core.id());st.core_hp=hp;st.hole_open=true;}
    lock(&CORE_FIGHTS).insert(storm_id,f);
    lock(&CORE_SYM_MISSING).remove(&storm_id);
    save_core_fight(host,core,f);
}
/// Only spawn when the arena chunk is loaded and its entity list could be inspected.
fn find_or_spawn_core(host:&mut dyn ServerHost,storm_id:u32,pos:[f64;3],allow_spawn:bool)->Option<(u32,bool)>{
    let level=host.level(BOWELS_DIM)?;
    if !level.is_loaded(host,pos.map(|v|v.floor() as i32)){return None}
    let uuid=host.entity(storm_id)?.uuid(host)?;
    let owner=logic::core_owner_tag(uuid);
    let ents=level.all_entities(host)?;
    let mut legacy=Vec::new();
    let mut occupied=false;
    for e in ents {
        let Some(tags)=e.tags(host) else{continue};
        if !tags.iter().any(|t|t=="ws_core")||!e.kind(host).map(|k|k.id(host)=="minecraft:husk").unwrap_or(false){continue}
        if tags.iter().any(|t|t==&owner) {
            restore_core(host,storm_id,e,&tags);return Some((e.id(),false))
        }
        if e.position(host).is_some_and(|p|arena_at(p)==arena_at(pos)){
            if core_owner_uuid(&tags).is_none()&&arena_at(pos)==[0,0]{legacy.push((e,tags));}else{occupied=true;}
        }
    }
    // Old single-arena saves have numeric parent IDs only. Migrate only an unambiguous core.
    let eligible=lock(&STORMS).values().filter(|s|s.stage>=15&&!s.dying).count();
    if eligible==1&&legacy.len()==1&&!occupied{
        let (e,mut tags)=legacy.pop()?;
        if !e.add_tag(host,&owner){return None}
        tags.push(owner.clone());
        // Retag loaded legacy visual/wave entities carrying the same legacy parent ID.
        if let Some(parent)=tags.iter().find_map(|t|t.strip_prefix("ws_parent_")).map(str::to_owned){
            if let Some(ents)=level.all_entities(host){
                for m in ents {
                    let Some(mt)=m.tags(host) else{continue};
                    if mt.iter().any(|t|t==&format!("ws_core_vis_{parent}")) {
                        let _=m.add_tag(host,&owner);let _=m.add_tag(host,"ws_core_visual");
                    } else if mt.iter().any(|t|t=="ws_core_mob")&&mt.iter().any(|t|t==&format!("ws_parent_{parent}")){
                        let _=m.add_tag(host,&owner);
                    }
                }
            }
        }
        restore_core(host,storm_id,e,&tags);return Some((e.id(),false))
    }
    // The current package contains one arena; never put another core on top of an existing one.
    if !allow_spawn||occupied||!legacy.is_empty()||!lock(&PODIUM_READY).contains(&arena_at(pos)){return None}
    summon_storm_core(host,storm_id,pos,BOWELS_DIM).map(|id|(id,true))
}
// Arena waves must spawn below the dome, not on the roof returned by a generic surface scan.
fn core_wave_spawn_pos(host:&dyn ServerHost,level:LevelRef,center:[f64;3],angle:f64,radius:f64)->Option<[f64;3]>{
    logic::core_spawn_candidates(center,angle,radius).into_iter()
        .find_map(|[x,z]|core_spawn_clearance(host,level,x,z,3))
}
fn core_spawn_clearance(host:&dyn ServerHost,level:LevelRef,x:i32,z:i32,height:i32)->Option<[f64;3]>{
    for (dx,dz) in [(0,0),(1,0),(-1,0),(0,1),(0,-1),(2,0),(-2,0),(0,2),(0,-2)]{
        let (x,z)=(x+dx,z+dz);
        for y in 128..=136 {
            if !level.is_loaded(host,[x,y,z]){continue}
            let air=|p|level.block(host,p).map(|k|logic::repair_can_fill(&k.id(host))).unwrap_or(false);
            let solid=level.block(host,[x,y-1,z]).map(|k|{let n=k.id(host);!logic::repair_can_fill(&n)&&!matches!(n.as_str(),"minecraft:lava"|"minecraft:water")}).unwrap_or(false);
            if solid&&(0..height).all(|dy|air([x,y+dy,z])){
                return Some([x as f64+0.5,y as f64,z as f64+0.5]);
            }
        }
    }
    None
}
fn spawn_core_wave_mob(host: &mut dyn ServerHost, level: LevelRef, core_pos: [f64; 3], storm_id: u32, wave: u8, seq: u8) -> bool {
    let dim = level.dimension_id().to_string();
    let kinds = ["minecraft:zombie", "minecraft:skeleton", "minecraft:spider", "minecraft:creeper", "minecraft:pillager", "minecraft:vindicator"];
    let kind = kinds[(seq as usize + wave as usize * 2) % kinds.len()];
    let a = seq as f64 * 1.7 + wave as f64 * 0.9;
    let Some(sp)=core_wave_spawn_pos(host,level,core_pos,a,8.)else{return false};
    let bonus = match wave { 1 => 2.0, 2 => 4.0, _ => 8.0 };
    let mut nbt = Compound::new();
    let Some(uuid)=host.entity(storm_id).and_then(|e|e.uuid(host)) else{return false};
    let owner=logic::core_owner_tag(uuid);
    let mut tags = vec![Tag::String("ws_core_mob".into()), Tag::String("ws_sickened".into()),Tag::String(owner.as_str().into())];
    if storm_id != 0 { let pt = format!("ws_parent_{storm_id}"); tags.push(Tag::String(pt.as_str().into())); }
    nbt.insert("Tags".into(), Tag::List(tags));
    nbt.insert("PersistenceRequired".into(), Tag::Byte(1));
    if let Some(eid) = host.summon(&dim, kind, sp, nbt) {
        if let Some(ent) = host.entity(eid) {
            sickened::refresh_spawned_environment(host,ent);
            if let Some(l) = host.living(ent) {
                let base = if kind.ends_with("spider") { 16.0 } else if kind.ends_with("creeper") { 20.0 } else { 20.0 };
                let hp = base + bonus;
                let _ = l.set_attribute_base(host, "minecraft:max_health", hp as f64);
                let _ = l.set_health(host, hp);
                if let Some(k) = host.effect_key("minecraft:glowing") {
                    let _ = l.add_effect(host, &ActiveEffect::new(k, 600, 0, false, true, true));
                }
            }
        }
        send_particles(host, level, 1, [sp[0],sp[1]+0.6,sp[2]], [0.5, 0.7, 0.5], 0.15, 10);
        true
    } else { false }
}

const CORE_BASE:[f64;3]=[8.5,141.0,8.5];
type Arena=[i32;2];
fn arena_at(pos:[f64;3])->Arena{logic::arena_at(pos)}
fn arena_pos(p:[f64;3],a:Arena)->[f64;3]{[p[0]+a[0] as f64,p[1],p[2]+a[1] as f64]}
fn arena_block(p:[i32;3],a:Arena)->[i32;3]{[p[0]+a[0],p[1],p[2]+a[1]]}
fn arena_tag(a:Arena)->String{format!("ws_arena_{}_{}",a[0],a[1])}
fn storm_arena(host:&dyn ServerHost,ent:EntityRef)->Arena{
    ent.tags(host).and_then(|t|t.iter().find_map(|s|{
        let (x,z)=s.strip_prefix("ws_arena_")?.split_once('_')?;
        let a=[x.parse().ok()?,z.parse().ok()?];logic::valid_arena(a).then_some(a)
    })).unwrap_or([0,0])
}
fn ensure_storm_arena(host:&mut dyn ServerHost,ent:EntityRef){
    if ent.tags(host).is_some_and(|t|t.iter().any(|v|v.starts_with("ws_arena_"))){return}
    if let Some(u)=ent.uuid(host){
        let ids:Vec<_>=lock(&STORMS).keys().copied().collect();
        let occupied:Vec<_>=ids.into_iter().filter(|id|*id!=ent.id()).filter_map(|id|host.entity(id)).map(|e|storm_arena(host,e)).collect();
        let mut arena=logic::arena_for_uuid(u);
        // The two loaded storm encounters must never claim the same slot.
        for _ in 0..8{if !occupied.contains(&arena){if ent.add_tag(host,&arena_tag(arena)){let _=ent.add_tag(host,"ws_layout_3");}break}arena=logic::next_arena(arena);}
    }
}
fn storm_arena_layout(host:&dyn ServerHost,ent:EntityRef)->u8{
    ent.tags(host).map(|t|logic::arena_layout_from_tag(&t)).unwrap_or(1)
}
fn core_guard_slot(tags:&[String])->Option<u8>{
    tags.iter().find_map(|t|t.strip_prefix("ws_core_guard_").and_then(|v|v.parse::<u8>().ok())).filter(|v|*v<logic::CORE_GUARD_COUNT)
}
fn sync_core_carrier(host:&mut dyn ServerHost,core:EntityRef,level:LevelRef,owner:&str,storm_id:u32,f:CoreFight,now:u64){
    let Some(pos)=core.position(host)else{return};
    let base=arena_pos(CORE_BASE,arena_at(pos));
    let target=[base[0],logic::core_next_height(pos[1],base[1],f.ready),base[2]];
    if !logic::in_range(pos,target,0.001) {let _=core.teleport_to(host,target,None);}
    let target=core.position(host).unwrap_or(pos);
    // Synchronize existing display during motion, repair missing carrier after successful entity scan.
    if now%5!=0{return}
    let Some(ents)=level.all_entities(host)else{return};
    let mut found=false;
    for e in ents{
        let Some(t)=e.tags(host)else{continue};
        if !t.iter().any(|v|v==owner)||!t.iter().any(|v|v=="ws_core_visual"){continue}
        if !e.kind(host).map(|k|k.id(host)=="minecraft:command_block_minecart").unwrap_or(false){continue}
        if found{let _=e.discard(host);continue}
        found=true;
        let _=e.teleport_to(host,target,None);
        let _=e.set_velocity(host,[0.;3]);
    }
    if !found&&level.is_loaded(host,target.map(|v|v.floor() as i32)){
        let mut nbt=Compound::new();
        nbt.insert("Tags".into(),Tag::List(vec![Tag::String(owner.into()),Tag::String("ws_core_visual".into()),Tag::String(format!("ws_core_vis_{storm_id}").as_str().into())]));
        nbt.insert("NoGravity".into(),Tag::Byte(1));nbt.insert("Invulnerable".into(),Tag::Byte(1));nbt.insert("Silent".into(),Tag::Byte(1));
        let _=host.summon(BOWELS_DIM,"minecraft:command_block_minecart",target,nbt);
    }
}
fn core_guard_anchor(host:&dyn ServerHost,level:LevelRef,slot:u8,arena:Arena)->Option<[f64;3]>{
    let pos=arena_pos(logic::core_guard_position(slot)?,arena);
    let x=pos[0].floor() as i32;let z=pos[2].floor() as i32;let y=pos[1] as i32;
    // Shulker shell attachment runs even with NoAI. Use an actually loaded floor and clear lid space.
    for (dx,dz) in [(0,0),(1,0),(-1,0),(0,1),(0,-1),(1,1),(-1,-1)]{
        let p=[x+dx,y,z+dz];
        if !level.is_loaded(host,p){continue}
        let clear=|q|level.block(host,q).map(|k|k.id(host).ends_with("air")).unwrap_or(false);
        let ground=level.block(host,[p[0],y-1,p[2]]).map(|k|k.id(host)).unwrap_or_default();
        if matches!(ground.as_str(),"wither_storm:hardened_flesh_block"|"wither_storm:infected_flesh_block"|"wither_storm:tainted_flesh_block")&&clear(p)&&clear([p[0],y+1,p[2]]){
            return Some([p[0] as f64+0.5,y as f64,p[2] as f64+0.5]);
        }
    }
    None
}
fn spawn_core_guard(host:&mut dyn ServerHost,level:LevelRef,owner:&str,slot:u8,arena:Arena)->Option<u32>{
    let pos=core_guard_anchor(host,level,slot,arena)?;
    let mut nbt=Compound::new();
    nbt.insert("Tags".into(),Tag::List(vec![Tag::String(owner.into()),Tag::String(format!("ws_core_guard_{slot}").as_str().into())]));
    nbt.insert("CustomName".into(),text_component("腹腔守卫"));
    nbt.insert("CustomNameVisible".into(),Tag::Byte(1));
    nbt.insert("NoAI".into(),Tag::Byte(1));nbt.insert("NoGravity".into(),Tag::Byte(1));
    nbt.insert("Peek".into(),Tag::Byte(100));
    nbt.insert("PersistenceRequired".into(),Tag::Byte(1));
    let id=host.summon(level.dimension_id(),"minecraft:shulker",pos,nbt)?;
    if let Some(e)=host.entity(id){
        if let Some(l)=host.living(e){
            let _=l.set_attribute_base(host,"minecraft:max_health",24.0);
            let _=l.set_health(host,24.0);
        }
    }
    Some(id)
}
fn tick_core_guards(host:&mut dyn ServerHost,level:LevelRef,owner:&str,f:CoreFight,now:u64,arena:Arena){
    if f.wave!=3||f.ready||now%10!=0{return}
    let Some(ents)=level.all_entities(host)else{return};
    let mut slots:[Option<EntityRef>;3]=[None;3];
    for e in ents{
        let Some(t)=e.tags(host)else{continue};
        if !t.iter().any(|v|v==owner){continue}
        let Some(slot)=core_guard_slot(&t)else{continue};
        if f.guard_defeated(slot){let _=e.discard(host);continue}
        if slots[slot as usize].is_some(){let _=e.discard(host);continue}
        slots[slot as usize]=Some(e);
    }
    for slot in 0..logic::CORE_GUARD_COUNT{
        if f.guard_defeated(slot){continue}
        let Some(e)=slots[slot as usize].or_else(||spawn_core_guard(host,level,owner,slot,arena).and_then(|id|host.entity(id))) else{continue};
        let Some(mut anchor)=e.position(host)else{continue};
        if let Some(home)=core_guard_anchor(host,level,slot,arena){
            if !logic::in_range(anchor,home,0.6)&&e.teleport_to(host,home,None){
                anchor=home;
                let mut nbt=Compound::new();nbt.insert("Peek".into(),Tag::Byte(100));
                let _=e.merge_nbt(host,nbt);
            }
        }
        if let Some((pid,pos))=sym_nearest_player(host,level,anchor,22.0){
            if let Some(p)=host.entity(pid){
                let target=[anchor[0],anchor[1]+0.8,anchor[2]];
                let _=p.set_velocity(host,logic::pull_velocity(pos,target,0.42));
                if now%20==0&&logic::in_range(anchor,pos,4.0){let _=p.hurt(host,"minecraft:magic",3.0,Some(e),Some(e));}
                send_particles(host,level,0,target,[0.4,0.4,0.4],0.06,5);
            }
        }
    }
}
fn core_guard_death(host:&mut dyn ServerHost,dead:EntityRef,tags:&[String],slot:u8){
    let Some(uuid)=core_owner_uuid(tags)else{return};
    let owner=logic::core_owner_tag(uuid);
    let Some(level)=dead.level(host)else{return};
    let Some(ents)=level.all_entities(host)else{return};
    for core in ents{
        let Some(ct)=core.tags(host)else{continue};
        if !ct.iter().any(|t|t=="ws_core")||!ct.iter().any(|t|t==&owner){continue}
        let parent={lock(&STORMS).iter().find(|(_,s)|s.core_id==Some(core.id())).map(|(&id,_)|id)};
        let cached=parent.and_then(|id|lock(&CORE_FIGHTS).get(&id).copied());
        let Some(mut f)=cached.or_else(||ct.iter().find_map(|t|t.strip_prefix(CORE_STATE_TAG).and_then(CoreFight::decode)))else{return};
        f.defeat_guard(slot);
        save_core_fight(host,core,f);
        if let Some(id)=parent{lock(&CORE_FIGHTS).insert(id,f);}
        if let Some(pos)=dead.position(host){send_particles(host,level,0,pos,[0.6,0.6,0.6],0.2,20);}
        break
    }
}
const CORE_DEFENDER_TYPE:&str="wither_storm:bowels_defender";
static CORE_DEFENSE_WARN:LazyLock<Mutex<HashMap<u32,(u8,u64,logic::DefenseAim)>>>=LazyLock::new(||Mutex::new(HashMap::new()));
const CORE_DEFENDER_PART_TYPE:&str="wither_storm:bowels_defender_segment";
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
struct DefenderLink{root:u32,root_uuid:u128,owner:u128}
static CORE_DEFENSE_ROOTS:LazyLock<Mutex<HashMap<u32,DefenderLink>>>=LazyLock::new(||Mutex::new(HashMap::new()));
static CORE_DEFENSE_PARTS:LazyLock<Mutex<HashMap<u32,DefenderLink>>>=LazyLock::new(||Mutex::new(HashMap::new()));
type DefenderHitKey=(u32,u128,u128,i32,String);
static CORE_DEFENSE_HITS:LazyLock<Mutex<HashMap<DefenderHitKey,logic::DefenderHit>>>=LazyLock::new(||Mutex::new(HashMap::new()));
static CORE_DEFENSE_FORWARDING:LazyLock<Mutex<Option<u32>>>=LazyLock::new(||Mutex::new(None));
fn defense_part(tags:&[String])->Option<(u128,usize)>{tags.iter().find_map(|s|logic::parse_defender_part_tag(s))}
fn defender_link(host:&mut dyn ServerHost,e:EntityRef,owner:u128)->Option<DefenderLink>{
    let root_uuid=e.uuid(host)?;
    if root_uuid==0||e.is_alive(host)!=Some(true)||!e.kind(host).is_some_and(|k|k.id(host)==CORE_DEFENDER_TYPE){return None}
    Some(DefenderLink{root:e.id(),root_uuid,owner})
}
fn defender_forget_root(host:&mut dyn ServerHost,e:EntityRef){
    lock(&CORE_DEFENSE_WARN).remove(&e.id());
    lock(&CORE_DEFENSE_ROOTS).remove(&e.id());
    let Some(uuid)=e.uuid(host)else{return};
    let parts:Vec<_>={
        let mut map=lock(&CORE_DEFENSE_PARTS);
        let ids=map.iter().filter(|(_,l)|l.root_uuid==uuid).map(|(&id,_)|id).collect::<Vec<_>>();
        for id in &ids{map.remove(id);}ids
    };
    for id in parts{
        if let Some(part)=host.entity(id){
            if part.tags(host).as_ref().and_then(|t|defense_part(t)).is_some_and(|(root,_)|root==uuid){let _=part.discard(host);}
        }
    }
    lock(&CORE_DEFENSE_HITS).retain(|(_,root,_,_,_),_|*root!=uuid);
}
fn defender_anchor(host:&mut dyn ServerHost,e:EntityRef,arena:Arena)->Option<[f64;3]>{
    let tags=e.tags(host)?;
    let current=e.position(host)?;
    let prior=tags.iter().find_map(|t|{
        let mut v=t.strip_prefix("ws_def_anchor_")?.split('_');
        let x=v.next()?.parse::<i32>().ok()?;let y=v.next()?.parse::<i32>().ok()?;let z=v.next()?.parse::<i32>().ok()?;
        if v.next().is_some()||!(128..=136).contains(&y){return None}
        let p=[x as f64+0.5,y as f64,z as f64+0.5];(arena_at(p)==arena).then_some(p)
    });
    let p=prior.unwrap_or(current);
    if !p.iter().all(|v|v.is_finite())||arena_at(p)!=arena{return None}
    if prior.is_none(){
        // Old roots have no anchor; preserve their current position rather than moving them to another slot.
        let x=p[0].floor() as i32;let y=p[1].round() as i32;let z=p[2].floor() as i32;
        if (128..=136).contains(&y){
            let tag=format!("ws_def_anchor_{x}_{y}_{z}");
            if e.add_tag(host,&tag){return Some([x as f64+0.5,y as f64,z as f64+0.5])}
        }
    }
    Some(p)
}
fn create_defender_part(host:&mut dyn ServerHost,level:LevelRef,link:DefenderLink,index:usize,pos:[f64;3])->Option<EntityRef>{
    let mut nbt=Compound::new();
    nbt.insert("Tags".into(),Tag::List(vec![Tag::String(logic::core_owner_tag(link.owner).as_str().into()),Tag::String(logic::defender_part_tag(link.root_uuid,index).as_str().into())]));
    nbt.insert("NoAI".into(),Tag::Byte(1));nbt.insert("NoGravity".into(),Tag::Byte(1));
    nbt.insert("Silent".into(),Tag::Byte(1));nbt.insert("PersistenceRequired".into(),Tag::Byte(1));
    nbt.insert("DeathLootTable".into(),Tag::String("minecraft:empty".into()));
    let id=host.summon(level.dimension_id(),CORE_DEFENDER_PART_TYPE,pos,nbt)?;
    let e=host.entity(id)?;
    // Do not set Invulnerable: the native incoming damage hook must see real hits.
    let _=e.set_invisible(host,true);let _=e.set_no_physics(host,true);let _=e.set_no_gravity(host,true);
    Some(e)
}
fn sync_defender_parts(host:&mut dyn ServerHost,level:LevelRef,link:DefenderLink,root:EntityRef,center:[f64;3],yaw:f32,pitch:f32,parts:&mut HashMap<(u128,usize),EntityRef>){
    let positions=logic::defender_part_centers(center,yaw,pitch);
    for (i,pos) in positions.into_iter().enumerate(){
        let existing=parts.remove(&(link.root_uuid,i));
        let block=pos.map(|v|v.floor() as i32);
        let eye=[center[0],center[1]+0.6,center[2]];
        let mid=[pos[0],pos[1]+logic::DEFENDER_PART_HEIGHT*0.5,pos[2]];
        let visible=level.is_loaded(host,block)&&level.clip(host,eye,mid,ClipBlock::Collider,ClipFluid::None).is_some_and(|h|h.miss&&!h.world_border);
        if !visible{
            if let Some(e)=existing{lock(&CORE_DEFENSE_PARTS).remove(&e.id());let _=e.discard(host);}
            continue
        }
        let Some(e)=existing.filter(|p|p.is_alive(host)==Some(true)).or_else(||create_defender_part(host,level,link,i,pos))else{continue};
        let _=e.set_no_physics(host,true);let _=e.set_invisible(host,true);
        let _=e.set_velocity(host,[0.;3]);
        if !e.position(host).is_some_and(|old|logic::in_range(old,pos,0.04))&&!e.teleport_to(host,pos,None){
            lock(&CORE_DEFENSE_PARTS).remove(&e.id());let _=e.discard(host);continue
        }
        if e.id()!=root.id(){lock(&CORE_DEFENSE_PARTS).insert(e.id(),link);}
    }
}
fn defender_record_damage(link:DefenderLink,source:&HurtSource<'_>,amount:f32,root_hit:bool){
    // Environmental damage on an invisible collision helper must never damage its parent.
    if source.direct==0&&source.causing==0{return}
    if !amount.is_finite()||amount<=0.{return}
    let source_id=if source.direct!=0{source.direct}else{source.causing};
    let key=(link.root,link.root_uuid,link.owner,source_id,source.damage_type.to_string());
    let mut hits=lock(&CORE_DEFENSE_HITS);
    if hits.len()>=256&&!hits.contains_key(&key){return}
    hits.entry(key).or_default().record(amount,source.direct,source.causing,root_hit);
}
fn flush_defender_damage(host:&mut dyn ServerHost){
    let mut hits:Vec<_>=std::mem::take(&mut *lock(&CORE_DEFENSE_HITS)).into_iter().collect();
    hits.sort_by(|(a,x),(b,y)|a.0.cmp(&b.0).then_with(||y.amount.total_cmp(&x.amount)).then_with(||a.cmp(b)));
    for ((root,uuid,owner,_,kind),hit) in hits{
        let Some(amount)=hit.forwarded()else{continue};
        let Some(e)=host.entity(root)else{continue};
        if defender_link(host,e,owner)!=Some(DefenderLink{root,root_uuid:uuid,owner})
            ||!e.tags(host).is_some_and(|t|core_owner_uuid(&t)==Some(owner)&&defense_slot(&t).is_some())
            ||!e.level(host).is_some_and(|l|l.dimension_id()==BOWELS_DIM){continue}
        let direct=(hit.direct!=0).then(||host.entity(hit.direct as u32)).flatten();
        let causing=(hit.causing!=0).then(||host.entity(hit.causing as u32)).flatten();
        *lock(&CORE_DEFENSE_FORWARDING)=Some(root);
        let _=e.hurt(host,&kind,amount,direct,causing);
        *lock(&CORE_DEFENSE_FORWARDING)=None;
    }
}
fn prune_defender_parts(host:&mut dyn ServerHost){
    // Once per second only: recycle stale runtime IDs and loaded helpers left by an unload/death.
    let Some(level)=host.level(BOWELS_DIM)else{return};
    let Some(ents)=level.all_entities(host)else{return};
    let mut roots=HashMap::new();let mut root_ids=std::collections::HashSet::new();
    for e in &ents{
        if e.kind(host).is_some_and(|k|k.id(host)==CORE_DEFENDER_TYPE)&&e.is_alive(host)==Some(true){
            if let (Some(uuid),Some(tags))=(e.uuid(host),e.tags(host)){
                if let Some(owner)=core_owner_uuid(&tags){if defense_slot(&tags).is_some(){roots.insert(uuid,owner);root_ids.insert(e.id());}}
            }
        }
    }
    let mut part_ids=std::collections::HashSet::new();
    for e in ents{
        if !e.kind(host).is_some_and(|k|k.id(host)==CORE_DEFENDER_PART_TYPE){continue}
        let valid=e.tags(host).is_some_and(|t|defense_part(&t).is_some_and(|(root,_)|roots.get(&root).copied()==core_owner_uuid(&t)&&roots.contains_key(&root)));
        if !valid{lock(&CORE_DEFENSE_PARTS).remove(&e.id());let _=e.discard(host);}else{part_ids.insert(e.id());}
    }
    lock(&CORE_DEFENSE_ROOTS).retain(|id,l|root_ids.contains(id)&&roots.get(&l.root_uuid)==Some(&l.owner));
    lock(&CORE_DEFENSE_PARTS).retain(|id,l|part_ids.contains(id)&&roots.get(&l.root_uuid)==Some(&l.owner));
    lock(&CORE_DEFENSE_WARN).retain(|id,_|root_ids.contains(id));
}
fn defense_slot(tags:&[String])->Option<(u8,u8)>{
    tags.iter().find_map(|t|{
        let (w,s)=t.strip_prefix("ws_defense_")?.split_once('_')?;
        let(w,s)=(w.parse::<u8>().ok()?,s.parse::<u8>().ok()?);
        ((1..=2).contains(&w)&&s<2).then_some((w,s))
    })
}
fn spawn_core_defender(host:&mut dyn ServerHost,level:LevelRef,owner:&str,base:[f64;3],wave:u8,slot:u8)->Option<EntityRef>{
    let angle=slot as f64*std::f64::consts::PI+if wave==1{0.6}else{2.0};
    let x=(base[0]+angle.cos()*6.5).floor() as i32;let z=(base[2]+angle.sin()*6.5).floor() as i32;
    let pos=core_spawn_clearance(host,level,x,z,4)?;
    let mut nbt=Compound::new();
    nbt.insert("Tags".into(),Tag::List(vec![Tag::String(owner.into()),Tag::String(format!("ws_defense_{wave}_{slot}").as_str().into())]));
    nbt.insert("PersistenceRequired".into(),Tag::Byte(1));nbt.insert("NoAI".into(),Tag::Byte(1));
    nbt.insert("NoGravity".into(),Tag::Byte(1));nbt.insert("Silent".into(),Tag::Byte(1));
    nbt.insert("DeathLootTable".into(),Tag::String("minecraft:empty".into()));
    let id=host.summon(level.dimension_id(),CORE_DEFENDER_TYPE,pos,nbt)?;
    let e=host.entity(id)?;
    lock(&CORE_DEFENSE_WARN).remove(&id);
    let _=e.add_tag(host,&format!("ws_def_anchor_{}_{}_{}",pos[0].floor() as i32,pos[1].round() as i32,pos[2].floor() as i32));
    let hp=if wave==1{16.0}else{24.0};
    if let Some(l)=host.living(e){let _=l.set_attribute_base(host,"minecraft:max_health",hp as f64);let _=l.set_health(host,hp);}
    Some(e)
}
fn core_defense_death(host:&mut dyn ServerHost,dead:EntityRef,tags:&[String],wave:u8,slot:u8){
    defender_forget_root(host,dead);
    let Some(uuid)=core_owner_uuid(tags)else{return};
    let owner=logic::core_owner_tag(uuid);
    let Some(level)=dead.level(host)else{return};
    for core in level.all_entities(host).unwrap_or_default(){
        let Some(ct)=core.tags(host)else{continue};
        if !ct.iter().any(|v|v=="ws_core")||!ct.contains(&owner){continue}
        let parent=lock(&STORMS).iter().find(|(_,s)|s.core_id==Some(core.id())).map(|(&id,_)|id);
        let cached=parent.and_then(|id|lock(&CORE_FIGHTS).get(&id).copied());
        if let Some(mut f)=cached.or_else(||ct.iter().find_map(|t|t.strip_prefix(CORE_STATE_TAG).and_then(CoreFight::decode))){
            if f.wave==wave&&!f.ready{f.defeat_defense(slot);save_core_fight(host,core,f);if let Some(id)=parent{lock(&CORE_FIGHTS).insert(id,f);}}
        }
        break
    }
}
fn tick_core_defense(host:&mut dyn ServerHost,level:LevelRef,core:EntityRef,f:CoreFight,now:u64,owner:&str){
    // Reconcile actual saved entities every five ticks. Only an actual root death sets a defeat bit.
    if now%5!=0{return}
    let Some(owner_uuid)=owner.strip_prefix("ws_core_owner_").and_then(|s|u128::from_str_radix(s,16).ok())else{return};
    let Some(cp)=core.position(host)else{return};let arena=arena_at(cp);
    let base=arena_pos(CORE_BASE,arena);
    let Some(ents)=level.all_entities(host)else{return};
    lock(&CORE_DEFENSE_ROOTS).retain(|_,l|l.owner!=owner_uuid);
    lock(&CORE_DEFENSE_PARTS).retain(|_,l|l.owner!=owner_uuid);
    let mut slots=[None;2];let mut parts=HashMap::new();
    for e in ents{
        let Some(t)=e.tags(host)else{continue};
        if !t.iter().any(|v|v==owner){continue}
        let kind=e.kind(host).map(|k|k.id(host)).unwrap_or_default();
        if kind==CORE_DEFENDER_PART_TYPE{
            if let Some(key)=defense_part(&t){if !parts.contains_key(&key)&&e.is_alive(host)==Some(true){parts.insert(key,e);continue}}
            let _=e.discard(host);continue
        }
        if kind!=CORE_DEFENDER_TYPE{continue}
        let Some((wave,slot))=defense_slot(&t)else{continue};
        if f.ready||wave!=f.wave||f.defense_defeated(slot)||slots[slot as usize].is_some()||e.is_alive(host)!=Some(true){
            defender_forget_root(host,e);let _=e.discard(host);continue
        }
        slots[slot as usize]=Some(e);
    }
    if !f.ready&&(1..=2).contains(&f.wave){
        for slot in 0..2u8{
            if f.defense_defeated(slot){continue}
            let Some(e)=slots[slot as usize].or_else(||spawn_core_defender(host,level,owner,base,f.wave,slot))else{continue};
            let Some(link)=defender_link(host,e,owner_uuid)else{continue};
            let Some(center)=defender_anchor(host,e,arena)else{continue};
            let _=e.set_velocity(host,[0.;3]);
            if !e.position(host).is_some_and(|p|logic::in_range(p,center,0.05))&&!e.teleport_to(host,center,None){continue}
            lock(&CORE_DEFENSE_ROOTS).insert(e.id(),link);
            let phase=logic::core_defense_pulse(f.wave,false,now+slot as u64*40);
            if phase==1{
                lock(&CORE_DEFENSE_WARN).remove(&e.id());
                if let Some(aim)=sym_nearest_player(host,level,center,10.).and_then(|(_,target)|logic::defense_aim(center,target,f.wave)){
                    lock(&CORE_DEFENSE_WARN).insert(e.id(),(f.wave,now,aim));
                    play_sound(host,level,"wither_storm:tentacle_spike_stab",center,1.2,0.65);
                }
            }
            let mut yaw=e.rotation(host).map(|r|r[0]).unwrap_or(0.);
            let mut pitch=0.;
            let motion=lock(&CORE_DEFENSE_WARN).get(&e.id()).copied();
            if let Some((wave,at,aim))=motion{
                let elapsed=now.saturating_sub(at);
                if wave!=f.wave||elapsed>=25||!logic::in_range(center,aim.center,0.2){
                    lock(&CORE_DEFENSE_WARN).remove(&e.id());
                }else{
                    yaw=(-aim.dir[0]).atan2(aim.dir[1]).to_degrees() as f32;
                    pitch=logic::defender_pose_pitch(elapsed,aim.distance);
                    if elapsed<15{
                        if f.wave==1{
                            for i in 1..=7{let mut pos=aim.point(i as f64);pos[1]+=0.2;send_particles(host,level,0,pos,[0.3,0.1,0.3],0.02,3);}
                        }else{
                            for i in 0..12{let a=i as f64*std::f64::consts::TAU/12.;let mut pos=aim.point(aim.distance);pos[0]+=a.cos()*2.8;pos[1]+=0.2;pos[2]+=a.sin()*2.8;send_particles(host,level,0,pos,[0.12,0.1,0.12],0.02,2);}
                        }
                    }else if phase==2&&elapsed==15{
                        let mut impact=aim.point(aim.distance);impact[1]+=0.7;
                        play_sound(host,level,"wither_storm:tentacle_spike_stab",impact,1.5,0.9);
                        send_particles(host,level,1,impact,[0.65,0.5,0.65],0.18,14);
                        for p in level.online_players(host).unwrap_or_default(){
                            if !sym_player_eligible(host,p,level){continue}
                            let en=p.entity();let Some(pos)=en.position(host)else{continue};
                            if let Some(v)=aim.push(pos){
                                if f.wave==1&&!en.bounding_box(host).is_some_and(|bb|logic::defender_parts_intersect(logic::defender_part_centers(center,yaw,pitch),bb)){continue}
                                let from=[center[0],center[1]+1.,center[2]];let to=[pos[0],pos[1]+0.8,pos[2]];
                                if !level.clip(host,from,to,ClipBlock::Collider,ClipFluid::None).is_some_and(|h|h.miss&&!h.world_border){continue}
                                let _=en.set_velocity(host,v);
                                let _=en.hurt(host,"minecraft:magic",if f.wave==1{2.0}else{4.0},Some(e),Some(e));
                                send_particles(host,level,1,pos,[0.4,0.7,0.4],0.15,12);
                            }
                        }
                    }
                }
            }
            if !e.rotation(host).is_some_and(|r|(r[0]-yaw).abs()<0.1&&(r[1]-pitch).abs()<0.1){let _=e.set_rotation(host,yaw,pitch);}
            sync_defender_parts(host,level,link,e,center,yaw,pitch,&mut parts);
        }
    }
    // Remaining helpers belong to dead, outdated, or unloaded roots; they never advance a wave.
    for (_,part) in parts{lock(&CORE_DEFENSE_PARTS).remove(&part.id());let _=part.discard(host);}
}
/// Inspect a real loaded interior miniboss by stable parent UUID. The old separately
/// written owner tag is optional for legacy saves; the parent, non-boss and rush tags
/// together establish ownership in the interior dimension. Never adopt exterior bosses.
fn core_symbiont_matches(tags:&[String],uuid:u128)->bool{
    tags.iter().any(|t|t=="ws_symbiont")&&tags.iter().any(|t|t=="ws_symbiont_nb")&&tags.iter().any(|t|t=="ws_symbiont_rush")
        && (core_owner_uuid(tags)==Some(uuid)||(core_owner_uuid(tags).is_none()&&sym_parent_uuid(tags)==Some(uuid)))
}
fn tick_core_symbiont(host:&mut dyn ServerHost,level:LevelRef,storm_id:u32,uuid:u128,base:[f64;3],f:&mut CoreFight,now:u64){
    if now%20!=0{return}
    let Some(ents)=level.all_entities(host)else{lock(&CORE_SYM_MISSING).remove(&storm_id);return};
    let owner=logic::core_owner_tag(uuid);
    let mut found=Vec::new();let mut uncertain=false;
    for e in ents{
        match e.kind(host){Some(k) if k.id(host)==SYMBIONT_TYPE=>{},Some(_)=>continue,None=>{uncertain=true;continue}}
        let Some(tags)=e.tags(host)else{uncertain=true;continue};
        if !core_symbiont_matches(&tags,uuid){continue}
        match e.is_alive(host){
            Some(true)=>found.push((host.living(e).and_then(|l|l.health(host)).unwrap_or(SYMBIONT_HALF_HP),e)),
            Some(false)=>{},None=>uncertain=true,
        }
    }
    if f.symbiote_defeated{
        // Do not replay a completed miniboss or allow a late-loaded duplicate to linger.
        lock(&CORE_SYM_MISSING).remove(&storm_id);
        for (_,e) in found{let _=e.discard(host);lock(&SYMBIONTS).remove(&e.id());}
        return
    }
    if !found.is_empty(){
        lock(&CORE_SYM_MISSING).remove(&storm_id);
        // Keep the most damaged survivor so recovery does not reset player progress.
        found.sort_by(|a,b|a.0.total_cmp(&b.0).then_with(||a.1.id().cmp(&b.1.id())));
        let e=found[0].1;
        let _=e.add_tag(host,&owner);f.symbiote_spawned=true;
        for (_,dup) in found.into_iter().skip(1){let _=dup.discard(host);lock(&SYMBIONTS).remove(&dup.id());}
        if e.position(host).is_some_and(|p|p[1]<126.||p[1]>145.||!logic::in_range([base[0],p[1],base[2]],p,32.)){
            if let Some(pos)=core_wave_spawn_pos(host,level,base,0.,6.){
                if e.teleport_to(host,pos,None){let _=e.set_velocity(host,[0.;3]);let _=e.reset_fall_distance(host);}
            }
        }
        return
    }
    // Before replacing a saved miniboss, verify the surrounding arena chunks, not merely
    // the spawn block: an unloaded monster is not proof of death. Require ten observations.
    let loaded=logic::chunk_for_position(base).is_some_and(|c|logic::chunk_neighborhood(c).iter().all(|[x,z]|level.is_loaded(host,[x*16+8,128,z*16+8])));
    let confirmed=!uncertain&&(!f.symbiote_spawned||loaded);
    let missing=lock(&CORE_SYM_MISSING).get(&storm_id).copied().unwrap_or(0);
    let (next,spawn)=logic::core_symbiont_recovery(missing,f.symbiote_spawned,f.symbiote_defeated,confirmed);
    if next==0{lock(&CORE_SYM_MISSING).remove(&storm_id);}else{lock(&CORE_SYM_MISSING).insert(storm_id,next);}
    if spawn{
        if let Some(pos)=core_wave_spawn_pos(host,level,base,0.,6.){
            if spawn_symbiont(host,level,BOWELS_DIM,pos,storm_id,true,true).is_some(){
                f.symbiote_spawned=true;lock(&CORE_SYM_MISSING).remove(&storm_id);
                play_sound(host,level,"wither_storm:withered_symbiont_summon",[pos[0],pos[1]+2.,pos[2]],5.0,0.9);
                for p in level.online_players(host).unwrap_or_default(){if p.entity().position(host).is_some_and(|x|arena_at(x)==arena_at(base)){
                    let _=p.action_bar(host,Text::literal("凋零共生体出现了！击败它才能继续攻击核心。"));
                }}
            }
        }
    }
}
// Passive summons are distinct from the scripted wave checkpoint. Count real
// loaded owner mobs, including wave mobs; never create a second wave or mutate
// its persisted progress. Only spawn in a completed, fully loaded arena.
fn tick_core_passive(host:&mut dyn ServerHost,level:LevelRef,core:EntityRef,storm_id:u32,uuid:u128,owner:&str,base:[f64;3],arena:Arena,f:CoreFight,hp:f32,now:u64){
    if !logic::core_passive_due(now,uuid,f,hp)||victory_status(uuid).is_some(){return}
    if !level.difficulty(host).is_some_and(|v|v!="peaceful"&&v!="minecraft:peaceful"){return}
    if !core.tags(host).is_some_and(|t|t.iter().any(|v|v=="ws_core")&&t.iter().any(|v|v==owner)){return}
    if !lock(&STORMS).get(&storm_id).is_some_and(|s|s.stage>=15&&s.hole_open&&!s.dying&&!s.lethal_pending&&s.core_id==Some(core.id())){return}
    let Some(root)=host.entity(storm_id).filter(|e|e.uuid(host)==Some(uuid)&&e.is_alive(host)==Some(true))else{return};
    if storm_arena(host,root)!=arena{return}
    let Some(players)=level.online_players(host)else{return};
    let mut positions=Vec::new();let mut any_target=false;
    for p in players{
        let e=p.entity();
        if e.level(host)!=Some(level)||e.is_alive(host)!=Some(true){continue}
        let Some(pos)=e.position(host)else{return};
        if !pos.iter().all(|v|v.is_finite()){return}
        if arena_at(pos)!=arena{continue}
        if sym_player_eligible(host,p,level)&&logic::core_passive_player_near(base,pos){any_target=true;}
        if positions.len()>=64{return}
        positions.push(pos);
    }
    if !any_target{return}
    // The largest generated dome spans x=-26..42/z=-18..50 relative to arena.
    // If any of its chunks is absent, the mob census is incomplete. Wait rather
    // than force-loading chunks or creating accumulating mobs through unloads.
    for x in -2..=2{for z in -2..=3{
        if !level.is_loaded(host,[arena[0]+16*x+8,128,arena[1]+16*z+8]){return}
    }}
    if !bowels_marker(host,level,arena_block(BOWELS_DONE_MARKER,arena))||!bowels_marker(host,level,arena_block(PODIUM_DONE_MARKER,arena)){return}
    let Some(ents)=level.all_entities(host)else{return};
    let mut count=0;let mut occupied=Vec::new();
    for e in ents{
        if e.is_alive(host)==Some(false){continue}
        if e.tags(host).is_some_and(|t|t.iter().any(|v|v=="ws_core_mob")&&t.iter().any(|v|v==owner)){
            count+=1;if !logic::core_passive_room(count){return}
        }
        if !host.living(e).is_some(){continue}
        if let Some(p)=e.position(host).filter(|p|logic::in_range(base,*p,24.)){
            if occupied.len()>=128{return}occupied.push(p);
        }
    }
    let seed=rnd64(now^(uuid as u64)^((uuid>>64) as u64));
    let angle=((seed>>16)%360)as f64*std::f64::consts::TAU/360.;
    let kind=logic::core_passive_kind(seed);
    let Some(sp)=logic::core_spawn_candidates(base,angle,10.).into_iter().take(12).find_map(|[x,z]|{
        let p=core_spawn_clearance(host,level,x,z,3)?;
        let clear=level.has_collisions(host,[p[0]-0.75,p[1]+0.01,p[2]-0.75,p[0]+0.75,p[1]+2.5,p[2]+0.75])==Some(false);
        (clear&&logic::core_passive_spacing(p,&positions,&occupied)).then_some(p)
    })else{return};
    let mut nbt=Compound::new();
    nbt.insert("Tags".into(),Tag::List(vec![Tag::String("ws_core_mob".into()),Tag::String("ws_core_passive".into()),Tag::String("ws_sickened".into()),Tag::String(owner.into()),Tag::String(format!("ws_parent_{storm_id}").as_str().into())]));
    nbt.insert("PersistenceRequired".into(),Tag::Byte(1));
    if let Some(eid)=host.summon(BOWELS_DIM,kind,sp,nbt){
        if let Some(e)=host.entity(eid){sickened::refresh_spawned_environment(host,e);}
        send_particles(host,level,1,[sp[0],sp[1]+0.6,sp[2]],[0.5,0.7,0.5],0.15,10);
    }
}

fn tick_core_fight(host: &mut dyn ServerHost, storm_id: u32, core_id: u32) {
    let Some(core)=host.entity(core_id) else{return}; // unloaded is not dead
    let (Some(level),Some(cpos))=(core.level(host),core.position(host)) else{return};
    if level.dimension_id()!=BOWELS_DIM{return}
    let Some(hp)=host.living(core).and_then(|l|l.health(host)) else{return};
    let Some(uuid)=host.entity(storm_id).and_then(|e|e.uuid(host)) else{return};
    let owner=logic::core_owner_tag(uuid);
    let mut f=lock(&CORE_FIGHTS).get(&storm_id).copied().unwrap_or_else(CoreFight::initial);
    let old=f;
    if f.ready {f.begin(logic::core_wave_for_health(hp));}
    let now=*lock(&TICK_COUNTER);
    let arena=arena_at(cpos);let base=arena_pos(CORE_BASE,arena);
    sync_core_carrier(host,core,level,&owner,storm_id,f,now);
    if f.ready || sym_nearest_player(host,level,cpos,100.0).is_none() {
        lock(&CORE_SYM_MISSING).remove(&storm_id);
        if f.ready{
            tick_core_passive(host,level,core,storm_id,uuid,&owner,base,arena,f,hp,now);
            tick_core_defense(host,level,core,f,now,&owner);
            if f.symbiote_defeated{tick_core_symbiont(host,level,storm_id,uuid,base,&mut f,now);}
        }
        if f!=old{save_core_fight(host,core,f);}
        lock(&CORE_FIGHTS).insert(storm_id,f);return
    }
    let dur:u16=match f.wave{1|2=>100,3=>120,_=>0};
    let max_spawn:u8=match f.wave{1=>12,2=>10,3=>16,_=>0};
    let interval:u16=match f.wave{1=>8,2=>10,_=>5};
    f.ticks=f.ticks.saturating_add(1).min(dur);
    // A fully obstructed arena can require many host block reads. After the initial
    // schedule, retry at a bounded cadence rather than searching every game tick.
    if ((f.ticks<dur&&f.ticks%interval==1)||(f.ticks==dur&&now%5==0)) && f.spawned<max_spawn {
        if spawn_core_wave_mob(host,level,base,storm_id,f.wave,f.spawned){f.spawned+=1;}
    }
    if f.ticks>=dur&&f.spawned>=max_spawn{
        if f.wave==2{tick_core_symbiont(host,level,storm_id,uuid,base,&mut f,now);}
        else{lock(&CORE_SYM_MISSING).remove(&storm_id);if f.symbiote_defeated{tick_core_symbiont(host,level,storm_id,uuid,base,&mut f,now);}}
        if f.wave_can_finish() { f.ready=true; }
    }
    tick_core_defense(host,level,core,f,now,&owner);
    tick_core_guards(host,level,&owner,f,now,arena);
    if f!=old&&(f.ticks%20==0||f.spawned!=old.spawned||f.ready!=old.ready||f.wave!=old.wave||f.symbiote_spawned!=old.symbiote_spawned){
        save_core_fight(host,core,f);
    }
    lock(&CORE_FIGHTS).insert(storm_id,f);
}


fn send_particles(host: &mut dyn ServerHost, level: LevelRef, which: usize, at: [f64; 3], spread: [f64; 3], speed: f64, count: i32) {
    let Some(keys) = particles() else { return };
    let opts = ParticleOptions::simple(keys[which.min(2)]);
    let _ = level.send_particles(host, &opts, None, at, spread, speed, count);
}

/// 原版方块碎裂粒子：吞噬方块时喷出被吃方块自身的碎屑。
fn send_block_particles(host: &mut dyn ServerHost, level: LevelRef, at: [f64; 3], state: BlockState, count: i32) {
    let Some(keys) = particles() else { return };
    let opts = ParticleOptions::simple(keys[3]);
    let _ = level.send_particles(host, &opts, Some(state), at, [0.35, 0.35, 0.35], 0.12, count);
}

/// Real native scheduled block ticks persist through chunk saves. No global scanning of blocks.
struct FormidiAmbient;
#[mod_api::horizon_part]
impl BlockPart for FormidiAmbient {
    fn on_place(&self, level:&mut dyn LevelWriteHost,event:&mut OnPlaceEvent)->Flow {
        let p=[event.pos.x,event.pos.y,event.pos.z];
        let _=level.schedule_block_tick(p,event.state.block(),8);
        Flow::Continue // preserve vanilla redstone ignition
    }
    fn tick_block(&self, level:&mut dyn LevelWriteHost,event:&mut TickBlockEvent)->Flow {
        let p=[event.pos.x,event.pos.y,event.pos.z];
        if !level.block_state(p).is_some_and(|state|state.block()==event.state.block()){return Flow::Continue;}
        if let Some(keys)=*lock(&BOMB_FX_KEYS) {
            let c=p.map(|n|n as f64+0.5);
            let phase=level.game_time().unwrap_or(0) as f64*0.13;
            let dust=ParticleOptions::dust(keys[0],[0.68,0.18,0.95],1.0);
            for i in 0..4 {
                let at=logic::bomb_orbit(c,phase,i,4,0.7);
                let _=level.send_particles(&dust,None,at,[0.03;3],0.01,1);
            }
            let _=level.send_particles(&ParticleOptions::simple(keys[1]),None,c,[0.35,0.25,0.35],0.03,3);
        }
        let _=level.schedule_block_tick(p,event.state.block(),8);
        Flow::Continue
    }
}
fn emit_primed_bomb_fx(host:&mut dyn ServerHost,level:LevelRef,c:[f64;3],remaining:u32){
    let v=logic::bomb_visual(remaining);
    if remaining%v.interval!=0{return;}
    let Some(keys)=*lock(&BOMB_FX_KEYS) else{return;};
    let angle=(logic::FORMIDI_FUSE.saturating_sub(remaining)) as f64*0.16;
    let charge=1.0-remaining.min(logic::FORMIDI_FUSE) as f32/logic::FORMIDI_FUSE as f32;
    let dust=ParticleOptions::dust(keys[0],[0.66+0.34*charge,0.14+0.70*charge,1.0],v.scale);
    for i in 0..v.spokes {
        let at=logic::bomb_orbit(c,angle,i,v.spokes,v.orbit_radius);
        let _=level.send_particles(host,&dust,None,at,[0.035;3],0.03,1);
    }
    let _=level.send_particles(host,&ParticleOptions::simple(keys[1]),None,c,[v.orbit_radius*0.42;3],0.06+charge as f64*0.09,v.sparks);
    if remaining<=120 {
        let _=level.send_particles(host,&ParticleOptions::simple(keys[2]),None,c,[v.orbit_radius*0.30;3],0.12,v.sparks/2);
    }
}
fn start_bomb_shock(host:&mut dyn ServerHost,level:LevelRef,c:[f64;3]){
    if let Some(keys)=*lock(&BOMB_FX_KEYS) {
        let dust=ParticleOptions::dust(keys[0],[0.94,0.78,1.0],4.0);
        let _=level.send_particles(host,&dust,None,c,[1.8;3],0.30,60);
        let _=level.send_particles(host,&ParticleOptions::simple(keys[2]),None,c,[1.5;3],0.5,80);
        let _=level.send_particles(host,&ParticleOptions::simple(keys[1]),None,c,[2.5;3],0.4,80);
    }
    let mut q=lock(&BOMB_SHOCKS);if q.len()<16{q.push((level.dimension_id().to_string(),c,0));}
}
fn tick_bomb_shocks(host:&mut dyn ServerHost){
    let entries=std::mem::take(&mut *lock(&BOMB_SHOCKS));
    let keys=*lock(&BOMB_FX_KEYS);let mut keep=Vec::new();
    for (dim,c,age) in entries {
        let Some(level)=host.level(&dim) else{continue;};
        if age>=32||!level.is_loaded(host,c.map(|v|v.floor() as i32)){continue;}
        if age%4==0 {
            if let Some(keys)=keys {
                let r=2.0+age as f64*0.85;
                let scale=(4.0-age as f32*0.08).max(1.0);
                let dust=ParticleOptions::dust(keys[0],[0.7,0.22,1.0],scale);
                for i in 0..24 {
                    let at=logic::bomb_orbit(c,0.07*age as f64,i,24,r);
                    let _=level.send_particles(host,&dust,None,at,[0.28;3],0.08,2);
                }
                let _=level.send_particles(host,&ParticleOptions::simple(keys[1]),None,[c[0],c[1]+age as f64*0.55,c[2]],[r*0.23,1.3,r*0.23],0.2,20);
            }
        }
        keep.push((dim,c,age+1));
    }
    lock(&BOMB_SHOCKS).extend(keep);
}
fn spawn_bomb_mass(host:&mut dyn ServerHost,level:LevelRef,origin:[f64;3],seed:u32){
    let blocks=["wither_storm:tainted_stone","wither_storm:tainted_cobblestone","wither_storm:hardened_flesh_block","wither_storm:withered_phlegm_block"];
    let available=MAX_MASS_DEBRIS.saturating_sub(lock(&MASS_DEBRIS).len()).min(36);
    for i in 0..available {
        let (velocity,scale)=logic::mass_debris_velocity(i,available,seed as u64);
        let p=[origin[0]+velocity[0]*12.0,origin[1]+17.0+(i%7)as f64*3.5,origin[2]+velocity[2]*12.0];
        if !level.is_loaded(host,p.map(|v|v.floor() as i32)){continue;}
        let mut nbt=Compound::new();let mut state=Compound::new();
        state.insert("Name".into(),Tag::String(blocks[if i%11==0{3}else{i%3}].into()));
        state.insert("Properties".into(),Tag::Compound(Compound::new())); nbt.insert("block_state".into(),Tag::Compound(state));
        nbt.insert("Tags".into(),Tag::List(vec![Tag::String(BOMB_MASS_TAG.into())]));
        nbt.insert("teleport_duration".into(),Tag::Int(2));
        let float_list=|values:&[f32]|Tag::List(values.iter().map(|x|Tag::Float(x.to_bits())).collect());
        let mut transform=Compound::new();
        transform.insert("scale".into(),float_list(&[scale;3]));
        transform.insert("translation".into(),float_list(&[-scale*0.5;3]));
        transform.insert("left_rotation".into(),float_list(&[0.,0.,0.,1.]));
        transform.insert("right_rotation".into(),float_list(&[0.,0.,0.,1.]));
        nbt.insert("transformation".into(),Tag::Compound(transform));
        if let Some(id)=host.summon(level.dimension_id(),"minecraft:block_display",p,nbt){
            lock(&MASS_DEBRIS).insert(id,MassDebris{velocity,age:0});
        }
    }
}
fn clear_mass_debris(host:&mut dyn ServerHost){
    let ids:Vec<_>=lock(&MASS_DEBRIS).drain().map(|(id,_)|id).collect();
    for id in ids{if let Some(ent)=host.entity(id){let _=ent.discard(host);}}
    lock(&BOMB_SHOCKS).clear();
}
fn tick_mass_debris(host:&mut dyn ServerHost){
    let entries:Vec<_>=lock(&MASS_DEBRIS).iter().map(|(&id,&s)|(id,s)).collect();
    for (id,mut d) in entries{
        let Some(ent)=host.entity(id)else{lock(&MASS_DEBRIS).remove(&id);continue;};
        let (Some(level),Some(p))=(ent.level(host),ent.position(host))else{lock(&MASS_DEBRIS).remove(&id);let _=ent.discard(host);continue;};
        let next=std::array::from_fn(|i|p[i]+d.velocity[i]);
        let stop=d.age>=140||!level.is_loaded(host,next.map(|x|x.floor()as i32));
        let hit=if stop{None}else{level.clip(host,p,next,ClipBlock::Collider,ClipFluid::None)};
        if stop||hit.as_ref().is_some_and(|h|!h.miss||h.world_border){
            if let Some(hit)=hit {send_particles(host,level,0,hit.location,[0.8;3],0.12,8);}
            let _=ent.discard(host);lock(&MASS_DEBRIS).remove(&id);continue;
        }
        let rot=ent.rotation(host).unwrap_or([0.;2]);
        if !ent.teleport_to(host,next,Some([rot[0]+9.0,rot[1]+7.0])){
            let _=ent.discard(host);lock(&MASS_DEBRIS).remove(&id);continue;
        }
        if d.age%5==0{send_particles(host,level,1,p,[0.22;3],0.03,2);}
        d.velocity=logic::mass_debris_step(d.velocity);d.age+=1;lock(&MASS_DEBRIS).insert(id,d);
    }
}

/// Boss 条标题（原版凋灵 Boss 条直接取实体 CustomName，写入阶段名与序号）。
fn stage_title(_stage: u8) -> String {
    // 用户要求：命名牌和 Boss 条只显示“凋零风暴”，不再暴露内部视觉子阶段/进度。
    "凋零风暴".to_string()
}

fn stage_title_progress(_stage: u8, _consumed: u64) -> String {
    "凋零风暴".to_string()
}

fn save_hole(host:&mut dyn ServerHost,ent:EntityRef,open:bool,elapsed:u32,need:u32){
    let tag=format!("ws_hole_{}_{}_{}",open as u8,elapsed,need);
    let Some(tags)=ent.tags(host) else{return};
    if !tags.iter().any(|t|t==&tag)&&!ent.add_tag(host,&tag){return}
    for old in tags.iter().filter(|t|t.starts_with("ws_hole_")&&*t!=&tag){let _=ent.remove_tag(host,old);}
}
fn read_hole(tags:&[String])->(bool,u32,u32){
    tags.iter().find_map(|t|{
        let f:Vec<_>=t.strip_prefix("ws_hole_")?.split('_').collect();
        if f.len()!=3{return None}
        let open=match f[0]{"0"=>false,"1"=>true,_=>return None};
        let elapsed:u32=f[1].parse().ok()?;let need:u32=f[2].parse().ok()?;
        if elapsed>need||need>logic::HOLE_TIMER_MAX_TICKS{return None}
        Some((open,elapsed,need))
    }).unwrap_or((false,0,0))
}
fn stage_tag(stage: u8) -> String {
    format!("ws_stage_{}", stage.min(STAGE_COUNT - 1))
}

fn set_stage_tag(host: &mut dyn ServerHost, ent: EntityRef, _old: u8, new: u8) {
    let tag = stage_tag(new);
    let Some(tags) = ent.tags(host) else { return };
    if !tags.iter().any(|t| t == &tag) && !ent.add_tag(host, &tag) { return; }
    for t in tags {
        if t.starts_with("ws_stage_") && t != tag { let _ = ent.remove_tag(host, &t); }
    }
}

// Add the new value first so a failed write cannot erase the previous save.
fn save_consumed_tag(host: &mut dyn ServerHost, ent: EntityRef, consumed: u64) -> bool {
    let tag = format!("ws_c_{consumed}");
    let old = ent.tags(host).unwrap_or_default();
    if !old.iter().any(|t| t == &tag) && !ent.add_tag(host, &tag) { return false; }
    for t in old {
        if t.starts_with("ws_c_") && t != tag { let _ = ent.remove_tag(host, &t); }
    }
    true
}

fn save_recovery_tag(host: &mut dyn ServerHost, ent: EntityRef, remaining: u32) {
    let tag = format!("ws_recover_{remaining}");
    let old = ent.tags(host).unwrap_or_default();
    if remaining > 0 && !old.iter().any(|t| t == &tag) && !ent.add_tag(host, &tag) { return; }
    for t in old {
        if t.starts_with("ws_recover_") && (remaining == 0 || t != tag) {
            let _ = ent.remove_tag(host, &t);
        }
    }
}

fn save_resummon_grace_tag(host:&mut dyn ServerHost,ent:EntityRef,remaining:u32){
    let tag=format!("{}{}",logic::RESUMMON_GRACE_TAG,remaining.min(logic::RESUMMON_GRACE_TICKS));
    let Some(old)=ent.tags(host)else{return};
    if remaining>0&&!old.iter().any(|t|t==&tag)&&!ent.add_tag(host,&tag){return}
    for t in old{
        if t.starts_with(logic::RESUMMON_GRACE_TAG)&&(remaining==0||t!=tag){let _=ent.remove_tag(host,&t);}
    }
}
fn grace_active(id:u32)->bool{
    lock(&STORMS).get(&id).is_some_and(|st|st.resummon_grace>0)
}
fn save_collapse_checkpoint(host: &mut dyn ServerHost, ent: EntityRef, ticks: u64) -> bool {
    let Some(old) = ent.tags(host) else { return false };
    // Never regress a saved collapse if a late/duplicate core callback arrives.
    let ticks=ticks.min(logic::COLLAPSE_TICKS).max(logic::collapse_checkpoint(&old).unwrap_or(0));
    let tag = format!("{}{ticks}", logic::COLLAPSE_TAG);
    if !old.iter().any(|t| t == &tag) && !ent.add_tag(host, &tag) { return false }
    for t in old {
        if t.starts_with(logic::COLLAPSE_TAG) && t != tag { let _ = ent.remove_tag(host, &t); }
    }
    true
}
fn collapse_ground(host: &dyn ServerHost, level: LevelRef, pos: [f64;3]) -> Option<i32> {
    if !pos.iter().all(|v| v.is_finite()) || !level.is_loaded(host, pos.map(|v| v.floor() as i32)) { return None }
    let hit=level.clip(host,[pos[0],pos[1]+1.0,pos[2]],[pos[0],-64.0,pos[2]],ClipBlock::Collider,ClipFluid::None)?;
    (!hit.miss && !hit.world_border && hit.block[1]>=-64).then_some(hit.block[1])
}
fn setup_boss_bar(_host: &mut dyn ServerHost, _bar_id: &str, _stage: u8, _players: &[PlayerRef]) {
    // 本体是内容包自定义实体 wither_storm:wither_storm（模板凋灵自带 Boss 条：名字取实体显示名、紫色、进度样式、Boss 音乐），
    // 血量也由实体属性同步；再自建一条会与它重复显示两条紫色血条，这里不再创建。
}

fn sync_client_initial(host: &mut dyn ServerHost, id: u32, stage: u8, level: LevelRef) {
    if let Some(token) = lock(&SYNC_TOKEN).clone() {
        let msg = format!("{id},{stage}");
        if let Some(players) = level.online_players(host) {
            for p in players {
                let _ = token.send(host, p, &msg);
            }
        }
    }
}

struct StormCore;

#[mod_api::horizon_part]
impl ItemPart for StormCore {
    fn use_item(
        &self,
        host: HostSide<'_>,
        event: &mut UseItemEvent<'_>,
    ) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else {
            return Some(InteractionResult::Success);
        };
        let player = event.player;
        let Some(player_ref) = host.player(player) else {
            return Some(InteractionResult::Success);
        };
        let ent_id = player_ref.entity().id();
        let now_tick = *lock(&TICK_COUNTER);
        if let Some(until) = lock(&SUMMON_CD).get(&ent_id).copied()
            && now_tick < until
        {
            let _ = player_ref.action_bar(
                host,
                Text::literal(format!("风暴核心冷却中（{} 秒）", (until - now_tick) / 20 + 1)),
            );
            return Some(InteractionResult::Success);
        }
        if now_tick.saturating_sub(*lock(&LAST_SUMMON)) < 40 {
            return Some(InteractionResult::Success);
        }
        if lock(&STORMS).len() >= MAX_STORMS {
            let _ = player_ref.action_bar(host, Text::literal("凋零风暴数量已达上限（2）"));
            return Some(InteractionResult::Success);
        }
        let Some(feet) = player_ref.entity().position(host) else {
            return Some(InteractionResult::Success);
        };
        let Some(level) = player_ref.entity().level(host) else {
            return Some(InteractionResult::Success);
        };
        let Some(dimension) = player_ref.dimension(host).map(|d| d.to_string()) else {
            return Some(InteractionResult::Success);
        };
        // 原版风暴是从 storm_spawn_platform 小屋里撑破出来的：玩家站在小屋边上召唤，
        // 就从屋心破壳（清掉墙体与屋顶）；否则在脚下铺一层平台就地成形。
        let hut_center = lock(&HUT).as_ref().and_then(|(center, _origin, dim)| {
            (dim == &dimension).then_some(*center)
        });
        let mut burst = false;
        let pos = match hut_center {
            Some(c) => {
                let p = [c[0] as f64 + 0.5, c[1] as f64 + 1.0, c[2] as f64 + 0.5];
                let near = (p[0] - feet[0]).abs() < 48.0 && (p[2] - feet[2]).abs() < 48.0;
                if near {
                    burst = true;
                    p
                } else {
                    feet
                }
            }
            None => feet,
        };
        if burst {
            // 撑破小屋：把屋身和屋顶从上到下掏开（屋基和四角残墙留着），风暴在里面显现。
            carve_hut(
                host,
                level,
                [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32],
            );
            play_sound(host, level, "wither_storm:formidibomb_explosion_quiet", pos, 4.0, 0.8);
        } else {
            clear_area(host, level, pos, 2);
            place_platform_floor(host, level, pos);
        }
        let mut nbt = Compound::new();
        nbt.insert(
            "CustomName".into(),
            text_component("凋零风暴"),
        );
        nbt.insert(
            "Tags".into(),
            Tag::List(vec![
                Tag::String("wither_storm".into()),
                Tag::String("ws_stage_0".into()),
            ]),
        );
        nbt.insert("NoAI".into(), Tag::Byte(1));
        nbt.insert("NoGravity".into(), Tag::Byte(1));
        nbt.insert("Invulnerable".into(), Tag::Byte(0));
        nbt.insert("PersistenceRequired".into(), Tag::Byte(1));
        nbt.insert("Silent".into(), Tag::Byte(1));
        nbt.insert("Health".into(), Tag::Float(BASE_HEALTH.to_bits()));
        // NCLR 运行在 1.21+：属性 NBT 为 {id, base, modifiers}，键名小写。
        let mut attr = Compound::new();
        attr.insert("id".into(), Tag::String("minecraft:max_health".into()));
        attr.insert("base".into(), Tag::Double((BASE_HEALTH as f64).to_bits()));
        attr.insert("modifiers".into(), Tag::List(vec![]));
        let mut follow = Compound::new();
        follow.insert("id".into(), Tag::String("minecraft:follow_range".into()));
        follow.insert("base".into(), Tag::Double(0.0f64.to_bits()));
        follow.insert("modifiers".into(), Tag::List(vec![]));
        nbt.insert("Attributes".into(), Tag::List(vec![Tag::Compound(attr), Tag::Compound(follow)]));
        let Some(id) = host.summon(&dimension, "wither_storm:wither_storm", pos, nbt) else {
            let _ = player_ref.action_bar(host, Text::literal("凋零风暴召唤失败"));
            return Some(InteractionResult::Success);
        };
        if let Some(ent) = host.entity(id) {
            let _ = ent.set_render_bounding_box(host, Some(logic::storm_render_bounds()));
            if let Some(living) = host.living(ent) {
                let _ = living.set_attribute_base(host, "minecraft:max_health", BASE_HEALTH as f64);
                let _ = living.set_attribute_base(host, "minecraft:armor", armor_for(0));
                let _ = living.set_attribute_base(host, "minecraft:attack_damage", 3.5);
                let _ = living.set_attribute_base(host, "minecraft:movement_speed", 0.0);
                let _ = living.set_attribute_base(host, "minecraft:follow_range", 120.0);
                let _ = living.set_attribute_base(host, "minecraft:knockback_resistance", 0.6);
                let _ = living.set_health(host, 1.0);
            }
        }
        let bar_id = format!("wither_storm:bar_{id}");
        setup_boss_bar(host, &bar_id, 0, &[player_ref]);
        lock(&STORMS).insert(
            id,
            ServerStorm { stage: 0, age: 0, bar_id, last_hp: 1.0, dimension: dimension.clone(), look_yaw: 0.0, look_pitch: 0.0, consumed: 0, tagged_consumed: 0, final_torn: false, dying: false, death_ticks: 0, recovery_ticks: 0, resummon_grace: 0, lethal_pending: false, core_id: None, hurt: 0, core_hp: 0.0, head_roar: [0;3], next_roar: 120, head_bite: [0;3], eat_anim: 0, evolve_anim: 0, vx: 0.0, vy: 0.0, vz: 0.0, target_id: None, last_target_pos: None, head_rays: [None;3], beam_contacts:Vec::new(), head_ray_stage: 255, chase: chase::Chase::new(0), hole_open: false, hole_timer: 0, hole_need: 0, shot_cd: 20, head_injury: [0; 3], head_hits: [0; 3], head_need: [0; 3], head_atk_cd: [0; 3], head_roar_cd: server_config::initial_roar_cooldowns(server_config::current(),id as u64), pickup_cd: [0; 3], shake: 0 },
        );
        lock(&CLIENT_STORMS).insert(id, ClientStorm::default());
        if burst {
            // 小屋已经用掉，下次再召唤会在原地重新成形。
            *lock(&HUT) = None;
            HUT_SEALED.store(true, std::sync::atomic::Ordering::Relaxed);
            for i in 0..24 {
                let a = i as f64 * 0.71;
                let at = [pos[0] + a.cos() * 4.5, pos[1] + 1.5 + (i % 5) as f64, pos[2] + a.sin() * 4.5];
                send_particles(host, level, 1, at, [0.6, 0.4, 0.6], 0.15, 6);
            }
        }
        sync_stage(host, id, 0, level);
        // 一次点击只召唤一只：给玩家和手持物都挂上冷却。
        lock(&SUMMON_CD).insert(ent_id, now_tick + SUMMON_CD_TICKS);
        *lock(&LAST_SUMMON) = now_tick;
        play_sound(host, level, "wither_storm:wither_storm_roar", pos, 5.0, 0.55);
        let _ = player_ref.action_bar(host, Text::literal("凋零风暴已降临 · 成长与吞噬开始了"));
        Some(InteractionResult::Success)
    }
}

fn parse_head_slots(parts:&[&str])->Result<Option<[Option<ClientHead>;3]>,String> {
    if parts.len()<=13 {return Ok(None)}
    if !matches!((parts.len(),parts[13]),(35,"H1")|(37,"H2")|(40,"H3")) {return Err("invalid head payload".into())}
    let stage=parts.get(1).and_then(|s|s.parse::<u8>().ok()).filter(|v|*v<STAGE_COUNT).ok_or("invalid beam stage")?;
    let fragment=parts.get(5).and_then(|s|s.parse::<u8>().ok()).is_some_and(|f|f&FRAGMENT_SYNC!=0);
    let (max_cutoff,_,_)=logic::tractor_visual_profile(head_model_scale(stage)as f64,fragment.then_some(FRAGMENT_BEAM_LEN));
    let mut result=[None;3];
    for (i,h) in result.iter_mut().enumerate() {
        let a=&parts[14+i*7..21+i*7];
        if a[0]=="0" {continue}
        if a[0]!="1" {return Err("invalid head slot".into())}
        let mut v=[0.0f32;6];
        for (j,n) in v.iter_mut().enumerate() {
            *n=a[j+1].parse::<f32>().map_err(|_|"invalid head number")?;
            if !n.is_finite(){return Err("nonfinite head payload".into())}
        }
        if v[..3].iter().any(|x|x.abs()>30_001_000.0) || v[3].abs()>180.01 || v[4].abs()>90.01 || (v[5]!=-1.0 && !(0.0..=(max_cutoff as f32+0.001)).contains(&v[5])) {
            return Err("head data outside limits".into())
        }
        *h=Some(ClientHead{target:[v[0],v[1],v[2]],yaw:v[3],pitch:v[4],cutoff:(v[5]>=0.0).then_some(v[5])});
    }
    Ok(Some(result))
}
fn parse_mouth_masks(parts:&[&str])->Result<Option<(u8,u8)>,String>{
    match parts.get(13) {
        Some(&"H2") if parts.len()==37=>{},
        Some(&"H3") if parts.len()==40=>{},
        Some(&"H2")|Some(&"H3")=>return Err("invalid mouth payload".into()),
        _=>return Ok(None),
    }
    let parse=|s:&str|s.parse::<u8>().ok().filter(|v|*v<=7).ok_or_else(||"invalid mouth mask".to_string());
    Ok(Some((parse(parts[35])?,parse(parts[36])?)))
}
fn parse_head_flash(parts:&[&str])->Result<[u8;3],String>{
    if parts.get(13)!=Some(&"H3"){return Ok([0;3])}
    if parts.len()!=40{return Err("invalid flash payload".into())}
    let mut result=[0;3];
    for (i,n) in result.iter_mut().enumerate(){
        *n=parts[37+i].parse::<u8>().ok().filter(|v|*v<=8).ok_or_else(||"invalid flash tick".to_string())?;
    }
    Ok(result)
}
fn handle_sync(msg: String, _context: &mut dyn IPayloadContext) -> Result<(), String> {
    if msg.len()>1024 {return Err("oversized storm state".into())}
    let parts: Vec<&str> = msg.split(',').collect();
    let heads=parse_head_slots(&parts)?;
    let mouth_masks=parse_mouth_masks(&parts)?;
    let flash=parse_head_flash(&parts)?;
    if parts.len() >= 2 {
        if let (Ok(id), Ok(stage)) = (parts[0].parse::<u32>(), parts[1].parse::<u8>()) {
            let mut map = lock(&CLIENT_STORMS);
            let entry = map.entry(id).or_default();
            let new_stage=stage.min(STAGE_COUNT-1);
            if parts.len()>2 {entry.heads=heads;entry.mouth_masks=mouth_masks;entry.head_flash=flash;}
            else if entry.stage!=new_stage {entry.heads=(STAGE_PHASE[new_stage as usize]>1).then_some([None;3]);entry.mouth_masks=None;entry.head_flash=[0;3];entry.target=None;}
            entry.stage=new_stage;
            entry.last_sync = CLIENT_TICK.load(std::sync::atomic::Ordering::Relaxed);
            entry.collapse_tick = parts.get(12).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0).min(logic::COLLAPSE_TICKS);
            if parts.len() >= 4 {
                if let (Ok(y), Ok(p)) = (parts[2].parse::<f32>(), parts[3].parse::<f32>()) {
                    entry.yaw = y;
                    entry.pitch = p;
                }
            }
            if parts.len() >= 5 {
                if let Ok(h) = parts[4].parse::<u8>() {
                    if h > 0 { entry.hurt = 8; }
                }
            }
            if parts.len() >= 6 {
                if let Ok(f) = parts[5].parse::<u8>() {
                    entry.flags = f;
                }
            }
            if parts.len() >= 7 {
                if let Ok(i) = parts[6].parse::<u8>() { entry.injured = i; }
            }
            if parts.len() >= 8 {
                if let Ok(s) = parts[7].parse::<u8>() {
                    const MAX_SHAKE: u8 = 12;
                    if s > entry.shake && s > 0 {
                        // 原版 FlamingWitherSkull 震动强度 4.0 在 NCLR 上体感过大；降为短促轻震。
                        *lock(&SHAKE_CLIENT) = (MAX_SHAKE, MAX_SHAKE, 1.2);
                    }
                    entry.shake = s;
                }
            }
            if parts.len() >= 12 {
                let has = parts[11] == "1";
                if has {
                    if let (Ok(tx), Ok(ty), Ok(tz)) = (parts[8].parse::<f32>(), parts[9].parse::<f32>(), parts[10].parse::<f32>()) {
                        entry.target = Some([tx, ty, tz]);
                    }
                } else {
                    entry.target = None;
                }
            }
        }
    }
    Ok(())
}

fn handle_sickness(msg: String, _context: &mut dyn IPayloadContext) -> Result<(), String> {
    let level = msg.trim().parse::<u8>().unwrap_or(0).min(3);
    CLIENT_SICKNESS.store(level, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}



// The uploaded package already provides a distinct pearl-crossbow item. Its charge
// lives on the actual stack, rather than on a player ID or an inventory slot.
const PEARL_CHARGE_KEY:&str="ws_pearl_loaded";
const PEARL_CROSSBOW:&str="wither_storm:crossbow_ender_pearl";
fn pearl_loaded(stack:&ItemStack)->bool{matches!(comp_get(&inventory_bomb_data(stack),PEARL_CHARGE_KEY),Some(Tag::Byte(1)))}
fn pearl_charge_duration(stack:&ItemStack)->i32{
    logic::pearl_charge_ticks(stack.enchantments().into_iter().filter(|(id,_)|id=="minecraft:quick_charge").map(|(_,l)|l).max().unwrap_or(0))
}
fn pearl_ammo(host:&dyn ServerHost,p:PlayerRef)->Option<(u32,ItemStack)>{
    p.inventory_slots(host)?.into_iter().filter(|(i,s)|(*i<=35||*i==40)&&s.count()>0&&s.item().id(host)=="minecraft:ender_pearl")
        .min_by_key(|(i,_)|if *i==40{0}else{*i+1})
}
struct PearlCrossbowPart;
#[mod_api::horizon_part]
impl ItemPart for PearlCrossbowPart {
    fn use_duration(&self,_host:&dyn Host,event:&mut UseDurationEvent<'_>){
        event.duration=if pearl_loaded(event.stack){0}else{pearl_charge_duration(event.stack)};
    }
    fn use_animation(&self,_host:&dyn ClientHost,event:&mut UseAnimationEvent<'_>){
        *event.animation=UseAnimation::Crossbow;
    }
    fn tooltip(&self,_host:&dyn ClientHost,event:&mut TooltipEvent<'_>){
        let label=if pearl_loaded(event.stack){"已装填末影珍珠".to_string()}else{format!("长按装填：{} tick",pearl_charge_duration(event.stack))};
        event.lines.push((Text::literal(label),0xFFFFFFFF));
    }
    fn use_item(&self, host:HostSide<'_>, event:&mut UseItemEvent<'_>)->Option<InteractionResult>{
        let HostSide::Server(host)=host else{return if pearl_loaded(event.stack){Some(InteractionResult::Success)}else{None}};
        let p=host.player(event.player)?;
        if p.is_spectator(host).unwrap_or(true){return Some(InteractionResult::Fail)}
        let e=p.entity();let living=host.living(e)?;
        let level=e.level(host)?;
        let Some(mut stack)=living.hand_item(host,event.hand)else{return Some(InteractionResult::Fail)};
        if stack.item().id(host)!=PEARL_CROSSBOW||stack.count()!=1{return Some(InteractionResult::Fail)}
        let mut data=inventory_bomb_data(&stack);
        let creative=p.is_creative(host).unwrap_or(false);
        if !pearl_loaded(&stack){
            if !creative&&pearl_ammo(host,p).is_none(){
                let _=p.action_bar(host,Text::literal("需要末影珍珠"));return Some(InteractionResult::Fail)
            }
            if let Some(pos)=e.position(host){play_sound(host,level,"minecraft:item.crossbow.loading_start",pos,0.8,1.0);}
            // Let the engine begin its mod-item use timer; releasing before completion consumes nothing.
            return None
        }
        let eye=e.eye_position(host)?;let rot=e.rotation(host)?;
        let Some(v)=logic::pearl_launch_velocity(rot[0] as f64,rot[1] as f64)else{return Some(InteractionResult::Fail)};
        // Start at the eye; native projectile collision, owner and teleport rules remain active.
        let Some(id)=host.summon(level.dimension_id(),"minecraft:ender_pearl",eye,Compound::new())else{return Some(InteractionResult::Fail)};
        let Some(pearl)=host.entity(id)else{return Some(InteractionResult::Fail)};
        let Some(proj)=host.projectile(pearl)else{let _=pearl.discard(host);return Some(InteractionResult::Fail)};
        if !proj.set_owner(host,Some(e))||!pearl.set_velocity(host,v){let _=pearl.discard(host);return Some(InteractionResult::Fail)}
        comp_remove(&mut data,PEARL_CHARGE_KEY);
        let mut patch=Compound::new();patch.insert("minecraft:custom_data".into(),Tag::Compound(data));
        if stack.apply_components(&patch).is_err(){let _=pearl.discard(host);return Some(InteractionResult::Fail)}
        let worn=if creative{Some(stack)}else{match stack.hurt_and_break(host,level,1,Some(p)){Ok(v)=>v,Err(_)=>{let _=pearl.discard(host);return Some(InteractionResult::Fail)}}};
        if living.set_hand_item(host,event.hand,worn)!=Ok(true){let _=pearl.discard(host);return Some(InteractionResult::Fail)}
        let _=p.set_item_cooldown(host,"wither_storm:crossbow_ender_pearl",10);
        play_sound(host,level,"minecraft:item.crossbow.shoot",eye,1.0,1.0);
        Some(InteractionResult::Success)
    }
}

struct FormidiBlade;

#[mod_api::horizon_part]
impl ItemPart for FormidiBlade {
    fn use_item(
        &self,
        host: HostSide<'_>,
        event: &mut UseItemEvent<'_>,
    ) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else {
            return Some(InteractionResult::Success);
        };
        let Some(player_ref) = host.player(event.player) else {
            return Some(InteractionResult::Success);
        };
        let pe = player_ref.entity();
        let Some(pp) = pe.position(host) else {
            return Some(InteractionResult::Success);
        };
        let mut hits = 0u32;
        if let Some(level) = pe.level(host) {
            if let Some(ents) = level.all_entities(host) {
                for other in ents {
                    if other.id() == pe.id() { continue; }
                    if STORMS.lock().map(|m| m.contains_key(&other.id())).unwrap_or(false) { continue; }
                    if other.tags(host).map(|t| t.iter().any(|x| x == "wither_storm" || x == "ws_core")).unwrap_or(false) { continue; }
                    if let Some(op) = other.position(host) {
                        let dx = op[0] - pp[0];
                        let dy = op[1] - pp[1];
                        let dz = op[2] - pp[2];
                        let d2 = dx * dx + dy * dy + dz * dz;
                        if d2 < 1.0 || d2 > 36.0 { continue; }
                        let dist = d2.sqrt();
                        let _ = other.hurt(host, "minecraft:explosion", 18.0, Some(pe), Some(pe));
                        let _ = other.set_velocity(host, [dx / dist * 1.4, 0.5, dz / dist * 1.4]);
                        hits += 1;
                    }
                }
            }
            play_sound(host, level, "wither_storm:formidi_blade_decharge", [pp[0], pp[1] + 1.0, pp[2]], 3.5, 0.9);
            send_particles(host, level, 1, [pp[0], pp[1] + 1.0, pp[2]], [5.0, 2.0, 5.0], 0.8, 60);
        }
        let msg = if hits > 0 { format!("最终之刃引爆！波及 {hits} 个目标") } else { "最终之刃引爆！".to_string() };
        let _ = player_ref.action_bar(host, Text::literal(msg));
        Some(InteractionResult::Success)
    }
}

struct EyeOfTheStorm;

#[mod_api::horizon_part]
impl ItemPart for EyeOfTheStorm {
    fn use_item(
        &self,
        host: HostSide<'_>,
        event: &mut UseItemEvent<'_>,
    ) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else {
            return Some(InteractionResult::Success);
        };
        let Some(player_ref) = host.player(event.player) else {
            return Some(InteractionResult::Success);
        };
        let pe = player_ref.entity();
        let Some(pp) = pe.position(host) else {
            return Some(InteractionResult::Success);
        };
        let yaw = pe.rotation(host).map(|r| r[0]).unwrap_or(0.0).to_radians();
        // MC 偏航角 0 朝 +Z，90 朝 -X。
        let dir = [-(yaw.sin() as f64), yaw.cos() as f64];
        let mut hits = 0u32;
        if let Some(level) = pe.level(host) {
            if let Some(ents) = level.all_entities(host) {
                for other in ents {
                    if other.id() == pe.id() { continue; }
                    if STORMS.lock().map(|m| m.contains_key(&other.id())).unwrap_or(false) { continue; }
                    if other.tags(host).map(|t| t.iter().any(|x| x == "wither_storm" || x == "ws_core")).unwrap_or(false) { continue; }
                    if let Some(op) = other.position(host) {
                        let dx = op[0] - pp[0];
                        let dy = op[1] - pp[1];
                        let dz = op[2] - pp[2];
                        let flat = (dx * dx + dz * dz).sqrt();
                        if flat < 0.3 || flat > 8.0 || dy.abs() > 5.0 { continue; }
                        let dot = (dx * dir[0] + dz * dir[1]) / flat;
                        if dot < 0.25 { continue; }
                        let _ = other.hurt(host, "minecraft:magic", 14.0, Some(pe), Some(pe));
                        let _ = other.set_velocity(host, [dx / flat * 0.9, 0.35, dz / flat * 0.9]);
                        hits += 1;
                    }
                }
            }
            play_sound(host, level, "wither_storm:tentacle_spike_stab", [pp[0], pp[1] + 1.0, pp[2]], 3.0, 1.2);
            send_particles(host, level, 0, [pp[0] + dir[0] * 3.0, pp[1] + 1.0, pp[2] + dir[1] * 3.0], [2.5, 1.0, 2.5], 0.4, 30);
        }
        let msg = if hits > 0 { format!("风暴之眼爆发！命中 {hits} 个目标") } else { "风暴之眼爆发！".to_string() };
        let _ = player_ref.action_bar(host, Text::literal(msg));
        Some(InteractionResult::Success)
    }
}

/// 护身符/相位仪：扫描并播报最近的凋零风暴（阶段、血量、距离）。
fn track_nearest(host: HostSide<'_>, event: &UseItemEvent<'_>, prefix: &str) -> Option<InteractionResult> {
    let HostSide::Server(host) = host else {
        return Some(InteractionResult::Success);
    };
    let Some(player_ref) = host.player(event.player) else {
        return Some(InteractionResult::Success);
    };
    let pe = player_ref.entity();
    let Some(pp) = pe.position(host) else {
        return Some(InteractionResult::Success);
    };
    let mut best: Option<(f64, u32, f32, f32)> = None;
    if let Some(level) = pe.level(host) {
        if let Some(ents) = level.all_entities(host) {
            for other in ents {
                let tags = other.tags(host).unwrap_or_default();
                if !tags.iter().any(|t| t == "wither_storm") { continue; }
                let mut stage = 0u32;
                for t in &tags {
                    if let Some(n) = t.strip_prefix("ws_stage_") { stage = n.parse().unwrap_or(0); }
                }
                if let Some(op) = other.position(host) {
                    let d = ((op[0]-pp[0]).powi(2)+(op[1]-pp[1]).powi(2)+(op[2]-pp[2]).powi(2)).sqrt();
                    let hp = host.living(other).and_then(|l| l.health(host)).unwrap_or(0.0);
                    let max = host.living(other).and_then(|l| l.max_health(host)).unwrap_or(0.0);
                    if best.map(|b| d < b.0).unwrap_or(true) { best = Some((d, stage, hp, max)); }
                }
            }
        }
        play_sound(host, level, "wither_storm:amulet_bind", [pp[0], pp[1] + 1.0, pp[2]], 0.8, 1.4);
    }
    let msg = match best {
        Some((d, stage, hp, max)) => format!("{prefix}：最近的风暴 {:.0} 格 · 阶段 {stage} · 生命 {:.0}/{:.0}", d, hp, max),
        None => format!("{prefix}：未感知到凋零风暴"),
    };
    let _ = player_ref.action_bar(host, Text::literal(msg));
    Some(InteractionResult::Success)
}




/// 超级信标 / 辅助信标：空手右键点亮，给范围内玩家上原版信标级增益，之后进入充能冷却。
#[derive(Default)]
struct SuperBeaconPart{support:bool}
fn beacon_block(node:BeaconNode,host:&dyn ServerHost)->bool{
 node.level.is_loaded(host,node.pos)&&node.level.block(host,node.pos).is_some_and(|b|b.id(host)==if node.support{"wither_storm:super_support_beacon"}else{"wither_storm:super_beacon"})
}
fn actual_beacon_layer(host:&dyn ServerHost,node:BeaconNode)->Option<u8>{
 if !beacon_block(node,host){return None}
 let read=|p|node.level.is_loaded(host,p).then(||node.level.block(host,p).map(|b|b.id(host))).flatten();
 if node.support{logic::withered_support_color(node.pos,read)}else{let n=logic::withered_pyramid_level(node.pos,read);(n>0).then_some(n)}
}
fn observe_beacon(host:&dyn ServerHost,level:LevelRef,pos:[i32;3],support:bool){
 let now=*lock(&TICK_COUNTER);let node=BeaconNode{level,pos,support,seen:now};
 if !beacon_block(node,host){return}
 let key=(level.dimension_id().to_owned(),pos);
 let mut nodes=lock(&BEACON_NODES);
 nodes.retain(|_,n|now.saturating_sub(n.seen)<=160);
 if nodes.len()<128||nodes.contains_key(&key){nodes.insert(key,node);}
}
fn beacon_center(p:[i32;3])->[f64;3]{p.map(|v|f64::from(v)+0.5)}
fn beacon_nodes(host:&dyn ServerHost,now:u64)->Vec<(BeaconNode,u8)>{
 let mut nodes=lock(&BEACON_NODES);
 nodes.retain(|_,n|now.saturating_sub(n.seen)<=160);
 let entries:Vec<_>=nodes.values().copied().collect();drop(nodes);
 let mut result:Vec<_>=entries.into_iter().filter_map(|n|actual_beacon_layer(host,n).map(|tier|(n,tier))).collect();
 result.sort_by_key(|(n,_)|(n.level.dimension_id().to_owned(),n.pos));
 result
}
fn linked_main(s:BeaconNode,nodes:&[(BeaconNode,u8)])->Option<BeaconNode>{
 nodes.iter().filter(|(b,_)|!b.support&&b.level==s.level)
  .filter_map(|(b,_)|logic::support_connection(b.pos,s.pos).map(|d|(*b,d)))
  .min_by(|(a,ad),(b,bd)|ad.total_cmp(bd).then(a.pos.cmp(&b.pos))).map(|(b,_)|b)
}
fn tick_withered_beacons(host:&mut dyn ServerHost,now:u64){
 if now%80!=0{return}
 let nodes=beacon_nodes(host,now);
 // At most one support of each actual platform color for each root. Nearest
 // valid link wins deterministically. The sector extends for all online
 // players in the real same dimension, never for another dimension.
 let mut supports:HashMap<(String,[i32;3],u8),(BeaconNode,BeaconNode,f64)>=HashMap::new();
 for &(s,color) in nodes.iter().filter(|(n,_)|n.support){
  if let Some(main)=linked_main(s,&nodes){let k=(main.level.dimension_id().to_owned(),main.pos,color);
   let d=logic::support_connection(main.pos,s.pos).unwrap_or(f64::INFINITY);
   if supports.get(&k).is_none_or(|(old,_,dist)|d<*dist||d==*dist&&s.pos<old.pos){supports.insert(k,(s,main,d));}
  }
 }
 beacon_visual::sync(host,now,&nodes,&supports);
 beacon_sound::sync(host,now,&nodes,&supports);
 if nodes.is_empty(){return}
 let players=host.players().server_players();
 let (regen,resist,strength,absorb,speed)=(host.effect_key("minecraft:regeneration"),host.effect_key("minecraft:resistance"),host.effect_key("minecraft:strength"),host.effect_key("minecraft:absorption"),host.effect_key("minecraft:speed"));
 for p in players{
  let e=p.entity();if e.is_alive(host)!=Some(true){continue}
  let (Some(level),Some(pos),Some(living))=(e.level(host),e.position(host),host.living(e))else{continue};
  // Keep the existing port's default effect bundle until original selectable
  // GUI/effect lists are available. Restore the true structure and cadence.
  if nodes.iter().any(|(n,_)|!n.support&&n.level==level&&logic::in_range(pos,beacon_center(n.pos),logic::WITHERED_BEACON_RADIUS)){
   for (key,amp) in [(regen,1),(resist,0),(strength,1)]{if let Some(k)=key{let _=living.add_effect(host,&ActiveEffect::new(k,300,amp,false,true,true));}}
  }
  if supports.values().any(|(s,b,_)|s.level==level&&logic::support_sector(b.pos,s.pos,pos)){
   for (key,amp) in [(absorb,1),(speed,0)]{if let Some(k)=key{let _=living.add_effect(host,&ActiveEffect::new(k,300,amp,false,true,true));}}
  }
 }
}
#[mod_api::horizon_part]
impl BlockPart for SuperBeaconPart{
 fn use_item_on(&self,host:&mut dyn ServerHost,event:&mut UseItemOnEvent<'_>)->Option<InteractionResult>{
  if self.support{return None}
  beacon_ritual::use_skulls(host,event)
 }
 fn use_without_item(&self,host:&mut dyn ServerHost,event:&mut UseWithoutItemEvent<'_>)->Option<InteractionResult>{
  let pos=event.click.pos;
  let Some(p)=host.player(event.click.player)else{return Some(InteractionResult::Success)};
  let Some(level)=p.entity().level(host)else{return Some(InteractionResult::Success)};
  let now=*lock(&TICK_COUNTER);let node=BeaconNode{level,pos,support:self.support,seen:now};
  observe_beacon(host,level,pos,self.support);
  let msg=match actual_beacon_layer(host,node){
   None if self.support=>"辅助信标需要同种铁、红石、钻石或绿宝石方块的3×3基座。".to_owned(),
   None=>"凋灵信标需要3×3青金石顶层和有效的金字塔基座。".to_owned(),
   Some(n) if self.support=>if linked_main(node,&beacon_nodes(host,now)).is_some(){
    format!("辅助信标：已连接主信标（基座类型 {}），沿连接方向提供效果。",n+1)
   }else{"辅助信标：基座正确，但附近没有已加载的有效主信标。".to_owned()},
   Some(n)=>format!("凋灵信标：{}级，持续为128格内玩家提供效果。",n)
  };
  let _=p.action_bar(host,Text::literal(msg));Some(InteractionResult::Success)
 }
}
#[mod_api::horizon_part]
impl BlockEntityPart for SuperBeaconPart{
 fn block_entity_tick_post(&self,host:&mut dyn ServerHost,event:&mut BlockEntityTickPostEvent<'_>){
  let now=*lock(&TICK_COUNTER);
  if now%80!=0{return}
  let (Some(pos),Some(level))=(event.entity.position(host),event.entity.level(host))else{return};
  observe_beacon(host,level,pos,self.support);
 }
}

#[derive(Default)]
struct GoldenAppleStewPart;

#[mod_api::horizon_part]
impl ItemPart for GoldenAppleStewPart {
    fn use_item(&self, host: HostSide<'_>, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else { return Some(InteractionResult::Success); };
        let Some(player_ref) = host.player(event.player) else { return Some(InteractionResult::Success); };
        let pe = player_ref.entity();
        let Some(living) = host.living(pe) else { return Some(InteractionResult::Fail) };
        let mut consumed_stack=None;
        let mut return_bowl=false;
        if !player_ref.is_creative(host).unwrap_or(false) {
            let Some(mut stack) = living.hand_item(host,event.hand) else { return Some(InteractionResult::Fail) };
            if stack.item().id(host) != "wither_storm:golden_apple_stew" || stack.count()==0 { return Some(InteractionResult::Fail); }
            let Some(bowl)=Identifier::parse("minecraft:bowl").ok().and_then(|id|host.item_key(&id)).map(ItemStack::of) else {return Some(InteractionResult::Fail)};
            consumed_stack=Some(stack.clone());
            let remainder = if stack.count()>1 {
                if stack.set_count(stack.count()-1).is_err() { return Some(InteractionResult::Fail); }
                return_bowl=true;
                Some(stack)
            } else { Some(bowl) };
            if living.set_hand_item(host,event.hand,remainder) != Ok(true) { return Some(InteractionResult::Fail); }
        }
        if !cure_player_sickness(host,player_ref) {
            if let Some(stack)=consumed_stack { let _=living.set_hand_item(host,event.hand,Some(stack)); }
            return Some(InteractionResult::Fail);
        }
        if return_bowl {
            if let Some(bowl)=Identifier::parse("minecraft:bowl").ok().and_then(|id|host.item_key(&id)).map(ItemStack::of){
                let _=player_ref.give_stack(host,bowl);
            }
        }
        let hp = living.health(host).unwrap_or(20.0);
        let max = living.max_health(host).unwrap_or(20.0);
        let _ = living.set_health(host,(hp+12.0).min(max));
        if let Some(k) = host.effect_key("minecraft:wither") { let _ = living.remove_effect(host,k); }
        if let Some(k) = host.effect_key("minecraft:regeneration") { let _ = living.add_effect(host,&ActiveEffect::new(k,200,1,false,true,true)); }
        if let (Some(level),Some(pos)) = (pe.level(host),pe.position(host)) {
            play_sound(host,level,"wither_storm:mob_cured",pos,0.9,1.0);
            for other in level.entities_in(host,pos.map(|v|v-16.0),pos.map(|v|v+16.0)).unwrap_or_default() {
                if other.id()==pe.id() || !logic::in_range(pos,other.position(host).unwrap_or([f64::INFINITY;3]),16.0) { continue; }
                let tags=other.tags(host).unwrap_or_default();
                if tags.iter().any(|t| t.starts_with(SICKNESS_TAG) || t=="ws_infected" || t==SICKENED_TAG) {
                    cure_mob_sickness(host,other,&tags);
                }
            }
        }
        let _ = player_ref.action_bar(host,Text::literal("金苹果煲：凋零病已净化，短暂免疫"));
        Some(InteractionResult::Success)
    }
}

#[derive(Default)]
struct WitherStormMod;

fn refresh_held_items(host: &mut dyn ServerHost) {
    // The core damage hook still consumes its exact selected-item snapshot.
    // Amulet priority reuses this same inventory read, even when it is not
    // selected; compare native item keys rather than allocate every ID.
    let amulet=Identifier::parse("wither_storm:amulet").ok().and_then(|id|host.item_key(&id));
    let mut map=HashMap::new();
    let mut carriers=std::collections::HashSet::new();
    for p in host.players().server_players() {
        let Some(slots)=p.inventory_slots(host) else{continue};
        let selected=p.selected_slot(host).map(|slot|slot as u32);
        for (slot,stack) in slots {
            if Some(slot)==selected{map.insert(p.entity().id(),stack.item().id(host).to_string());}
            if logic::amulet_slot(slot)&&stack.count()>0&&Some(stack.item())==amulet {
                carriers.insert(p.uuid());
            }
        }
    }
    *lock(&HELD_ITEMS)=map;
    *lock(&AMULET_PLAYERS)=carriers;
}

#[mod_api::horizon_mod]
impl Hooks for WitherStormMod {
    fn register_configs(&self,_:HostSide<'_>,event:&mut RegisterConfigsEvent<'_>){server_config::register(event);cave_audio::register(event);}
    fn config_loading(&self,side:HostSide<'_>,event:&mut ConfigLoadingEvent<'_>){
        if matches!(side,HostSide::Server(_)){server_config::loading(event.config);}else{cave_audio::config(event.config,false);}
    }
    fn config_reloading(&self,side:HostSide<'_>,event:&mut ConfigReloadingEvent<'_>){
        if matches!(side,HostSide::Server(_)){server_config::reloading(event.config);}else{cave_audio::config(event.config,true);}
    }
    fn config_unloading(&self,_:&mut dyn ServerHost,event:&mut ConfigUnloadingEvent<'_>){server_config::unloading(event.config);}
    fn compute_fov_modifier(&self,host:&dyn ClientHost,event:&mut ComputeFovModifierEvent<'_>){
        if phasometer::client_scoping(host){event.modifier=0.1;}
    }
    fn render_hand(&self,host:&dyn ClientHost,_event:&mut RenderHandEvent<'_, '_>)->Flow{
        if phasometer::client_scoping(host){Flow::Cancel}else{Flow::Continue}
    }
    fn gui_layer_pre(&self,host:&dyn ClientHost,event:&mut GuiLayerPreEvent<'_>)->Flow{
        if event.layer=="minecraft:crosshair"&&phasometer::client_scoping(host){
            phasometer::draw_scope(event.draw);
        }
        Flow::Continue
    }

    fn living_entity_use_item_finish(&self,host:HostSide<'_>,event:&mut LivingEntityUseItemFinishEvent<'_>){
        let HostSide::Server(host)=host else{return};
        if event.stack.item().id(host)!=PEARL_CROSSBOW||pearl_loaded(event.stack){return}
        let p=match event.entity{
            Some(id)=>host.players().server_players().into_iter().find(|p|p.entity().id()==id as u32),
            None=>host.players().acting_player().or_else(||host.players().singleplayer_profile().and_then(|p|host.player(p.uuid))),
        };
        let Some(p)=p else{return};
        if p.is_spectator(host).unwrap_or(true){return}
        let Some(mut stack)=event.result.as_ref().cloned()else{return};
        if stack.item().id(host)!=PEARL_CROSSBOW||stack.count()!=1||pearl_loaded(&stack){return}
        let mut data=inventory_bomb_data(&stack);data.insert(PEARL_CHARGE_KEY.into(),Tag::Byte(1));
        let mut patch=Compound::new();patch.insert("minecraft:custom_data".into(),Tag::Compound(data));
        if stack.apply_components(&patch).is_err(){return}
        if !p.is_creative(host).unwrap_or(false){
            let Some((slot,ammo))=pearl_ammo(host,p)else{return};
            if p.set_inventory_slot(host,slot,ammo.shrink(1)).is_err(){return}
        }
        // The finish hook owns the replacement; the native engine commits it to the active hand.
        *event.result=Some(stack);
        let e=p.entity();
        if let (Some(level),Some(pos))=(e.level(host),e.position(host)){play_sound(host,level,"minecraft:item.crossbow.loading_end",pos,1.,1.);}
        let _=p.action_bar(host,Text::literal("末影珍珠已装填"));
    }

    fn server_stopping(&self, host: &mut dyn ServerHost, _event: &mut ServerStoppingEvent) {
        ambience::server_reset();
        beacon_visual::server_reset();
        beacon_sound::reset();
        phasometer::reset();
        beacon_ritual::clear(host);
        lock(&BEACON_NODES).clear();
        sickened::reset();
        tractor_sickness::reset();
        falling_cluster::reset();
        symbiont_arena::reset();
        emergency::reset();
        let states:Vec<_>=lock(&STORMS).iter().map(|(id,st)|(*id,st.consumed,st.recovery_ticks,st.resummon_grace,st.hole_open,st.hole_timer,st.hole_need,st.dying||st.lethal_pending,st.death_ticks,st.chase)).collect();
        for (id,consumed,recovery,grace,open,elapsed,need,dying,death_tick,chase_state) in states {
            if let Some(ent) = host.entity(id) {
                save_consumed_tag(host, ent, consumed);
                save_recovery_tag(host, ent, recovery);
                save_resummon_grace_tag(host,ent,grace);
                chase::save(host,ent,chase_state);
                if open||need>0{save_hole(host,ent,open,elapsed,need);}
                if dying { let _ = save_collapse_checkpoint(host,ent,death_tick.min(logic::COLLAPSE_TICKS)); }
            }
        }
        clear_mass_debris(host);
        let bombs: Vec<_> = lock(&PRIMED_BOMBS).drain().collect();
        for (id, fuse) in bombs {
            if let Some(ent) = host.entity(id) { save_bomb_fuse(host, ent, fuse.remaining); }
        }
        let reward_tick=*lock(&TICK_COUNTER);
        symbiont_reward::flush(host,reward_tick);
        symbiont_reward::clear();
        village_hero::clear();
        let sym:Vec<_>=lock(&SYMBIONTS).drain().collect();
        for (id,st) in sym {if let Some(e)=host.entity(id){sym_save_checkpoint(host,e,&st);}}
        let cores:Vec<_>=lock(&CORE_FIGHTS).drain().collect();
        for (pid,f) in cores {
            let id={lock(&STORMS).get(&pid).and_then(|s|s.core_id)};
            if let Some(e)=id.and_then(|id|host.entity(id)){save_core_fight(host,e,f);}
        }
        lock(&CORE_DEFENSE_WARN).clear();lock(&CORE_SYM_MISSING).clear();
        lock(&CORE_DEFENSE_PARTS).clear();lock(&CORE_DEFENSE_ROOTS).clear();lock(&CORE_DEFENSE_HITS).clear();*lock(&CORE_DEFENSE_FORWARDING)=None;
        flight_release_all(host);
        bowels_release_holds(host);lock(&BOWELS_PEARL_PATHS).clear();lock(&BOWELS_PEARLS).clear();lock(&BOWELS_RETURN).clear();lock(&BOWELS_RELEASED).clear();
        lock(&BOWELS_PLANS).clear();lock(&PODIUM_READY).clear();
        lock(&SUM_NEXT_CHECK).clear();
        lock(&PENDING_BLASTS).clear();
        load_victories(host);
        lock(&FRAGMENTS).clear();lock(&VICTORY_HISTORY).clear();
        let clusters:Vec<_>=lock(&CLUSTERS).drain().collect();
        for (cid,cluster) in clusters{if let Some(e)=cluster_entity(host,cid,cluster){let _=e.discard(host);}}
        lock(&STORMS).clear();lock(&GROUND_CACHE).clear();
        lock(&CLUSTER_SHAPE_WIRES).clear();
        lock(&BLOCK_JOBS).clear();lock(&FLUID_JOBS).clear();lock(&PENDING_CONSUMED).clear();lock(&HELD_ITEMS).clear();lock(&AMULET_PLAYERS).clear();
        ADOPT_PLAYER_SEEN.store(false,std::sync::atomic::Ordering::Relaxed);
    }

    fn register_item_tint_sources(&self,_cx:&RegistrationContext,event:&mut RegisterItemTintSourcesEvent<'_>){amulet::register_tint(event);}
    fn item_tint_source(&self,host:&dyn ClientHost,event:&mut ItemTintSourceEvent<'_>){amulet::tint(host,event);}
    fn client_disconnecting(&self, _host: &dyn ClientHost, _event: &mut ClientDisconnectingEvent) {
        lock(&CLIENT_STORMS).clear();
        lock(&CLIENT_CLUSTER_SHAPES).clear();
        lock(&STORM_ANIM).clear();
        ambience::client_reset();
        cave_audio::reset();
        amulet::reset();
        beacon_visual::client_reset();
        *lock(&SHAKE_CLIENT) = (0, 0, 0.0);
        CLIENT_SICKNESS.store(0, std::sync::atomic::Ordering::Relaxed);
    }

    fn client_level_unload(&self,_host:&mut dyn ClientHost,_event:&mut ClientLevelUnloadEvent<'_>){
        ambience::client_reset();
        cave_audio::reset();
        amulet::reset();
        beacon_visual::client_reset();
        lock(&CLIENT_STORMS).clear();
        lock(&CLIENT_CLUSTER_SHAPES).clear();
        lock(&STORM_ANIM).clear();
        *lock(&SHAKE_CLIENT)=(0,0,0.);
        DRAW_LOD.store(0,std::sync::atomic::Ordering::Relaxed);
    }

    fn client_setup(&self,host:&mut dyn ClientHost,_event:&mut ClientSetupEvent){resolve_ring_pipeline(host);}
    fn client_resources_reloaded(&self,host:&mut dyn ClientHost,_event:&mut ClientResourcesReloadedEvent){resolve_ring_pipeline(host);}
    fn submit_custom_geometry(&self, host: &dyn ClientHost, event: &mut SubmitCustomGeometryEvent<'_>) {
        beacon_visual::render(host, &event.view, event.draw);
        submit_world_debris_rings(host, &event.view, event.draw);
        submit_world_tractor_beams(host, &event.view, event.draw);
    }

    fn client_tick_pre(&self, host: &mut dyn ClientHost, _event: &mut ClientTickPreEvent) {
        let ct = CLIENT_TICK.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        {
            let mut d = lock(&DIAG);
            if d.first_client_tick.is_none() { d.first_client_tick = Some(ct); }
        }
        // Server-side removal does not mutate a remote client's WASM state.
        if ct % 20 == 0 {
            lock(&CLIENT_CLUSTER_SHAPES).retain(|_,(_,last)|ct.saturating_sub(*last)<240);
            let expired: Vec<u32> = lock(&CLIENT_STORMS).iter()
                .filter(|(_, s)| logic::stale_sync(ct, s.last_sync))
                .map(|(id, _)| *id).collect();
            for id in expired {
                lock(&CLIENT_STORMS).remove(&id);
                lock(&STORM_ANIM).remove(&id);
            }
        }
        // 没有风暴实体时绝不烘焙/注册任何风暴模型。
        if !lock(&CLIENT_STORMS).is_empty() {
            ensure_kept_for_stages(host);
        }
        if SYMBIONT_SEEN.load(std::sync::atomic::Ordering::Relaxed) {
            ensure_kept_symbiont(host);
        }
    }

    fn register(&self, r: &mut dyn Registrar, _cx: &RegistrationContext) {
        { let mut d = lock(&DIAG); d.reg_start = CLIENT_TICK.load(std::sync::atomic::Ordering::Relaxed); }
        sickened_eggs::register(r);
        ambience::register(r);
        beacon_visual::register(r);
        let token = r
            .payload_handlers()
            .registrar("1")
            .optional()
            .play_to_client_typed::<String>(PayloadId(SYNC_CHANNEL.to_owned()), handle_sync);
        *lock(&SYNC_TOKEN) = Some(token);
        let shape_token=r.payload_handlers().registrar("1").optional().play_to_client_typed::<String>(PayloadId(CLUSTER_SHAPE_CHANNEL.to_owned()),handle_cluster_shape);
        *lock(&CLUSTER_SHAPE_TOKEN)=Some(shape_token);
        // Entity row is declared in the data registry, not dynamically during package registration.

        let sick = r
            .payload_handlers()
            .registrar("1")
            .optional()
            .play_to_client_typed::<String>(PayloadId(SICKNESS_CHANNEL.to_owned()), handle_sickness);
        *lock(&SICKNESS_TOKEN) = Some(sick);
        *lock(&SMASH_FLAME)=Some(r.particle_key("minecraft:flame"));
        *lock(&PARTICLE_KEYS) = Some([
            r.particle_key("minecraft:portal"),
            r.particle_key("minecraft:smoke"),
            r.particle_key("minecraft:large_smoke"),
            r.particle_key("minecraft:block"),
        ]);
        *lock(&BOMB_FX_KEYS)=Some([r.particle_key("minecraft:dust"),r.particle_key("minecraft:reverse_portal"),r.particle_key("minecraft:end_rod")]);
        let core = r.item_key("wither_storm:storm_core");
        *lock(&CORE_KEY) = Some(core);
        r.item_part(core, StormCore);
        // 原版物品移植（数据驱动的物品定义见 data/wither_storm/horizon/item/）。
        for id in [
            "eye_of_the_storm", "command_block_sword", "command_block_pickaxe", "formidi_blade",
            "amulet", "command_block_book", "golden_apple_stew", "tainted_dust",
            "withered_bone", "withered_flesh", "withered_spider_eye", "withered_nether_star",
            "phasometer", "crossbow_ender_pearl",
        ] {
            let _ = r.item_key(&format!("wither_storm:{id}"));
        }
        let mut tool_ids: Vec<String> = Vec::new();
        for tier in ["wooden_", "stone_", "iron_", "gold_", ""] {
            for tool in ["sword", "pickaxe", "axe", "hoe", "shovel"] {
                let id = format!("wither_storm:{tier}command_block_{tool}");
                if id != "wither_storm:command_block_sword" && id != "wither_storm:command_block_pickaxe" {
                    tool_ids.push(id);
                }
            }
        }
        for id in &tool_ids {
            let _ = r.item_key(id);
        }
        let eye = r.item_key("wither_storm:eye_of_the_storm");
        r.item_part(eye, EyeOfTheStorm);
        let formidi = r.item_key("wither_storm:formidi_blade");
        r.item_part(formidi, FormidiBlade);
        let amulet = r.item_key("wither_storm:amulet");
        r.item_part(amulet, amulet::Part);
        amulet::register_recipes(r, amulet);
        let phasometer = r.item_key("wither_storm:phasometer");
        r.item_part(phasometer, phasometer::PhasometerPart);
        phasometer::register_recipe(r, phasometer);
        let stew = r.item_key("wither_storm:golden_apple_stew");
        r.item_part(stew, GoldenAppleStewPart);
        let pearl_crossbow=r.item_key("wither_storm:crossbow_ender_pearl");
        r.item_part(pearl_crossbow, PearlCrossbowPart);
        *lock(&BOWELS_TICKET)=Some(r.register_ticket_controller("bowels_encounter",false));
        *lock(&FLIGHT_TICKET)=Some(r.register_ticket_controller("storm_flight",false));
        // 原版腐化方块移植（数据驱动方块，模板见 data/wither_storm/horizon/block/）。
        for id in [
            "tainted_stone", "tainted_dirt", "tainted_sand", "tainted_cobblestone", "tainted_planks",
            "tainted_log", "tainted_wood", "tainted_leaves", "tainted_glass", "tainted_fence",
            "tainted_fence_gate", "tainted_glass_pane", "tainted_dust_block", "tainted_flesh_block",
            "infected_flesh_block", "hardened_flesh_block", "tainted_sandstone", "tainted_cobblestone_slab",
            "tainted_cobblestone_stairs", "tainted_cobblestone_wall", "tainted_slab", "tainted_stairs",
            "tainted_torch", "tainted_pumpkin", "tainted_jack_o_lantern",
            "stripped_tainted_log", "stripped_tainted_wood", "tainted_chiseled_sandstone", "tainted_cut_sandstone",
            "tainted_cut_sandstone_slab", "tainted_smooth_sandstone", "tainted_smooth_sandstone_slab",
            "tainted_smooth_sandstone_stairs", "tainted_smooth_sandstone_wall", "tainted_sandstone_slab",
            "tainted_sandstone_stairs", "tainted_sandstone_wall", "tainted_stone_slab", "tainted_stone_stairs",
            "tainted_stone_button", "tainted_stone_pressure_plate", "tainted_carved_pumpkin", "tainted_mushroom",
            "tainted_trapdoor", "tainted_button", "tainted_pressure_plate", "tainted_door",
            "tainted_wall_torch", "potted_tainted_mushroom",
            "super_beacon", "super_support_beacon", "super_tnt", "formidibomb",
            "tainted_bone_pile", "tainted_skeleton_wall", "tainted_skull_ceiling",
            "tainted_zombie_sitting", "tainted_zombie_wall", "tainted_zombie_lying", "withered_phlegm_block",
        ] {
            let _ = r.block_key(&format!("wither_storm:{id}"));
        }
        // 超级信标 / 辅助信标：空手右键点亮范围增益。
        let beacon = r.block_key("wither_storm:super_beacon");
        r.block_part(beacon, SuperBeaconPart { support: false });
        r.block_entity_part_on_block(beacon, SuperBeaconPart { support: false });
        let support_beacon = r.block_key("wither_storm:super_support_beacon");
        r.block_part(support_beacon, SuperBeaconPart { support: true });
        r.block_entity_part_on_block(support_beacon, SuperBeaconPart { support: true });
        let bomb=r.block_key("wither_storm:formidibomb");
        r.block_part(bomb,FormidiAmbient);

        // 腐化目标方块 key 缓存（原版 52 条 tainting 归成 14 类）。
        {
            let mut m = lock(&TAINT_KEYS);
            for (kind, name) in [
                ("stone", "wither_storm:tainted_stone"),
                ("dirt", "wither_storm:tainted_dirt"),
                ("sand", "wither_storm:tainted_sand"),
                ("cobblestone", "wither_storm:tainted_cobblestone"),
                ("planks", "wither_storm:tainted_planks"),
                ("log", "wither_storm:tainted_log"),
                ("leaves", "wither_storm:tainted_leaves"),
                ("glass", "wither_storm:tainted_glass"),
                ("pumpkin", "wither_storm:tainted_pumpkin"),
                ("carved_pumpkin", "wither_storm:tainted_carved_pumpkin"),
                ("jack_o_lantern", "wither_storm:tainted_jack_o_lantern"),
                ("mushroom", "wither_storm:tainted_mushroom"),
                ("sandstone", "wither_storm:tainted_sandstone"),
                ("torch", "wither_storm:tainted_torch"),
            ] {
                m.insert(kind, r.block_key(name));
            }
        }
        // 结构方块表用到的所有方块 key（平台各 biome 变体、腹腔基座、超级信标金字塔）
        {
            let mut m = lock(&STRUCT_KEYS);
            let tables: [&[&str]; 11] = [
                &PLATFORM_PALETTE, &PLATFORM_DESERT_PALETTE, &PLATFORM_SNOWY_PALETTE,
                &PLATFORM_JUNGLE_PALETTE, &PLATFORM_TAIGA_PALETTE, &PLATFORM_SAVANNA_PALETTE,
                &PLATFORM_FOREST_PALETTE, &PODIUM_PALETTE, &BEACON_NO_PALETTE,
                &BEACON_SUPPORTS_PALETTE, &BEACON_MAX_PALETTE,
            ];
            for palette in tables {
                for spec in palette {
                    let name = spec.split('[').next().unwrap_or(spec);
                    if m.contains_key(name) { continue; }
                    m.insert(name.to_string(), r.block_key(name));
                }
            }
            for name in [
                "wither_storm:hardened_flesh_block", "wither_storm:infected_flesh_block",
                "wither_storm:tainted_flesh_block", "wither_storm:withered_phlegm_block",
                "wither_storm:tainted_bone_pile", "minecraft:glowstone",
            ] {
                if !m.contains_key(name) { m.insert(name.to_string(), r.block_key(name)); }
            }
        }
        { let mut d = lock(&DIAG); d.reg_end = CLIENT_TICK.load(std::sync::atomic::Ordering::Relaxed); }
    }

    fn client_tick_post(&self,host:&mut dyn ClientHost,_event:&mut ClientTickPostEvent){
        let now=CLIENT_TICK.load(std::sync::atomic::Ordering::Relaxed);
        cave_audio::tick(host,now);
        cave_audio::rumble_tick(host,now);
        let storm_states:Vec<_>={
            let mut map=lock(&CLIENT_STORMS);
            for st in map.values_mut(){st.hurt=st.hurt.saturating_sub(1);for f in &mut st.head_flash {*f=f.saturating_sub(1);}}
            map.iter().map(|(&id,s)|(id,s.stage,s.flags,s.last_sync)).collect()
        };
        // No world-camera call at the title screen or during an idle world.
        // The separate authoritative atmosphere snapshot can exist even when
        // the distant actual model is outside the entity rendering range.
        let camera=if !storm_states.is_empty()||ambience::needs_camera(now){host.camera()}else{None};
        ambience::tick(host,camera.as_ref(),&storm_states,now);
        // Preserve the previous model LOD logic (no change to effect density).
        if let Some(cam)=camera.as_ref(){
            let mut nearest=f64::MAX;
            for &(id,_,_,_) in &storm_states{
                if let Some(p)=host.entity(id).and_then(|e|e.position(host)){
                    let d=((p[0]-cam.position[0]).powi(2)+(p[1]-cam.position[1]).powi(2)+(p[2]-cam.position[2]).powi(2)).sqrt();
                    if d<nearest{nearest=d;}
                }
            }
            let lod=if nearest>180.0{2}else if nearest>96.0{1}else{0};
            DRAW_LOD.store(lod,std::sync::atomic::Ordering::Relaxed);
        }
        let mut sh=lock(&SHAKE_CLIENT);if sh.0>0{sh.0-=1;}
    }

    fn play_sound(&self,_context:&dyn LoopContext,event:&mut PlaySoundEvent<'_>){cave_audio::play(event);}

    fn compute_sky_color(&self,_host:&dyn ClientHost,event:&mut ComputeSkyColorEvent<'_>){
        *event.rgb=ambience::tint(*event.rgb,ambience::SKY,ambience::blend(event.partial));
    }
    fn compute_cloud_color(&self,_host:&dyn ClientHost,event:&mut ComputeCloudColorEvent<'_>){
        // Do not create clouds or change the user's cloud alpha/settings.
        *event.color=ambience::tint_cloud(*event.color,ambience::blend(event.partial));
    }
    fn compute_fog_color(&self,_host:&dyn ClientHost,event:&mut ComputeFogColorEvent<'_>){
        // The original atmospheric effect must not replace water/lava/snow
        // fog or other vanilla camera-submersion effects.
        if event.fog_type!=mod_api::client::fog::FogType::Atmospheric{return}
        *event.rgb=ambience::tint(*event.rgb,ambience::FOG,ambience::blend(event.partial));
    }

    /// 原版 PlayerCameraShaker：duration 内按 power*(rand*2-1)*duration/initialDuration 抖动。
    fn camera_shake(&self, host: &dyn ClientHost, event: &mut CameraShakeEvent<'_>) {
        if !cave_audio::visual().camera_shake{return}
        let (rem, total, power) = *lock(&SHAKE_CLIENT);
        if (rem == 0 || total == 0) && !cave_audio::rumble_active(){return;}
        let cam = host.camera();
        let t = cam.map(|c| c.partial_tick).unwrap_or(0.0);
        cave_audio::shake(CLIENT_TICK.load(std::sync::atomic::Ordering::Relaxed),t,event);
        if rem == 0 || total == 0 { return; }
        let f = (rem as f32 / total as f32).clamp(0.0, 1.0) * power;
        let n1 = ((rem as f32 * 12.9898 + t * 78.233).sin() * 43758.545).fract();
        let n2 = ((rem as f32 * 39.346 + t * 11.135).sin() * 24634.634).fract();
        let n3 = ((rem as f32 * 73.156 + t * 52.235).sin() * 19583.213).fract();
        event.shake.yaw += f * 0.28 * (n1 * 2.0 - 1.0);
        event.shake.pitch += f * 0.22 * (n2 * 2.0 - 1.0);
        event.shake.roll += f * 0.07 * (n3 * 2.0 - 1.0);
    }

    /// 原版 RenderWitherSicknessOverlay：患病时把玩家生命值条替换为凋零病图标。
    fn health_hud(&self, _host: &mut dyn ClientHost, event: &mut HealthHudEvent<'_>) -> Option<Vec<GuiDraw>> {
        if CLIENT_SICKNESS.load(std::sync::atomic::Ordering::Relaxed) == 0 { return None; }
        use std::borrow::Cow;
        use mod_api::client::hud_layout::{Blend, GuiDraw};
        let inputs = event.inputs;
        let health = inputs.health.floor() as i32;
        let health_max = inputs.max_health.floor() as i32;
        let absorption = inputs.absorption.floor() as i32;
        let rows = (((health_max + absorption) as f32 / 2.0 / 10.0).ceil() as i32).max(1);
        let row_height = (10 - (rows - 2)).max(3);
        let left = event.wi / 2 - 91;
        let top = event.hi - 39;
        let icon = |x: i32, y: i32, u: i32, v: i32| GuiDraw::Blit {
            texture: Cow::Borrowed(SICKNESS_SPRITE),
            blend: Blend::Textured,
            x, y, w: 9, h: 9,
            uv: [u as f32, v as f32],
            src: [9, 9],
            tex: [256, 256],
            color: 0xFFFFFFFF,
        };
        let highlight = inputs.damage_cooldown && ((inputs.tick / 3) & 1) == 1;
        let bg_u = if highlight { 25 } else { 16 };
        let total_hearts = ((health_max + absorption) as f32 / 2.0).ceil() as i32;
        let regen = if inputs.regeneration { Some(inputs.tick % (health_max + 5).max(1)) } else { None };
        let mut out = Vec::with_capacity((total_hearts * 2) as usize);
        let mut absorb_left = absorption;
        for i in (0..total_hearts).rev() {
            let row = ((i + 1) as f32 / 10.0).ceil() as i32 - 1;
            let x = left + (i % 10) * 8;
            let mut y = top - row * row_height;
            if health <= 4 {
                y += ((inputs.tick as u64).wrapping_mul(31).wrapping_add(i as u64) & 1) as i32;
            }
            if regen == Some(i) { y -= 2; }
            out.push(icon(x, y, bg_u, 0)); // 主世界 TOP=0
            if absorb_left > 0 {
                if absorb_left == absorption && absorption % 2 == 1 {
                    out.push(icon(x, y, 43, 0));
                    absorb_left -= 1;
                } else {
                    out.push(icon(x, y, 34, 0));
                    absorb_left -= 2;
                }
                continue;
            }
            if highlight {
                if i * 2 + 1 < health { out.push(icon(x, y, 34, 0)); continue; }
                if i * 2 + 1 == health { out.push(icon(x, y, 43, 0)); continue; }
            }
            if i * 2 + 1 < health { out.push(icon(x, y, 34, 0)); }
            else if i * 2 + 1 == health { out.push(icon(x, y, 43, 0)); }
        }
        Some(out)
    }

    fn register_render_pipelines(&self,_context:&RegistrationContext,event:&mut RegisterRenderPipelinesEvent<'_>){
        let id=Identifier::parse(RING_PIPELINE_ID).expect("valid pipeline id");
        event.pipelines.push(RenderPipeline::new(id.clone(),id,PipelineBlend::Translucent,WorldDepth::Tested)
            .textured(PipelineTexture::Sprite(Identifier::parse(DEBRIS_RING_SPRITE).expect("ring sprite"))).optional());
    }

    fn register_runtime_sprites(
        &self,
        _context: &RegistrationContext,
        event: &mut RegisterRuntimeSpritesEvent<'_>,
    ) {
        for (id, png) in [
            (BODY_SPRITE, BODY_PNG),
            (EMISSIVE_SPRITE, EMISSIVE_PNG),
            (INVUL_SPRITE, INVUL_PNG),
            (DEBRIS_RING_SPRITE, DEBRIS_RING_PNG),
            (BEAM_SPRITE, BEAM_PNG),
        ] {
            event.sprites.push(RuntimeSprite {
                atlas: TextureAtlas::Blocks,
                id: Identifier::parse(id).expect("valid sprite id"),
                png: png.to_vec(),
            });
        }
    }

    fn register_entity_renderers(
        &self,
        _context: &RegistrationContext,
        event: &mut RegisterEntityRenderersEvent<'_>,
    ) {
        event
            .renderers
            .register("wither_storm:wither_storm".into(), std::sync::Arc::new(StormRenderer));
        event
            .renderers
            .register("wither_storm:withered_symbiont".into(), std::sync::Arc::new(SymbiontRenderer));
        event.renderers.register(FLIGHT_CLUSTER_TYPE.into(),std::sync::Arc::new(FlightClusterRenderer));
        event.renderers.register(CORE_DEFENDER_TYPE.into(),std::sync::Arc::new(BowelsDefenderRenderer));
        event.renderers.register(CORE_DEFENDER_PART_TYPE.into(),std::sync::Arc::new(BowelsDefenderPartRenderer));
    }

    fn register_commands(&self, _host: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event.commands.push(Command::op("witherstorm stage <stage:integer>", 2));
        event.commands.push(Command::op("witherstorm kill", 2));
        event.commands.push(Command::op("witherstorm status", 2));
        event.commands.push(Command::op("witherstorm config",2));
        event.commands.push(Command::op("witherstorm diag", 2));
        event.commands.push(Command::op("witherstorm consume <amount:integer>", 2));
        event.commands.push(Command::op("witherstorm taint <radius:integer>", 2));
        event.commands.push(Command::op("witherstorm exit", 0));
        event.commands.push(Command::op("witherstorm symbiont", 2));
        event.commands.push(Command::op("witherstorm help", 0));
        event.commands.push(Command::op("witherstorm platform", 2));
        event.commands.push(Command::op("witherstorm beacon <tier:string>", 2));
    }

    fn run_mod_command(&self, host: &mut dyn ServerHost, event: &mut RunModCommandEvent<'_>) -> Flow {
        let inv = event.command;
        if inv.literals.first().map(|x| x.as_str()) != Some("witherstorm") {
            return Flow::Continue;
        }
        let sub = inv.literals.get(1).map(|x| x.as_str()).unwrap_or("");
        let target = {
            let map = lock(&STORMS);
            map.iter()
                .min_by_key(|(_, s)| s.age)
                .map(|(id, s)| (*id, s.stage, s.bar_id.clone(), s.consumed))
        };
        match sub {
            "config" => {
                let r=server_config::current();
                let _=host.commands().feedback(Text::literal(format!("healFromChomp = {} | keepWitherSicknessOnDeath = {} | tractorBeamsRemoveFluids = {} | amuletOverride = {} | canAttackHeads = {} | convertFallingBlocks = {} | flamingSkullSpeedModifier = {} | minimumRoarInterval = {} | maximumRoarInterval = {} | blockClusterPullSpeedModifier = {} | canClustersSpiralCounterClockwise = {} | canSummonSymbiont = {} | witherSicknessEnabled = {} | tractorBeamClusterPickUp = {} | tractorBeamClusterSpeedModifier = {} | boatingForTooLongDistractions = {} | boatingForTooLongSeconds = {} | tillShouldShowHole = {} | shouldShowHole = {} | randomBowelsEntrance = {} | shouldChaseWhenTargetStopped = {} | targetRunawayAttempts = {} | targettingDistractionsEnabled = {} | {}",r.heal_from_chomp,r.keep_sickness_on_death,r.tractor_beams_remove_fluids,r.amulet_override,r.can_attack_heads,r.convert_falling_blocks,r.flaming_skull_speed_modifier,r.min_roar_seconds,r.max_roar_seconds,r.block_cluster_pull_speed_modifier,r.can_clusters_spiral_counter_clockwise,r.can_summon_symbiont,r.wither_sickness_enabled,r.tractor_beam_cluster_pick_up,r.tractor_beam_cluster_speed_modifier,r.boating_for_too_long_distractions,r.boating_for_too_long_seconds,r.till_should_show_hole,r.should_show_hole,r.random_bowels_entrance,r.chase_when_stopped,r.runaway_attempts,r.distractions_enabled,server_config::FILE)));
            }
            "symbiont" => {
                let mut done = false;
                if let Some(p) = host.players().server_players().first().copied() {
                    let pe = p.entity();
                    if let (Some(pp), Some(lv)) = (pe.position(host), pe.level(host)) {
                        let dim = lv.dimension_id().to_string();
                        let yaw = pe.rotation(host).map(|r| r[0]).unwrap_or(0.0).to_radians();
                        let pos = [pp[0] - yaw.sin() as f64 * 8.0, pp[1] + 0.2, pp[2] + yaw.cos() as f64 * 8.0];
                        done = spawn_symbiont(host, lv, &dim, pos, 0, false, false).is_some();
                    }
                }
                let _ = host.commands().feedback(Text::literal(if done { "已在你前方召唤一只凋零共生体" } else { "召唤凋零共生体失败" }));
            }
            "stage" => {
                let Some(stage_i) = inv.argument("stage").and_then(|v| match v {
                    CommandArgumentValue::Integer(i) => Some(*i),
                    _ => None,
                }) else {
                    let _ = host.commands().feedback(Text::literal("用法：/witherstorm stage <0-16>"));
                    return Flow::Cancel;
                };
                let new = stage_i.clamp(0, (STAGE_COUNT - 1) as i32) as u8;
                if let Some((id, old, bar_id, _old_consumed)) = target {
                    if let Some(ent)=host.entity(id){
                        if ent.tags(host).is_some_and(|v|v.iter().any(|t|t==emergency::MARKER))&&!ent.remove_tag(host,emergency::MARKER){
                            let _=host.commands().feedback(Text::literal("无法清除危机进化存档标记，阶段未改变"));
                            return Flow::Cancel;
                        }
                    }
                    emergency::forget(id);
                    let new_consumed = STAGE_REQ[new as usize];
                    if let Some(st) = lock(&STORMS).get_mut(&id) {
                        st.stage = new;
                        st.recovery_ticks = 0;
                        st.age = (new as u64) * EVOLVE_TICKS + EVOLVE_TICKS / 2;
                        st.consumed = new_consumed;
                        st.tagged_consumed = new_consumed;
                    }
                    if let Some(ent) = host.entity(id) {
                        set_stage_tag(host, ent, old, new);
                        save_consumed_tag(host, ent, new_consumed);
                        save_recovery_tag(host, ent, 0);
                        if let Some(living) = host.living(ent) {
                            let _ = living.set_attribute_base(host, "minecraft:max_health", max_health_for(new) as f64);
                            let _ = living.set_attribute_base(host, "minecraft:armor", armor_for(new));
                        }
                        if let Some(level) = ent.level(host) {
                            sync_stage(host, id, new, level);
                            if let Some(pos) = ent.position(host) {
                                play_sound(host, level, "wither_storm:wither_storm_evolves", pos, 4.0, 0.7);
                                send_particles(host, level, 0, [pos[0], pos[1] + 12.0, pos[2]], [5.0, 6.0, 5.0], 0.6, 80);
                            }
                            if let Some(bar) = host.boss_bar(&bar_id) {
                                let _ = bar.set_name(host, Text::literal(stage_title(new)));
                                let _ = ent.set_custom_name(host, Some(Text::literal(stage_title(new))));
                            }
                        }
                    }
                    let _ = host.commands().feedback(Text::literal(format!("已设置凋零风暴阶段为 {new}（{}）", STAGE_NAME[new as usize])));
                } else {
                    let _ = host.commands().feedback(Text::literal("当前没有存活的凋零风暴"));
                }
            }
            "consume" => {
                let Some(amount) = inv.argument("amount").and_then(|v| match v {
                    CommandArgumentValue::Integer(i) => Some(*i),
                    _ => None,
                }) else {
                    let _ = host.commands().feedback(Text::literal("用法：/witherstorm consume <吞噬量>"));
                    return Flow::Cancel;
                };
                if let Some((id, stage, _, _)) = target {
                    if let Some(st) = lock(&STORMS).get_mut(&id) {
                        st.consumed = st.consumed.saturating_add(amount.max(0) as u64);
                    }
                    let _ = host.commands().feedback(Text::literal(format!("已为凋零风暴增加吞噬量 {amount}（当前阶段 {stage}）")));
                } else {
                    let _ = host.commands().feedback(Text::literal("当前没有存活的凋零风暴"));
                }
            }
            "kill" => {
                if let Some((id, _, _, _)) = target {
                    if let Some(ent) = host.entity(id) {
                        let _ = ent.hurt(host, "minecraft:out_of_world", 100000.0, None, None);
                        let _ = host.commands().feedback(Text::literal("已清除凋零风暴"));
                    }
                } else {
                    let _ = host.commands().feedback(Text::literal("当前没有存活的凋零风暴"));
                }
            }
            "status" => {
                if let Some((id, stage, _, consumed)) = target {
                    let hp = host.entity(id)
                        .and_then(|e| host.living(e))
                        .and_then(|l| l.health(host))
                        .unwrap_or(0.0);
                    let next = if (stage as usize) + 1 < STAGE_REQ.len() { STAGE_REQ[stage as usize + 1] } else { FINAL_REQ };
                    let core_alive = lock(&STORMS).get(&id).and_then(|s| s.core_id);
                    let core_txt = match core_alive {
                        Some(cid) => format!(" · 命令方块核心 #{cid} 存活（本体无敌）"),
                        None => String::new(),
                    };
                    let _ = host.commands().feedback(Text::literal(format!(
                        "凋零风暴 #{id} · {} · 生命 {:.0}/{:.0} · 吞噬量 {}/{}{}",
                        phase_label(stage), hp, max_health_for(stage), consumed, next, core_txt
                    )));
                } else {
                    let _ = host.commands().feedback(Text::literal("当前没有存活的凋零风暴"));
                }
            }
            "help" => {
                for line in [
                    "/witherstorm help — 显示这份帮助",
                    "/witherstorm status — 查看当前风暴阶段、血量、吞噬量",
                    "/witherstorm symbiont — 在玩家前方召唤一只测试用凋零共生体",
                    "/witherstorm stage <0-16> — 直接设置阶段",
                    "/witherstorm consume <数量> — 增加吞噬量（达到阈值会进化）",
                    "/witherstorm kill — 清除当前风暴",
                    "/witherstorm taint <半径> — 以玩家为中心强制腐化",
                    "/witherstorm platform — 在脚下铺召唤平台",
                    "/witherstorm beacon <no|supports|max> — 生成超级信标金字塔",
                    "/witherstorm exit — 把腹腔内的玩家送回原位置",
                    "/witherstorm diag — 显示分阶段启动/模型/小屋诊断摘要",
                ] {
                    let _ = host.commands().feedback(Text::literal(line));
                }
            }
            "exit" => {
                let mut done = false;
                for p in inv.player().into_iter() {
                    let ent = p.entity();
                    if ent.level(host).map(|l| l.dimension_id() != BOWELS_DIM).unwrap_or(true) { continue; }
                    let Some(r)=saved_bowels_return(host,p)else{continue};
                    if bowels_return_player(host,p,&r){done=true;}
                }
                let _ = host.commands().feedback(Text::literal(if done { "已把腹腔内的玩家送回原位置" } else { "没有玩家在风暴腹腔里" }));
            }
            "diag" => {
                let info = diag_summary();
                let _ = host.commands().feedback(Text::literal(info));
            }
            "beacon" => {
                let tier = inv.argument("tier").and_then(|v| match v {
                    CommandArgumentValue::String(s) => Some(s.to_string()),
                    _ => None,
                }).unwrap_or_else(|| "max".to_string());
                let n = place_beacon(host, &tier);
                let _ = host.commands().feedback(Text::literal(format!("已生成超级信标（{tier}），放置 {n} 个方块")));
            }
            "platform" => {
                let Some(p) = host.players().server_players().first().copied() else { return Flow::Continue };
                let (Some(pp), Some(pl)) = (p.entity().position(host), p.entity().level(host)) else { return Flow::Continue };
                place_platform(host, pl, pp);
                play_sound(host, pl, "wither_storm:command_block_activates", pp, 3.0, 1.0);
                let _ = host.commands().feedback(Text::literal("已在脚下铺出凋零风暴召唤平台"));
            }
            "taint" => {
                let radius = inv.argument("radius").and_then(|v| match v {
                    CommandArgumentValue::Integer(i) => Some(*i),
                    _ => None,
                }).unwrap_or(12).clamp(1, 48);
                taint_manual(host, radius);
            }
            _ => {
                let _ = host.commands().feedback(Text::literal("用法：/witherstorm <stage <0-16>|consume <数量>|kill|status|taint <半径>|exit|platform|beacon <no|supports|max>>"));
            }
        }
        Flow::Cancel
    }

    fn block_ignite(&self, level: &dyn LevelHost, event: &mut BlockIgniteEvent<'_>) -> Flow {
        let p = [event.pos.x, event.pos.y, event.pos.z];
        if let Some(state) = level.block_state(p) {
            let name = level.state_block(state).unwrap_or("").to_string();
            if name == "wither_storm:super_tnt" || name == "wither_storm:formidibomb" {
                let request = (event.dimension.key().id().to_string(), p, name == "wither_storm:formidibomb");
                let mut pending = lock(&PENDING_BLASTS);
                if !pending.contains(&request) && pending.len() < MAX_PRIMED_BOMBS { pending.push(request); }
                return Flow::Cancel;
            }
        }
        Flow::Continue
    }

    /// 原版召唤：在祭坛（或自动生成的小屋祭坛）上补放最后一只凋灵骷髅头时触发凋零风暴。
    fn entity_place(&self, host: &mut dyn ServerHost, event: &mut EntityPlaceEvent) -> Flow {
        let placed_ok = is_wither_skull_id(&event.state.block().id(host));
        if !placed_ok { return Flow::Continue; }
        let Some(placer_ent) = event.placer else { return Flow::Continue };
        let Some(player_ref) = host.living(placer_ent).and_then(|l| l.player(host)) else { return Flow::Continue };
        let Some(level) = placer_ent.level(host) else { return Flow::Continue };
        let Some(dimension) = player_ref.dimension(host).map(|d| d.to_string()) else { return Flow::Continue };
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        let _ = try_altar_summon(host, level, &dimension, pos, player_ref);
        Flow::Continue
    }

    fn hears_projectile_impacts(&self,_host:&dyn Host,event:&mut HearsProjectileImpactsEvent){
        event.hears|=sickened::hears_arrows()||symbiont_friendly::needs_impacts(lock(&SYMBIONTS).len())||!lock(&SYM_ORBIT).is_empty()||lock(&STORMS).values().any(|s|s.stage>=15&&s.hole_open&&!s.dying&&!s.lethal_pending);
    }
    fn projectile_launch(&self,host:&mut dyn ServerHost,event:&mut ProjectileLaunchEvent<'_>){sickened::arrow_launch(host,event);}
    fn projectile_impact(&self,host:&mut dyn ServerHost,event:&mut ProjectileImpactEvent<'_>)->Flow{
        if symbiont_friendly::blocks_impact(host,event){return Flow::Cancel}
        if event.kind=="minecraft:arrow"{sickened::arrow_impact(host,event);return Flow::Continue}
        if event.kind=="minecraft:shulker_bullet"{return sym_orbit_impact(host,event)}
        if event.cancelled||event.kind!="minecraft:ender_pearl"||event.owner==0||event.dimension==BOWELS_DIM{return Flow::Continue}
        let Some(p)=host.players().server_players().iter().copied().find(|p|p.entity().id()==event.owner)else{return Flow::Continue};
        let e=p.entity();
        let (Some(uuid),Some(origin),Some(level))=(e.uuid(host),e.position(host),e.level(host))else{return Flow::Continue};
        if level.dimension_id()!=event.dimension||!sym_player_eligible(host,p,level){return Flow::Continue}
        let ids:Vec<_>=lock(&STORMS).keys().copied().collect();
        for id in ids{
            let Some((anchor,storm_uuid,dim))=bowels_opening(host,id)else{continue};
            if dim==event.dimension&&logic::bowels_entry_near(anchor,event.at){
                let expires=(*lock(&TICK_COUNTER)).saturating_add(12);
                lock(&BOWELS_PEARLS).insert(event.owner,PearlEntry{player_uuid:uuid,storm_uuid,impact:event.at,origin,dimension:dim,expires});
                break
            }
        }
        // Leave vanilla impact/consumption untouched. Server tick confirms actual arrival before transfer.
        Flow::Continue
    }

    fn ender_pearl_teleport(&self,host:&mut dyn ServerHost,event:&mut EnderPearlTeleportEvent<'_>)->Flow{
        if event.cancelled{return Flow::Continue}
        let Some(p)=host.players().server_players().iter().copied().find(|p|p.entity().id()==event.owner.id())else{return Flow::Continue};
        let Some(level)=event.owner.level(host)else{return Flow::Continue};
        if !sym_player_eligible(host,p,level)||level.dimension_id()==BOWELS_DIM{return Flow::Continue}
        let ids:Vec<_>=lock(&STORMS).keys().copied().collect();
        for id in ids{
            let Some((anchor,uuid,dim))=bowels_opening(host,id)else{continue};
            if dim!=level.dimension_id()||!logic::bowels_entry_near(anchor,event.hit_at){continue}
            let r=BowelsReturn{pos:event.from,dim,owner:Some(uuid),released:false,owner_chunk:None,arena:[0,0],layout:1};
            if bowels_enter(host,p,level,r){lock(&BOWELS_PEARLS).remove(&event.owner.id());return Flow::Cancel}
        }
        Flow::Continue
    }

    fn entity_join_level(&self,host:&mut dyn ServerHost,event:&mut EntityJoinLevelEvent<'_>)->Flow{
        if let Some(e)=host.entity(event.entity){sickened::refresh_spawned_environment(host,e);symbiont_friendly::mark(host,e);}
        Flow::Continue
    }
    fn living_incoming_damage(&self,level:&mut dyn LevelRandomHost,event:&mut LivingIncomingDamageEvent<'_>)->Flow{
        if symbiont_friendly::blocks_damage(level,event.kind,event.source.causing,event.source.damage_type){return Flow::Cancel}
        if sickened::environment_blocks(level,event.entity,event.kind,event.source.damage_type){return Flow::Cancel}
        let id=event.entity as u32;
        if event.kind==FLIGHT_CLUSTER_TYPE{return Flow::Cancel;}
        if event.kind==CORE_DEFENDER_PART_TYPE{
            if let Some(link)=lock(&CORE_DEFENSE_PARTS).get(&id).copied(){
                defender_record_damage(link,event.source,event.container.new_damage(),false);
            }
            // Unbound helpers never have their own combat health or die in place of a root.
            return Flow::Cancel
        }
        if event.kind==CORE_DEFENDER_TYPE&&*lock(&CORE_DEFENSE_FORWARDING)!=Some(id){
            if let Some(link)=lock(&CORE_DEFENSE_ROOTS).get(&id).copied(){
                defender_record_damage(link,event.source,event.container.new_damage(),true);
            }
        }
        Flow::Continue
    }
    fn living_knockback(&self,_level:&mut dyn LevelRandomHost,event:&mut LivingKnockbackEvent<'_>)->Flow{
        if matches!(event.kind,CORE_DEFENDER_TYPE|CORE_DEFENDER_PART_TYPE|FLIGHT_CLUSTER_TYPE){Flow::Cancel}else{Flow::Continue}
    }
    fn living_experience_drop(&self,_host:&mut dyn ServerHost,event:&mut LivingExperienceDropEvent<'_>)->Flow{
        if matches!(event.kind,CORE_DEFENDER_PART_TYPE|FLIGHT_CLUSTER_TYPE){Flow::Cancel}else{Flow::Continue}
    }

    fn living_damage_pre(&self, _level: &mut dyn LevelRandomHost, event: &mut LivingDamagePreEvent<'_>) {
        let id = event.entity as u32;
        let dmg_type = event.source.damage_type;
        let bypass = dmg_type == "minecraft:out_of_world" || dmg_type == "minecraft:generic_kill";
        if lock(&FRAGMENTS).contains_key(&id) && !bypass {
            event.container.set_new_damage(0.0);
            event.container.set_post_attack_invulnerability_ticks(8);
            return;
        }
        // 原版凋零共生体：ATTACKING/SUMMONING 阶段完全无敌（m_6469_），只有 VULNERABLE 可受伤；
        // Boss 模式半血前受伤不会越过 50% 阈值（shouldNotGoOverHalfHealth）。
        let sym_damage=if event.kind==SYMBIONT_TYPE{lock(&SYMBIONTS).get(&id).cloned()}else{None};
        if let Some(sy)=sym_damage {
            if bypass { return; }
            if sy.stage != 2 {
                event.container.set_new_damage(0.0);
                event.container.set_post_attack_invulnerability_ticks(8);
                return;
            }
            // 进入易伤（VULNERABLE）窗口后允许直接打空血条击杀：原版半血锁只在非易伤施法循环里
            // 防止玩家跳过施法，不能把 4800 tick 的易伤窗口锁死在 30 血（实机反馈当前阶段打不死）。
            let _ = sy.half_limit;
            event.container.set_post_attack_invulnerability_ticks(6);
            return;
        }
        // 腹腔命令方块核心：只有原版 command_block_tools（命令方块工具 / 风暴之眼 / 终焉之刃）
        // 能造成伤害，且每次固定削掉最大生命的 1/4（原版 CommandBlockEntity.m_6469_）。
        let core_parent={lock(&STORMS).iter().find(|(_,s)|s.core_id==Some(id)).map(|(&id,_)|id)};
        if let Some(parent)=core_parent {
            if bypass { return; }
            if !lock(&CORE_FIGHTS).get(&parent).map(|f|f.ready).unwrap_or(false){
                event.container.set_new_damage(0.0);
                event.container.set_post_attack_invulnerability_ticks(4);
                return;
            }
            let allowed = event.source.causing > 0 && lock(&HELD_ITEMS)
                .get(&(event.source.causing as u32))
                .map(|n| {
                    symbiont_reward::command_tool(n)
                })
                .unwrap_or(false);
            if !allowed {
                event.container.set_new_damage(0.0);
                event.container.set_post_attack_invulnerability_ticks(4);
                return;
            }
            // 核心 100 血，每击固定四分之一；第四击致命。
            event.container.set_new_damage(25.0);
            event.container.set_post_attack_invulnerability_ticks(10);
            return;
        }
        let Some((stage, dying, age)) = lock(&STORMS).get(&id).map(|s| (s.stage, s.dying || s.lethal_pending, s.age)) else { return };
        // 无视无敌伤害（/kill、虚空、死亡过场）优先放行。
        if bypass { return; }
        if dying { event.container.set_new_damage(0.0); event.container.set_post_attack_invulnerability_ticks(8); return; }
        // 原版 makeInvulnerable：召唤后 50 秒启动无敌，不移动、不受伤害。
        if stage == 0 && age < STARTUP_TICKS && !dying {
            event.container.set_new_damage(0.0);
            event.container.set_post_attack_invulnerability_ticks(8);
            return;
        }
        let phase = STAGE_PHASE[stage.min(16) as usize];
        // 原版 m_6469_：phase > 3 且 witherStormInvulnerability 默认 true → 完全无敌并每 20 tick 回血 10；
        // 只有进入腹腔用命令方块工具摧毁核心才能击败。phase<=3 在苏醒后允许受伤（本体悬停 +10 格，近战够不到）。
        if !dying && phase > 3 {
            event.container.set_new_damage(0.0);
            event.container.set_post_attack_invulnerability_ticks(8);
            return;
        }
        // 阶段 0-3 基础护甲 8（原版 createAttributes armor=8），保留原版护甲减伤近似。
        let dmg = event.container.new_damage().max(0.0);
        if dmg > 0.0 && !dying {
            let eff = 8.0f32;
            let reduction = (eff / 5.0).max(eff - dmg / (2.0 + eff / 25.0));
            let final_dmg = dmg * (1.0 - reduction / 25.0).max(0.0);
            event.container.set_new_damage(final_dmg);
        }
        event.container.set_post_attack_invulnerability_ticks(8);
    }

    fn living_change_target(&self,host:&dyn Host,event:&mut LivingChangeTargetEvent<'_>)->Flow{
        sickened::change_target(host,event)
    }
    fn living_damage_post(&self,_host:&mut dyn LevelRandomHost,event:&mut LivingDamagePostEvent<'_>){
        sickened::hit(event);
        symbiont_reward::hit(event);
    }
    fn entity_interact(&self,side:HostSide<'_>,event:&mut EntityInteractEvent<'_>)->Option<InteractionResult>{
        let side=match side{HostSide::Client(h)=>return amulet::bind(HostSide::Client(h),event),HostSide::Server(h)=>{if let Some(result)=amulet::bind(HostSide::Server(&mut *h),event){return Some(result)}HostSide::Server(h)}};
        let HostSide::Server(host)=side else{return None};
        let entity=u32::try_from(event.entity).ok().and_then(|id|host.entity(id))?;
        if !sickened::sickened_villager(host,entity){return None}
        if let Some(p)=host.players().acting_player(){let _=p.action_bar(host,Text::literal("染病村民无法交易，使用金苹果炖菜治愈。"));}
        Some(InteractionResult::Consume)
    }
    fn living_death_post(&self,host:&mut dyn ServerHost,event:&mut LivingDeathPostEvent<'_>){
        let reward_tick=*lock(&TICK_COUNTER);
        symbiont_reward::finish(host,event,reward_tick);
        village_hero::finish(host,event,reward_tick);
        sickened::finish(host,event);
    }

    fn living_death(&self, host: &mut dyn ServerHost, event: &mut LivingDeathEvent<'_>) -> Flow {
        // CWSM hunchback phases cannot be defeated by an ordinary lethal hit:
        // rescue and evolve before ANY normal victory, loot or retirement path.
        if emergency::intercept(host,event){return Flow::Cancel;}
        let reward_tick=*lock(&TICK_COUNTER);
        symbiont_reward::capture(host,event,reward_tick);
        if let Some(e)=host.entity(event.entity){tractor_sickness::forget(host,e);}
        // A dying player retains the infection, but the lost max-health is reset.
        if let Some(player) = host.players().server_players().iter().find(|p| p.entity().id()==event.entity).copied() {
            if let Some(state)=read_player_sickness(host,player) {
                if let Some((state,restore))=server_config::death_sickness(server_config::current(),state){
                    if save_player_sickness(host,player,state)&&restore {
                        if let Some(l)=host.living(player.entity()) { let _=l.set_attribute_base(host,"minecraft:max_health",state.base); }
                    }
                }
            }
        }
        // 腹腔命令方块核心被摧毁：解除本体无敌并触发拆解/崩解/撕裂死亡过场。
        if let Some(dead_ent) = host.entity(event.entity) {
            if let Some(tags) = dead_ent.tags(host) {
                if defense_part(&tags).is_some(){lock(&CORE_DEFENSE_PARTS).remove(&dead_ent.id());return Flow::Continue;}
                if let Some((wave,slot))=defense_slot(&tags){core_defense_death(host,dead_ent,&tags,wave,slot);return Flow::Continue;}
                if let Some(slot)=core_guard_slot(&tags){
                    core_guard_death(host,dead_ent,&tags,slot);
                    return Flow::Continue;
                }
                if tags.iter().any(|t| t == FRAGMENT_MARK) {
                    lock(&FRAGMENTS).remove(&dead_ent.id());
                    if let Some(identity) = parse_fragment(&tags) {
                        let parent_ids: Vec<_> = lock(&STORMS).keys().copied().collect();
                        for parent_id in parent_ids {
                            if let Some(parent) = host.entity(parent_id) {
                                if parent.uuid(host) == Some(identity.group) {
                                    let _ = parent.remove_tag(host, &format!("ws_fragment_created_{}",identity.role));
                                    break;
                                }
                            }
                        }
                    }
                    lock(&CLIENT_STORMS).remove(&dead_ent.id());
                    if let (Some(p), Some(lv)) = (dead_ent.position(host), dead_ent.level(host)) {
                        play_sound(host, lv, "wither_storm:wither_storm_death", p, 3.0, 0.9);
                        send_particles(host, lv, 0, p, [2.0,2.0,2.0], 0.25, 20);
                    }
                    return Flow::Continue;
                }
                if tags.iter().any(|t| t == "ws_symbiont") {
                    let core_uuid=core_owner_uuid(&tags).or_else(|| {
                        let st={lock(&SYMBIONTS).get(&(event.entity as u32)).cloned()};
                        st.filter(|s|s.non_boss&&s.rush)
                            .filter(|_|dead_ent.level(host).map(|l|l.dimension_id()==BOWELS_DIM).unwrap_or(false))
                            .and_then(|s|host.entity(s.storm_id)).and_then(|p|p.uuid(host))
                    });
                    if let Some(uuid)=core_uuid {
                        let ids:Vec<_>=lock(&STORMS).keys().copied().collect();
                        if let Some(pid)=ids.into_iter().find(|id|host.entity(*id).and_then(|e|e.uuid(host))==Some(uuid)){
                            let f={let mut fs=lock(&CORE_FIGHTS);fs.get_mut(&pid).filter(|f|f.wave==2&&!f.ready).map(|f|{f.symbiote_spawned=true;f.symbiote_defeated=true;*f})};
                            if f.is_some(){lock(&CORE_SYM_MISSING).remove(&pid);}
                            let core={lock(&STORMS).get(&pid).and_then(|s|s.core_id)};
                            if let (Some(f),Some(e))=(f,core.and_then(|id|host.entity(id))){save_core_fight(host,e,f);}
                        }
                    }
                    let dead_sy = lock(&SYMBIONTS).remove(&(event.entity as u32));
                    if let Some(st) = dead_sy {
                        if let Some(bar_id) = st.bar_id {
                            if let Some(bar) = host.boss_bar(&bar_id) { let _ = bar.remove(host); }
                        }
                    }
                    if let (Some(dpos), Some(dlev)) = (dead_ent.position(host), dead_ent.level(host)) {
                        play_sound(host, dlev, "wither_storm:withered_symbiont_death", [dpos[0], dpos[1]+1.5, dpos[2]], 3.0, 1.0);
                        send_particles(host, dlev, 0, [dpos[0], dpos[1]+1.5, dpos[2]], [1.5, 2.0, 1.5], 0.35, 60);
                        // 共生体死亡：其召唤的小怪一起清除。
                        if let (Some(uuid),Some(ents)) = (dead_ent.uuid(host),dlev.all_entities(host)) {
                            let owner=logic::sym_owner_tag(uuid);
                            for m in ents {
                                if m.tags(host).map(|t| t.iter().any(|x| x == &owner)).unwrap_or(false) {
                                    let _ = m.hurt(host, "minecraft:out_of_world", 100000.0, None, None);
                                }
                            }
                        }
                    }
                    return Flow::Continue;
                }
                if tags.iter().any(|t| t == SICKENED_TAG) {
                    if let (Some(dpos),Some(dlev))=(dead_ent.position(host),dead_ent.level(host)) {
                        let mut item=Compound::new();item.insert("id".into(),Tag::String("wither_storm:tainted_dust".into()));item.insert("count".into(),Tag::Int(1));
                        let mut drop=Compound::new();drop.insert("Item".into(),Tag::Compound(item));drop.insert("PickupDelay".into(),Tag::Short(10));
                        let _=host.summon(dlev.dimension_id(),"minecraft:item",dpos,drop);
                    }
                } else {
                    sickened::capture(host,dead_ent,&tags,event);
                }
                if tags.iter().any(|t| t == "ws_core") {
                    lock(&CORE_DEFENSE_WARN).remove(&dead_ent.id());
                    let mapped={lock(&STORMS).iter().find(|(_,s)|s.core_id==Some(dead_ent.id())).map(|(&id,_)|id)};
                    let owner=core_owner_uuid(&tags).or_else(||mapped.and_then(|id|host.entity(id)).and_then(|e|e.uuid(host)));
                    let parent=owner.and_then(|u|find_storm_owner(host,u)).or_else(||mapped.and_then(|id|host.entity(id)).filter(|e|owner.is_none()||e.uuid(host)==owner));
                    if let Some(uuid)=owner{record_victory(host,uuid,logic::VictoryStatus::CoreDestroyed);bowels_release_owner(host,uuid);}
                    if let Some(e)=parent{
                        let _=e.add_tag(host,"ws_core_defeated");
                        let progress=lock(&STORMS).get(&e.id()).filter(|s|s.dying).map(|s|s.death_ticks).unwrap_or(0);
                        let _=save_collapse_checkpoint(host,e,progress);
                        lock(&CORE_FIGHTS).remove(&e.id());lock(&CORE_SYM_MISSING).remove(&e.id());
                        if let Some(st)=lock(&STORMS).get_mut(&e.id()){st.core_id=None;if !st.dying{st.lethal_pending=true;}}
                    }
                    if let (Some(uuid),Some(lv))=(owner,dead_ent.level(host)){
                        let owner=logic::core_owner_tag(uuid);
                        if let Some(ents)=lv.all_entities(host){
                            for e in ents {
                                if e.id()==dead_ent.id(){continue}
                                let Some(t)=e.tags(host) else{continue};
                                if !t.iter().any(|v|v==&owner){continue}
                                if defense_slot(&t).is_some(){defender_forget_root(host,e);let _=e.discard(host);}
                                else if t.iter().any(|v|v=="ws_core_visual")||core_guard_slot(&t).is_some()||defense_part(&t).is_some(){lock(&CORE_DEFENSE_PARTS).remove(&e.id());let _=e.discard(host);}
                                else if t.iter().any(|v|v=="ws_core_mob"||v=="ws_symbiont"){let _=e.hurt(host,"minecraft:out_of_world",100000.0,None,None);}
                            }
                        }
                    }
                    if let (Some(cpos), Some(clevel)) = (dead_ent.position(host), dead_ent.level(host)) {
                        play_block_sound(host, clevel, "wither_storm:command_block_death", cpos, 6.0, 0.8);
                        send_particles(host, clevel, 0, [cpos[0], cpos[1] + 2.0, cpos[2]], [4.0, 4.0, 4.0], 0.5, 80);
                    }
                    return Flow::Continue;
                }
            }
        }
        let id = event.entity;
        let removed = { lock(&STORMS).remove(&id) };
        let Some(st) = removed else { return Flow::Continue };
        emergency::forget(id);
        // Administrative removal should clean active visuals immediately.
        // Released death-sequence groups already have their own short lifetime.
        clear_fragment_clusters(host,id);
        flight_release(host,id);
        if lock(&STORMS).is_empty() { tractor_sickness::reset(); cure_loaded_sickness(host); }
        if let Some(ent) = host.entity(id) {
            if let Some(group) = ent.uuid(host) { record_victory(host,group,logic::VictoryStatus::Retired);retire_loaded_fragments(host, group);bowels_release_owner(host,group); }
        }
        lock(&CORE_FIGHTS).remove(&id);lock(&CORE_SYM_MISSING).remove(&id);
        let sym_ids: Vec<u32> = lock(&SYMBIONTS).iter().filter(|(_, sy)| sy.storm_id == id).map(|(k, _)| *k).collect();
        for sid in sym_ids {
            if let Some(se) = host.entity(sid) {
                let _ = se.hurt(host, "minecraft:out_of_world", 100000.0, None, None);
            }
        }
        if let Some(bar) = host.boss_bar(&st.bar_id) {
            let _ = bar.remove(host);
        }
        lock(&CLIENT_STORMS).remove(&id);
        if let Some(ent) = host.entity(id) {
            if let (Some(pos), Some(level)) = (ent.position(host), ent.level(host)) {
                play_sound(host, level, "wither_storm:wither_storm_death", pos, 8.0, 0.6);
                send_particles(host, level, 0, [pos[0], pos[1] + 6.0, pos[2]], [6.0, 8.0, 6.0], 0.5, 160);
                send_particles(host, level, 2, [pos[0], pos[1] + 6.0, pos[2]], [5.0, 7.0, 5.0], 0.2, 60);
                let mut drops: Vec<(&str, i32)> = vec![
                    ("wither_storm:storm_core", 1),
                    ("wither_storm:withered_flesh", 3),
                    ("wither_storm:withered_bone", 2),
                    ("wither_storm:tainted_dust", 4),
                ];
                if st.stage >= 15 {
                    drops.push(("wither_storm:withered_nether_star", 1));
                    drops.push(("wither_storm:withered_spider_eye", 2));
                }
                for (i, (drop_id, count)) in drops.iter().enumerate() {
                    let mut item = Compound::new();
                    item.insert("id".into(), Tag::String((*drop_id).into()));
                    item.insert("count".into(), Tag::Int(*count));
                    let mut drop = Compound::new();
                    drop.insert("Item".into(), Tag::Compound(item));
                    drop.insert("PickupDelay".into(), Tag::Short(10));
                    drop.insert("Age".into(), Tag::Short(0));
                    let ang = i as f64 * 1.1;
                    let mut landing=[pos[0]+ang.cos(),pos[1]+3.0,pos[2]+ang.sin()];
                    if st.dying {
                        if let Some(ground)=collapse_ground(host,level,landing){
                            let safe=[landing[0],ground as f64+1.25,landing[2]];
                            if level.is_loaded(host,safe.map(|v|v.floor() as i32)){landing=safe;}
                        }
                    }
                    let _ = host.summon(level.dimension_id(), "minecraft:item", landing, drop);
                }
                let _ = host.commands().run_command("say 凋零风暴已被击败，风暴核心与凋零战利品已掉落。");
            }
        }
        Flow::Continue
    }

    fn server_tick(&self, host: &mut dyn ServerHost, _event: &mut ServerTickEvent<'_>) {
        let now = {
            let mut t = lock(&TICK_COUNTER);
            *t += 1;
            *t
        };
        { let mut d = lock(&DIAG); if d.first_server_tick.is_none() { d.first_server_tick = Some(now); } }
        if now % 4 == 0 {
            if !lock(&STORMS).is_empty(){refresh_held_items(host);}
            else{lock(&HELD_ITEMS).clear();lock(&AMULET_PLAYERS).clear();}
        }
        flush_defender_damage(host);
        sickened::flush(host,now);
        symbiont_reward::flush(host,now);
        village_hero::prune(now);
        emergency::tick(host,now);
        if now%20==0{prune_defender_parts(host);symbiont_arena::prune(host);}
        process_altar_cleanup(host);
        if now%5==0 {bowels_update_holds(host);}
        bowels_ensure(host);
        if now == 1 {
            if let Some(p) = host.players().server_players().first().copied() {
                let summary = diag_summary();
                let _ = p.action_bar(host, Text::literal(summary));
            }
        }
        tick_withered_beacons(host,now);
        beacon_ritual::tick(host,now);
        phasometer::tick(host,now);
        // 读档后立即认领已有风暴并下发真实阶段：玩家首次出现的那一 tick 立刻认领
        // （避免开场按默认 stage=0 先画成第一形态），之后每 20 tick 兜底。
        let has_player = host.players().server_players().first().is_some();
        let first_player_tick = has_player && !ADOPT_PLAYER_SEEN.swap(true, std::sync::atomic::Ordering::Relaxed);
        if !has_player { ADOPT_PLAYER_SEEN.store(false, std::sync::atomic::Ordering::Relaxed); }
        if now == 1 || first_player_tick || now % 20 == 0 {
            load_victories(host);
        }
        if first_player_tick || now % 20 == 0 {
            adopt_storms(host);
            adopt_primed_bombs(host);
            adopt_fragments(host);
            clean_completed_core_entities(host);
            ensure_fragments(host);
            tick_inventory_bombs(host);
        }
        if now % 20 == 0 {
            flight_prune(host);
            if now%100==0{tractor_sickness::prune(now);}
            tick_sickness(host, now);
        }
        process_blasts(host);
        tick_released_clusters(host);
        sync_cluster_shapes(host,now);
        if now % 2 == 0 { tick_fragments(host, now); }
        // 风暴已消散/被移除时，清掉它残留的方块簇展示实体与删块任务。
        if now % 20 == 0 {
            let mut alive_ids: Vec<u32> = lock(&STORMS).keys().copied().collect();
            alive_ids.extend(lock(&FRAGMENTS).keys().copied());
            let orphan:Vec<_>=lock(&CLUSTERS).iter().filter(|(_,c)|c.motion.pulling()&&!alive_ids.contains(&c.owner)).map(|(&cid,&c)|(cid,c)).collect();
            for (cid, c) in orphan{let _=retire_cluster(host,cid,c);}
            lock(&BLOCK_JOBS).retain(|j| alive_ids.contains(&j.id));
            lock(&FLUID_JOBS).retain(|id,_| alive_ids.contains(id));
        }
        // Only remove this mod's orphan displays; never cancel vanilla display loads.
        if first_player_tick || now % 200 == 0 {
            let tracked: Vec<u32> = lock(&CLUSTERS).keys().copied().collect();
            for lv in online_levels(host) {
                if let Some(ents) = lv.all_entities(host) {
                    for e in ents {
                        if tracked.contains(&e.id()) { continue; }
                        if e.kind(host).map(|k| k.id(host)==FLIGHT_CLUSTER_TYPE || k.id(host)=="minecraft:block_display").unwrap_or(false)
                            && e.tags(host).map(|t| t.iter().any(|x| x == "ws_cluster")).unwrap_or(false) {
                            let _ = e.discard(host);
                        }
                    }
                }
            }
        }
        // 进世界后先在出生点旁边立起原版那座风暴小屋（storm_spawn_platform）。
        // 小屋位置记在玩家持久化数据里：重进同一个存档只会认领原来的小屋，不会另盖一座。
        // 建造过程拆成分 tick 任务（progress_storm_hut），不在 server_tick 内同步铺完整座小屋。
        {
            let player_info = host.players().server_players().first().copied().and_then(|p| {
                let ent = p.entity();
                match (ent.position(host), ent.level(host), p.dimension(host)) {
                    (Some(feet), Some(level), Some(dim)) => Some((p, feet, level, dim.to_string())),
                    _ => None,
                }
            });
            if let Some((p, feet, level, dim)) = player_info
                && dim == "minecraft:overworld"
            {
                // 同一进程内切换存档/新开世界时重置小屋相关的内存状态，
                // 避免把上一个世界的小屋坐标、已封存标记、重试计数带进新世界。
                if let Some(uid) = level.world_uid(host) {
                    let changed = {
                        let mut known = lock(&HUT_UID);
                        if *known != Some(uid) { *known = Some(uid); true } else { false }
                    };
                    if changed {
                        *lock(&HUT_JOB) = None;
                        *lock(&HUT) = None;
                        *lock(&HUT_MARK) = None;
                        *lock(&HUT_ATTEMPTS) = 0;
                        HUT_SEALED.store(false, std::sync::atomic::Ordering::Relaxed);
                    }
                }
                if now % 40 == 0
                    && !HUT_SEALED.load(std::sync::atomic::Ordering::Relaxed)
                    && lock(&HUT_JOB).is_none()
                {
                    let saved = read_saved_hut(host, p);
                    // 第一次跑（新进程/刚进这个存档）内存里还没有小屋：先看玩家存档里有没有上次记下的。
                    if lock(&HUT).is_none() {
                        if let Some((center, origin, sdim, mark)) = saved.clone()
                            && sdim == dim
                            && level.is_loaded(host, mark)
                        {
                            if hut_intact(host, level, mark) {
                                let mut hut = lock(&HUT);
                                *hut = Some((center, origin, sdim));
                                *lock(&HUT_MARK) = Some(mark);
                            } else {
                                // 区块已加载而标记方块不在：小屋已经被用掉/拆掉，不重新盖。
                                HUT_SEALED.store(true, std::sync::atomic::Ordering::Relaxed);
                            }
                        }
                        // 区块没加载：这轮无法判定，等靠近/区块加载后再认领。
                    }
                    // 一次加锁读取状态，避免同一表达式重复 lock(&HUT) 自死锁。
                    let (missing, stale) = {
                        let hut = lock(&HUT);
                        let mark = *lock(&HUT_MARK);
                        let missing = match hut.as_ref() {
                            None => true,
                            Some((_c, _o, d)) => d != &dim,
                        };
                        let stale = match (hut.as_ref(), mark) {
                            (Some((_c, _o, d)), Some(m)) if d == &dim => {
                                level.is_loaded(host, m) && !hut_intact(host, level, m)
                            }
                            _ => false,
                        };
                        (missing, stale)
                    };
                    if stale {
                        let mut hut = lock(&HUT);
                        *hut = None;
                        *lock(&HUT_MARK) = None;
                        HUT_SEALED.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    if missing
                        && !stale
                        && !HUT_SEALED.load(std::sync::atomic::Ordering::Relaxed)
                        && lock(&HUT_JOB).is_none()
                    {
                        // 本维度的记录还在但区块未加载：等区块加载后再认领，别急着判成没盖过。
                        let waiting = saved.as_ref().is_some_and(|(_c, _o, sdim, mark)| sdim == &dim && !level.is_loaded(host, *mark));
                        if waiting {
                            // 下一轮再看
                        } else if saved.is_some() {
                            // 有其他维度的旧记录：说明这座存档已经有过小屋，不再盖。
                            HUT_SEALED.store(true, std::sync::atomic::Ordering::Relaxed);
                        } else {
                            let retry = {
                                let mut n = lock(&HUT_ATTEMPTS);
                                if *n < 30 { *n += 1; true } else { false }
                            };
                            if retry {
                                let _ = place_storm_hut(host, level, feet, &dim, p);
                            }
                        }
                    }
                }
                // 每 tick 推进一小步建造任务（最多 budget 个方块）。
                if lock(&HUT_JOB).is_some() {
                    if let Some(res) = progress_storm_hut(host) {
                        {
                            let mut d = lock(&DIAG);
                            d.hut_end_tick = Some(now);
                            d.hut_blocks = res.placed;
                        }
                        if res.placed > 0 {
                            write_saved_hut(host, p, res.center, res.origin, &res.dim, res.mark);
                            play_sound(host, level, "wither_storm:command_block_activates", feet, 2.0, 0.7);
                            let _ = p.action_bar(host, Text::literal("东边出现了一座风暴小屋 · 用风暴核心在那里召唤"));
                        }
                    }
                }
            }
        }
        let ids: Vec<u32> = lock(&STORMS).keys().copied().collect();
        for id in ids {
            let Some(ent) = host.entity(id) else {
                flight_release(host,id);
                lock(&FLUID_JOBS).remove(&id);
                let bar_id = lock(&STORMS).remove(&id).map(|s| s.bar_id);
                if let Some(bar_id) = bar_id {
                    if let Some(bar) = host.boss_bar(&bar_id) { let _ = bar.remove(host); }
                }
                lock(&CLIENT_STORMS).remove(&id);
                continue;
            };
            // General entity renderer explicitly bypasses distance/frustum/occlusion
            // when bounds are infinite. Reapply the session-only giant-entity override.
            if now % 20 == 0 {
                let _ = ent.set_render_bounding_box(host, Some(logic::storm_render_bounds()));
            }
            let pos = ent.position(host);
            let level = ent.level(host);

            let hp = host.living(ent).and_then(|l| l.health(host)).unwrap_or(BASE_HEALTH);
            let max_hp = host.living(ent).and_then(|l| l.max_health(host)).unwrap_or(BASE_HEALTH).max(1.0);

            // Core victory: suspend all attacks and terrain jobs, persist the callback
            // before starting the visible collapse, then resume precisely on adoption.
            let resume_tick=if lock(&STORMS).get(&id).is_some_and(|s|s.lethal_pending&&!s.dying){
                ent.tags(host).and_then(|tags|logic::collapse_checkpoint(&tags)).unwrap_or(0)
            }else{0};
            let begin = {
                let mut map=lock(&STORMS);
                if let Some(st)=map.get_mut(&id){
                    if st.lethal_pending&&!st.dying{
                        st.lethal_pending=false;st.dying=true;st.death_ticks=resume_tick;st.recovery_ticks=0;
                        true
                    }else{false}
                }else{false}
            };
            if begin {
                let _=ent.add_tag(host,"ws_core_defeated");
                let _=save_collapse_checkpoint(host,ent,resume_tick);
            }
            let dying_state=lock(&STORMS).get(&id).map(|s|(s.dying,s.death_ticks,s.stage,s.bar_id.clone()));
            if let Some((true,ticks,old_stage,dying_bar_id))=dying_state{
                // Don't consume the sequence while the host has no loaded entity position.
                let (Some(level),Some(mut pos))=(level,pos)else{continue};
                if !pos.iter().all(|v|v.is_finite())||!level.is_loaded(host,pos.map(|v|v.floor() as i32)){continue}
                let next_ticks=ticks.saturating_add(1).min(logic::COLLAPSE_TICKS);
                let seq_stage=logic::collapse_stage(next_ticks);
                if begin || ticks==0 || ticks%20==0 {
                    lock(&BLOCK_JOBS).retain(|j|j.id!=id);
                    lock(&PENDING_CONSUMED).remove(&id);
                    release_clusters(host,id);
                }
                let _=ent.set_velocity(host,[0.0;3]);
                let ground=collapse_ground(host,level,pos);
                let y=logic::collapse_descent(pos[1],ground,next_ticks);
                if y<pos[1]&&ent.teleport_to(host,[pos[0],y,pos[2]],None){pos[1]=y;}
                let mut health_fraction=logic::collapse_health_fraction(next_ticks);
                // The carrier's real boss bar follows its actual health; preserve a
                // positive value until the normal final death event can award loot.
                if let Some(living)=host.living(ent){
                    if let (Some(hp),Some(max))=(living.health(host),living.max_health(host)){
                        if hp.is_finite()&&max.is_finite()&&hp>0.0&&max>0.0{
                            let target=(max*health_fraction).max(1.0).min(hp);
                            if target<hp{let _=living.set_health(host,target);}
                            health_fraction=(target/max).clamp(0.0,1.0);
                        }
                    }
                }
                {
                    let mut map=lock(&STORMS);
                    if let Some(st)=map.get_mut(&id){
                        st.death_ticks=next_ticks;st.stage=seq_stage;st.last_hp=health_fraction;
                        st.last_target_pos=None;st.head_rays=[None;3];st.beam_contacts.clear();st.head_ray_stage=255;st.target_id=None;st.head_roar=[0;3];st.head_bite=[0;3];st.eat_anim=0;st.evolve_anim=0;st.hurt=0;
                        st.shake=if old_stage!=seq_stage||next_ticks%40==1 {10}else{0};
                    }
                }
                if old_stage!=seq_stage{set_stage_tag(host,ent,old_stage,seq_stage);}
                if next_ticks%20==0||old_stage!=seq_stage{let _=save_collapse_checkpoint(host,ent,next_ticks);}
                if next_ticks==1||old_stage!=seq_stage{
                    play_block_sound(host,level,"wither_storm:block_cluster_shake",[pos[0],pos[1]+6.0,pos[2]],5.0,0.7);
                }
                if ticks<logic::COLLAPSE_TICKS&&next_ticks%8==0{
                    let snd=if next_ticks<240{"minecraft:entity.wither.hurt"}else{"minecraft:entity.lightning_bolt.thunder"};
                    play_sound(host,level,snd,[pos[0],pos[1]+6.0,pos[2]],5.0,0.45+next_ticks as f32*0.002);
                    send_particles(host,level,0,[pos[0],pos[1]+8.0,pos[2]],[6.0,8.0,6.0],0.6,28);
                    if seq_stage==16 {send_particles(host,level,2,[pos[0],pos[1]+4.0,pos[2]],[3.0,3.0,3.0],0.25,12);}
                }
                sync_state(host,id,seq_stage,0.0,0.0,level);
                if let Some(bar)=host.boss_bar(&dying_bar_id){let _=bar.set_value(host,(health_fraction*100.0).round() as i32);}
                if next_ticks>=logic::COLLAPSE_TICKS{
                    // Reaches existing living_death once; no independent loot-spawn path.
                    // The visit to a real village is captured only for this internal
                    // terminal collapse call, and consumed by the actual death post.
                    village_hero::prepare(host,ent,level,pos,ground,now);
                    if ent.hurt(host,"minecraft:out_of_world",100000.0,None,None)!=Some(true){
                        village_hero::cancel(id);
                    }
                }
                continue;
            }

            // Formidibomb temporarily disables the existing dismantled form.
            let recovery = { lock(&STORMS).get(&id).map(|st| st.recovery_ticks).unwrap_or(0) };
            if recovery > 0 {
                let near = if let (Some(lv), Some(mut ep)) = (level, pos) {
                    let cell = [ep[0].floor() as i32, ep[1].floor() as i32, ep[2].floor() as i32];
                    let ground = if lv.is_loaded(host, cell) {
                        column_top_solid(host, lv, cell[0], cell[1], cell[2], false)
                    } else { -64 };
                    let y = logic::dismantled_descent(ep[1], ground);
                    if y < ep[1] && ent.teleport_to(host, [ep[0], y, ep[2]], None) { ep[1] = y; }
                    // The player proximity shortcut requires the body to have reached solid ground.
                    ground > -64 && ep[1] <= ground as f64 + 2.25 &&
                        lv.online_players(host).unwrap_or_default().iter().any(|p| {
                            p.entity().position(host).map(|pp| logic::in_range(ep, pp, 24.0)).unwrap_or(false)
                        })
                } else { false };
                // Leave a short grace period even if someone is already nearby.
                let rem = logic::recovery_step(recovery, near);
                let old = {
                    let mut states = lock(&STORMS);
                    let Some(st) = states.get_mut(&id) else { continue };
                    st.recovery_ticks = rem;
                    if rem == 0 {
                        let old = st.stage;
                        st.stage = 14;
                        st.final_torn = false;
                        st.consumed = STAGE_REQ[14];
                        st.evolve_anim = 34;
                        Some((old, st.consumed))
                    } else { None }
                };
                // Dismantled form must not retain velocity from its pre-blast flight.
                let _ = ent.set_velocity(host, [0.0, 0.0, 0.0]);
                if rem % 100 == 0 { save_recovery_tag(host, ent, rem); }
                if let Some((old, consumed)) = old {
                    set_stage_tag(host, ent, old, 14);
                    save_consumed_tag(host, ent, consumed);
                    if let Some(lv) = level {
                        sync_state(host, id, 14, 0.0, 0.0, lv);
                        if let Some(p) = pos {
                            play_sound(host, lv, "wither_storm:wither_storm_splits", p, 6.0, 0.65);
                            send_particles(host, lv, 0, p, [4.0, 4.0, 4.0], 0.4, 40);
                        }
                    }
                } else if let Some(lv) = level { if rem % 2 == 0 { sync_state(host, id, 13, 0.0, 0.0, lv); } }
                continue;
            }

            // 计算主目标（最近玩家）相对风暴身体的偏航/俯仰角，随状态同步给客户端做头部追踪。
            let mut look_yaw = 0.0f32;
            let mut look_pitch = 0.0f32;
            let mut target_pt: Option<[f64; 3]> = None;
            let resummon_grace=grace_active(id);
            if !resummon_grace && let (Some(level), Some(pos)) = (level, pos) {
                if let Some(players) = level.online_players(host) {
                    let body_yaw = ent.rotation(host).map(|r| r[0]).unwrap_or(0.0);
                    let head_y = pos[1] + if stage_at(host, id) >= 9 { 38.0 } else { 6.0 };
                    let mut best = f64::MAX;
                    for p in players {
                        if p.is_creative(host).unwrap_or(true)||p.is_spectator(host).unwrap_or(true){continue}
                        if let Some(pp) = p.entity().position(host) {
                            let dx = pp[0] - pos[0];
                            let dz = pp[2] - pos[2];
                            let d2 = dx * dx + dz * dz;
                            if d2 < best {
                                best = d2;
                                let target_yaw = (-dx).atan2(dz).to_degrees();
                                look_yaw = ((target_yaw - body_yaw as f64 + 180.0).rem_euclid(360.0) - 180.0) as f32;
                                let dy = pp[1] + 1.2 - head_y;
                                look_pitch = dy.atan2(d2.sqrt().max(0.5)).to_degrees() as f32;
                                target_pt = Some([pp[0], pp[1] + 1.2, pp[2]]);
                            }
                        }
                    }
                }
            }

            let (stage, age, changed, bar_id, took_hit, roar_started, head_roar_ready, healed) = {
                let mut map = lock(&STORMS);
                let Some(st) = map.get_mut(&id) else { continue };
                st.age += 1;
                let changed = false;
                let took_hit = hp < st.last_hp - 0.25;
                if took_hit {
                    st.hurt = 8;
                } else {
                    st.hurt = st.hurt.saturating_sub(1);
                }
                st.last_hp = hp;
                st.look_yaw = look_yaw;
                st.look_pitch = look_pitch;
                st.last_target_pos = target_pt;
                // 原版咆哮节拍：阶段 ≥1 周期性张口咆哮（驱动 mouthAnim 0→2.0 再回落）。
                for i in 0..3 {
                    st.head_roar[i]=st.head_roar[i].saturating_sub(1);
                    st.head_bite[i]=st.head_bite[i].saturating_sub(1);
                    if i>=active_head_slots(st.stage){st.head_roar[i]=0;st.head_bite[i]=0;}
                }
                st.eat_anim = st.eat_anim.saturating_sub(1);
                st.evolve_anim = st.evolve_anim.saturating_sub(1);
                st.shake = st.shake.saturating_sub(1);
                st.next_roar = st.next_roar.saturating_sub(1);
                let mut roar_started = false;
                if st.stage >= 1 && st.head_roar[0] == 0 && st.next_roar == 0 {
                    st.head_roar[0] = 45;
                    let jitter = ((id as u64).wrapping_mul(31).wrapping_add(st.age.wrapping_mul(17)) % 140) as u16;
                    st.next_roar = 170 + jitter;
                    roar_started = true;
                }
                let mut head_roar_ready = [false; 3];
                let mut healed = [false;3];
                for i in 0..3 {
                    let old_injury=st.head_injury[i];
                    st.head_injury[i] = old_injury.saturating_sub(1);
                    if old_injury==1 {
                        st.head_hits[i]=0;
                        healed[i]=head_beam_active(st.stage,i,0,st.dying);
                        st.head_need[i]=if healed[i] {head_hit_requirement(STAGE_PHASE[st.stage.min(16) as usize],rnd64(st.age.wrapping_mul(31) ^ (id as u64)<<12 ^ i as u64))} else {0};
                    }
                    st.head_atk_cd[i] = st.head_atk_cd[i].saturating_sub(1);
                    let eligible=head_beam_active(st.stage,i,st.head_injury[i],st.dying);
                    let seed=(id as u64).wrapping_mul(53).wrapping_add(st.age.wrapping_mul(29)).wrapping_add(i as u64 * 11);
                    head_roar_ready[i]=server_config::advance_roar(server_config::current(),&mut st.head_roar_cd[i],eligible,seed);
                }
                (st.stage, st.age, changed, st.bar_id.clone(), took_hit, roar_started, head_roar_ready, healed)
            };

            if let (Some(level),Some(pos))=(level,pos) {
                let yaw=ent.rotation(host).map(|r|r[0] as f64).unwrap_or(0.0);
                if healed.iter().any(|v|*v) {
                    for (i,apex) in head_anchors(pos,yaw,stage).into_iter().enumerate(){
                        if healed[i] {play_sound(host,level,"wither_storm:wither_storm_tractor_beam_activate",apex,4.0,1.0);}
                    }
                }
            }
            // 原版 phase>3 且 witherStormInvulnerability=true：每 20 tick 治疗 10 点。
            if stage >= 9 && age % 20 == 0 {
                let is_dying = lock(&STORMS).get(&id).map(|s| s.dying).unwrap_or(false);
                if !is_dying {
                    if let Some(living) = host.living(ent) {
                        let cur = living.health(host).unwrap_or(0.0);
                        let mx = living.max_health(host).unwrap_or(BASE_HEALTH).max(1.0);
                        let _ = living.set_health(host, (cur + 10.0).min(mx));
                    }
                }
            }
            if roar_started {
                if let Some(level) = level {
                    if let Some(p) = pos {
                        play_sound(host, level, "wither_storm:wither_storm_roar", [p[0], p[1] + if stage >= 9 { 30.0 } else { 6.0 }, p[2]], 4.0, if stage >= 9 { 0.5 } else { 0.75 });
                    }
                }
            }

            if took_hit || healed.iter().any(|v|*v) {
                if let Some(level) = level {
                    sync_state(host, id, stage, look_yaw, look_pitch, level);
                }
            }
            // 腹腔核心受击：按血量播原版命令方块受击/开裂音效。
            if let (Some(level), true) = (level, age % 10 == 0) {
                let core_id = { lock(&STORMS).get(&id).and_then(|s| s.core_id) };
                if let Some(cid) = core_id {
                    if let Some(cent) = host.entity(cid) {
                        if let Some(k) = host.effect_key("minecraft:invisibility") {
                            if let Some(living) = host.living(cent) {
                                let _ = living.add_effect(host, &ActiveEffect::new(k, 300, 0, false, false, false));
                            }
                        }
                        let chp = host.living(cent).and_then(|l| l.health(host)).unwrap_or(0.0);
                        let cmax = host.living(cent).and_then(|l| l.max_health(host)).unwrap_or(1.0).max(1.0);
                        let prev = lock(&STORMS).get(&id).map(|s| s.core_hp).unwrap_or(-1.0);
                        if prev < 0.0 {
                            if let Some(st) = lock(&STORMS).get_mut(&id) { st.core_hp = chp; }
                        }
                        if chp < prev - 0.2 {
                            if let (Some(cp), Some(cl)) = (cent.position(host), cent.level(host)) {
                                let ratio = chp / cmax;
                                let snd = if ratio < 0.4 { "wither_storm:command_block_cracks" } else { "wither_storm:command_block_damage" };
                                play_block_sound(host, cl, snd, cp, 3.0, 1.0);
                                send_particles(host, cl, 1, [cp[0], cp[1] + 1.0, cp[2]], [0.8, 0.8, 0.8], 0.2, 10);
                            }
                            if let Some(st) = lock(&STORMS).get_mut(&id) { st.core_hp = chp; }
                        }
                    }
                }
            }
            // 腐化：风暴经过的地表逐格转为腐化方块（原版 tainting）。
            if age % 10 == 0 {
                if let (Some(level), Some(p)) = (level, pos) {
                    taint_around(host, level, p, stage, id);
                }
            }
            if let Some(bar) = host.boss_bar(&bar_id) {
                if changed {
                    let _ = bar.set_name(host, Text::literal(stage_title(stage)));
                }
                // 原版：bossbar 始终直接显示实体当前生命值 / 最大值；启动期靠每 10 tick 回血自然填充。
                let pct = ((hp / max_hp) * 100.0).round() as i32;
                let _ = bar.set_value(host, pct.clamp(0, 100));
            }

            if changed {
                if let Some(ent_ref) = host.entity(id) {
                    let old = if stage == 0 { 0 } else { stage - 1 };
                    set_stage_tag(host, ent_ref, old, stage);
                    if let Some(living) = host.living(ent_ref) {
                        let _ = living.set_attribute_base(host, "minecraft:max_health", max_health_for(stage) as f64);
                        let _ = living.set_attribute_base(host, "minecraft:armor", armor_for(stage));
                    }
                }
                if let Some(level) = level {
                    let snd = if stage >= 9 { "minecraft:entity.lightning_bolt.thunder" } else { "minecraft:entity.wither.shoot" };
                    if let Some(p) = pos { play_sound(host, level, snd, [p[0], p[1] + 8.0, p[2]], 6.0, 0.6); }
                    if let Some(bar) = host.boss_bar(&bar_id) { let _ = bar.set_name(host, Text::literal(stage_title(stage))); }
                }
            }

            let mut gained: u64 = 0;
            if let Some(level) = level {
                if age % 20 == 0 {
                    let cur_consumed = lock(&STORMS).get(&id).map(|s| s.consumed).unwrap_or(0);
                    let title = stage_title_progress(stage, cur_consumed);
                    if let Some(er) = host.entity(id) {
                        let _ = er.set_custom_name(host, Some(Text::literal(title.clone())));
                    }
                    if let Some(bar) = host.boss_bar(&bar_id) {
                        let _ = bar.set_name(host, Text::literal(title));
                    }
                }
                if changed || age % 2 == 0 {
                    sync_state(host, id, stage, look_yaw, look_pitch, level);
                    if let Some(players) = level.online_players(host) {
                        if let Some(bar) = host.boss_bar(&bar_id) {
                            for p in players {
                                let _ = bar.add_player(host, p);
                            }
                        }
                    }
                }
                if let Some(pos) = pos {
                    // 原版启动期：静止无敌，命令方块反复充能；50 秒结束时爆炸苏醒。
                    if stage == 0 && age <= STARTUP_TICKS {
                        if age % 10 == 1 {
                            if target_pt.is_some_and(|tp|logic::hypot2(tp[0]-pos[0],tp[2]-pos[2])<=logic::FLIGHT_TRACK_RANGE) {
                                flight_hold(host,level,ent,id,pos,pos);
                            } else { flight_release(host,id); }
                        }
                        // 原版 makeInvulnerable：血量从 1 开始，每 10 tick 治疗 (maxHealth-1)/startingInvulTicks*10。
                        if age % 10 == 0 {
                            if let Some(living) = host.living(ent) {
                                let cur = living.health(host).unwrap_or(1.0);
                                let step = (max_health_for(0) - 1.0) / STARTUP_TICKS as f32 * 10.0;
                                let _ = living.set_health(host, (cur + step).min(max_health_for(0)));
                            }
                        }
                        if age % 40 == 0 {
                            play_sound(host, level, "wither_storm:command_block_activates", [pos[0], pos[1] + 3.0, pos[2]], 5.0, 0.7);
                            send_particles(host, level, 0, [pos[0], pos[1] + 4.0, pos[2]], [2.0, 3.0, 2.0], 0.3, 24);
                        }
                        if age == STARTUP_TICKS {
                            // 原版：末 tick 以风暴为中心、半径 7.0、mobGriefing 交互等级 MOB 生成真实爆炸。
                            let eye_y = ent.position(host).map(|p| p[1]).unwrap_or(pos[1] + 3.0) + 3.0;
                            let _ = level.explode(
                                host,
                                Some(ent),
                                [pos[0], eye_y, pos[2]],
                                7.0,
                                false,
                                ExplosionInteraction::Mob,
                                ExplosionSettings::default(),
                            );
                            play_sound(host, level, "minecraft:entity.generic.explode", [pos[0], eye_y, pos[2]], 6.0, 0.6);
                            play_sound(host, level, "wither_storm:command_block_destruct", [pos[0], eye_y, pos[2]], 5.0, 0.7);
                            send_particles(host, level, 0, [pos[0], eye_y, pos[2]], [5.0, 5.0, 5.0], 0.8, 60);
                            for p in level.online_players(host).unwrap_or_default() {
                                let _ = p.action_bar(host, Text::literal("凋零风暴已经苏醒！"));
                            }
                        }
                    } else {
                    // 原版 phase7：consumed 达到 2,125,000 自动撕裂暴露腹腔；
                    // 或玩家背包持有命令方块工具，倒计时 tillShouldShowHole(默认6分钟)+0~4分钟随机后开洞。
                    // 只有在腹部洞口打开后才生成命令方块核心；本体在核心存活时完全无敌。
                    // Normal pursuit is always available. A distinct source-like
                    // chase temporarily accelerates it after major evolution or
                    // thirty minutes inside the eight-chunk stationary circle.
                    let phase_now = STAGE_PHASE[stage.min(16) as usize];
                    let big = phase_now > 3;
                    let body_yaw_deg = ent.rotation(host).map(|r| r[0] as f64).unwrap_or(0.0);
                    // Priority is for the main body's ultimate movement target only.
                    // Keep the ordinary nearest candidate for unrelated impact logic.
                    let carriers=lock(&AMULET_PLAYERS).clone();
                    let pursuit_players=level.online_players(host).unwrap_or_default();
                    let candidates=pursuit_players.iter().copied()
                        .filter(|p| !resummon_grace && !p.is_spectator(host).unwrap_or(true))
                        .filter_map(|p|{
                            let e=p.entity();
                            if e.level(host)!=Some(level)||e.is_alive(host)!=Some(true){return None}
                            Some(logic::FlightCandidate{id:e.id(),pos:e.position(host)?,amulet:carriers.contains(&p.uuid())})
                        });
                    let (chosen,ordinary)=logic::flight_targets(phase_now,resummon_grace,server_config::current().amulet_override,pos,candidates);
                    if stage>=15&&lock(&STORMS).get(&id).is_some_and(|s|!s.hole_open){ensure_storm_arena(host,ent);}
                    let hole_ready = if stage >= 15 && !lock(&STORMS).get(&id).map(|s| s.dying).unwrap_or(true) {
                        // Inventory is read only for the exact actual chosen ultimate
                        // target, and only while the timer has not already begun.
                        let hole_rules=server_config::current();
                        let needs_tool=hole_rules.should_show_hole&&age%10==0&&lock(&STORMS).get(&id).is_some_and(|s|!s.hole_open&&s.hole_need==0&&!s.final_torn&&stage<16);
                        let tool_present=needs_tool&&logic::ultimate_tool_present(chosen,|pid|{
                            pursuit_players.iter().find(|p|p.entity().id()==pid)
                                .is_some_and(|p|has_command_block_tool_in_inventory(host,std::slice::from_ref(p)))
                        });
                        let hole_minutes=hole_rules.till_should_show_hole;
                        let mut map = lock(&STORMS);
                        if let Some(st) = map.get_mut(&id) {
                            let seed=rnd64(st.age.wrapping_mul(13)^id as u64);
                            logic::bowels_hole_step(phase_now,st.final_torn||stage>=16,hole_rules.should_show_hole,tool_present,hole_minutes,seed,
                                &mut st.hole_open,&mut st.hole_timer,&mut st.hole_need);
                            st.hole_open
                        } else { false }
                    } else { false };
                    if stage>=15&&age%20==0 {
                        let saved={lock(&STORMS).get(&id).map(|s|(s.hole_open,s.hole_timer,s.hole_need))};
                        if let Some((open,elapsed,need))=saved{save_hole(host,ent,open,elapsed,need);}
                    }
                    let tracked_core={lock(&STORMS).get(&id).and_then(|s|s.core_id)};
                    let live_core=tracked_core.and_then(|cid|host.entity(cid)).map(|c|{
                        let owner=ent.uuid(host).map(logic::core_owner_tag);
                        c.tags(host).map(|t|t.iter().any(|v|v=="ws_core")&&owner.as_ref().map(|o|t.contains(o)).unwrap_or(false)).unwrap_or(false)
                    }).unwrap_or(false);
                    let need_core=stage>=15&&age%20==0&&!live_core&&lock(&STORMS).get(&id).map(|s|!s.dying&&!s.lethal_pending).unwrap_or(false);
                    if need_core&&tracked_core.is_some() {
                        if let Some(st)=lock(&STORMS).get_mut(&id){st.core_id=None;}
                        lock(&CORE_FIGHTS).remove(&id);lock(&CORE_SYM_MISSING).remove(&id);
                    }
                    if need_core {
                        let arena=storm_arena(host,ent);
                        let core_pos=arena_pos(CORE_BASE,arena);
                        if let Some(bl)=host.level(BOWELS_DIM).filter(|_|hole_ready){
                            if bl.online_players(host).unwrap_or_default().iter().any(|p|p.entity().position(host).is_some_and(|v|arena_at(v)==arena)){let layout=storm_arena_layout(host,ent);prepare_arena(host,bl,arena,layout);}
                        }
                        if let Some((cid,created)) = find_or_spawn_core(host, id, core_pos, hole_ready) {
                            if let Some(st) = lock(&STORMS).get_mut(&id) {
                                st.core_id = Some(cid);
                                if created{st.core_hp = 100.0;}
                            }
                            if created {
                            play_sound(host, level, "wither_storm:command_block_summon", [pos[0], pos[1] + 20.0, pos[2]], 6.0, 0.8);
                            send_particles(host, level, 0, [pos[0], pos[1] + 25.0, pos[2]], [6.0, 8.0, 6.0], 0.5, 60);
                            if let Some(players) = level.online_players(host) {
                                for p in players {
                                    let _ = p.action_bar(host, Text::literal("风暴腹腔已暴露！设法进入风暴内部，摧毁腹腔里的命令方块核心"));
                                }
                            }
                            }
                        }
                    }
                    let core_id = { lock(&STORMS).get(&id).and_then(|s| s.core_id) };
                if let Some(cid) = core_id {
                        tick_core_fight(host, id, cid);
                    }
                    let target_id_now=chosen.map(|p|p.id);
                    let mut motion_target=chosen.map(|p|p.pos);
                    let shot_target=ordinary.map(|p|p.pos);
                    let chase_target=chosen.and_then(|p|{
                        let uuid=host.entity(p.id)?.uuid(host)?;
                        let chunk=logic::chunk_for_position(p.pos)?;
                        Some((uuid,chunk,logic::hypot2(p.pos[0]-pos[0],p.pos[2]-pos[2])))
                    });
                    let boat_rules=server_config::current();
                    let observed_boat=if !resummon_grace&&phase_now>=4&&boat_rules.distractions_enabled&&boat_rules.boating_for_too_long_distractions&&chase_target.is_some(){
                        chosen.and_then(|p|host.entity(p.id)).and_then(|e|chase::observed_boat(host,e))
                    }else{None};
                    let (chasing,checkpoint)={
                        let mut m=lock(&STORMS);
                        let Some(st)=m.get_mut(&id) else{continue};
                        let transition=if resummon_grace{false}else{st.chase.step_with_rules(phase_now,chase_target,now,boat_rules)};
                        let boat_transition=st.chase.step_boating(phase_now,chase_target,observed_boat,now,boat_rules);
                        let checkpoint=transition||boat_transition||(!resummon_grace&&phase_now>=4&&chase_target.is_some()&&age%100==0);
                        (!resummon_grace&&chase_target.is_some()&&st.chase.active(),checkpoint.then_some(st.chase))
                    };
                    if let Some(saved)=checkpoint{chase::save(host,ent,saved);}
                    // Preserve the true ultimate target for chase bookkeeping
                    // and amulet priority. During distraction only the actual
                    // motion destination changes; no head locks or extra chunks.
                    let distraction={lock(&STORMS).get(&id).map(|s|s.chase).filter(|c|c.distracted())};
                    if let Some(c)=distraction{
                        motion_target=None;
                        if let Some(player)=chosen{
                            let goal=c.waypoint().or_else(||{
                                if checkpoint.is_none()&&age%100!=0{return None}
                                let w=chase::choose_waypoint(pos,player.pos,now^id as u64,|p|level.is_loaded(host,p))?;
                                let saved={let mut m=lock(&STORMS);let s=m.get_mut(&id)?;
                                    s.chase.set_waypoint(w).then_some(s.chase)};
                                if let Some(saved)=saved{chase::save(host,ent,saved);Some(w)}else{None}
                            });
                            if let Some([x,z])=goal{
                                let goal=[x as f64+0.5,pos[1],z as f64+0.5];
                                if level.is_loaded(host,goal.map(|v|v.floor()as i32)){motion_target=Some(goal);}
                            }
                        }
                    }
                    // 原版高度：由机身宽度*1.5 半径扫描最高地表（此处用中心±半径5点采样保持性能），
                    // yToStart=min(levelHeight-1, bbox.maxY)，phase<=3 悬停 +10 格，phase>3 悬停 +75 格。
                    let gx = pos[0].floor() as i32;
                    let gz = pos[2].floor() as i32;
                    let height_r = if big { 40i32 } else { 8i32 };
                    let highest = {
                        let cached = lock(&GROUND_CACHE).get(&id).copied()
                            .filter(|(at, _)| age >= *at && age - *at < 10).map(|(_, y)| y);
                        if let Some(y) = cached { y } else {
                            let y_start = (pos[1].floor() as i32 + 2).min(318);
                            let mut h = -65i32;
                            for (ox, oz) in [(0i32, 0i32), (height_r, 0), (-height_r, 0), (0, height_r), (0, -height_r)] {
                                let (x,z)=(gx+ox,gz+oz);
                                if !level.is_loaded(host,[x,y_start,z]){continue}
                                if let Some(hit)=level.clip(host,[x as f64+0.5,y_start as f64+1.0,z as f64+0.5],
                                    [x as f64+0.5,-64.0,z as f64+0.5],ClipBlock::Collider,ClipFluid::None){
                                    if !hit.miss&&!hit.world_border&&hit.block[1]>=-64{
                                        let mut y=hit.block[1];
                                        if big&&level.block(host,hit.block).is_some_and(|k|k.id(host).contains("leaves")){y-=1;}
                                        h=h.max(y);
                                    }
                                }
                            }
                            lock(&GROUND_CACHE).insert(id, (age, h));
                            h
                        }
                    };
                    // 原版默认 phase4+ 为 75 格，叠加地表后实际落在 140+ 高度，实机过高；
                    // 改为 early 20 / late 35，并允许下降修正（旧实现只会上升，召唤在高空会永远停在 100+）。
                    let hover = if big { 35.0 } else { 20.0 };
                    let ascend_speed = if big { 0.005 } else { 0.02 };
                    let target_y = if highest >= -64 { highest as f64 + 1.0 + hover } else { pos[1] };
                    let (mut nvx, mut nvy, mut nvz) = {
                        let map = lock(&STORMS);
                        match map.get(&id) {
                            Some(st) => (st.vx, st.vy, st.vz),
                            None => continue,
                        }
                    };
                    let delta = motion_target.map(|tp|[tp[0]-pos[0],tp[2]-pos[2]]);
                    [nvx,nvz] = logic::flight_horizontal_mode(stage, delta, [nvx,nvz], chasing);
                    let dy_goal = target_y - pos[1];
                    if dy_goal.abs() > 0.05 {
                        nvy = (dy_goal * ascend_speed).clamp(-0.22, 0.45);
                    } else {
                        nvy = 0.0;
                    }
                    let (mut nx, mut ny, mut nz) = (pos[0] + nvx, pos[1] + nvy, pos[2] + nvz);
                    let yaw_out = delta.and_then(|[dx,dz]| logic::flight_yaw(body_yaw_deg,dx,dz))
                        .map(|yaw|[yaw as f32,0.0]);
                    // One main-storm current/destination chunk ticket, not a large
                    // forced radius. Wait at an unloaded boundary rather than losing
                    // the resident entity; release when the player leaves its range.
                    if chosen.is_some() {
                        flight_hold(host,level,ent,id,pos,[nx,ny,nz]);
                    } else { flight_release(host,id); }
                    let next_cell = [nx.floor() as i32,ny.floor() as i32,nz.floor() as i32];
                    if logic::chunk_for_position(pos) != logic::chunk_for_position([nx,ny,nz])
                        && !level.is_loaded(host,next_cell) {
                        nx=pos[0]; nz=pos[2]; nvx=0.0; nvz=0.0;
                    }
                    let moved = (nx-pos[0]).abs()>1e-7 || (ny-pos[1]).abs()>1e-7 || (nz-pos[2]).abs()>1e-7;
                    // Teleport is the existing supported general-entity movement
                    // path; only accept the new position when the host succeeds.
                    if moved {
                        if !ent.teleport_to(host,[nx,ny,nz],yaw_out) {
                            nx=pos[0];ny=pos[1];nz=pos[2];nvx=0.0;nvy=0.0;nvz=0.0;
                        }
                    } else if let Some([yaw,pitch])=yaw_out {
                        let _=ent.set_rotation(host,yaw,pitch);
                    }
                    if let Some(st)=lock(&STORMS).get_mut(&id) {
                        st.vx=nvx;st.vy=nvy;st.vz=nvz;st.target_id=target_id_now;
                    }
                    // Refresh from the actual post-move head, not last tick's
                    // position. Scanning remains independent of attack target.
                    let pos=ent.position(host).unwrap_or([nx,ny,nz]);
                    let yaw=ent.rotation(host).map(|r|r[0]as f64).unwrap_or(body_yaw_deg);
                    refresh_head_rays(host,level,id,pos,yaw,stage,if healed.iter().any(|v|*v){age & !1}else{age});
                    // 原版头部远程攻击：
                    // phase<=1（stage 0-3）主头无牵引光束，每 40~60 tick 向目标发射普通凋灵头颅；
                    // phase>3（stage 9+）各头部锚点每 60 tick 齐射凋灵头颅。
                    if age > STARTUP_TICKS {
                        if phase_now <= 1 {
                            let cd = {
                                let mut m = lock(&STORMS);
                                match m.get_mut(&id) {
                                    Some(st) => { if st.shot_cd > 0 { st.shot_cd -= 1; } st.shot_cd }
                                    None => 0,
                                }
                            };
                            if cd == 0 {
                                let mut fired = false;
                                let cur_pos=[nx,ny,nz];
                                let yaw_cur=ent.rotation(host).map(|r|r[0] as f64).unwrap_or(body_yaw_deg);
                                if let Some(apex)=head_anchors(cur_pos,yaw_cur,stage).first().copied(){
                                    let dim=lock(&STORMS).get(&id).map(|s|s.dimension.clone()).unwrap_or_default();
                                    if let Some(aim)=storm_attack_target(host,level,id,phase_now,apex,64.){
                                        fired=spawn_normal_skull(host,level,&dim,id,apex,aim);
                                        if fired{if let Some(st)=lock(&STORMS).get_mut(&id){st.head_roar[0]=st.head_roar[0].max(12);}}
                                    }
                                }
                                let next_cd = if fired {
                                    let r = rnd64(age.wrapping_mul(131) ^ id as u64 ^ 0x51ed270b);
                                    (40 + (r % 21) as u16).max(40)
                                } else { 10 };
                                if let Some(st) = lock(&STORMS).get_mut(&id) { st.shot_cd = next_cd; }
                            }
                        }
                        if stage >= 9 && age % 1800 == 20 {
                            let dim=lock(&STORMS).get(&id).map(|s|s.dimension.clone()).unwrap_or_default();
                            let mut first=None;
                            for (slot,h) in head_rays(id,stage).into_iter().enumerate(){
                                let Some(h)=h else{continue};
                                let Some(aim)=storm_attack_target(host,level,id,phase_now,h.beam.origin,128.)else{continue};
                                if spawn_normal_skull(host,level,&dim,id,h.beam.origin,aim){
                                    first.get_or_insert(h.beam.origin);
                                    if let Some(st)=lock(&STORMS).get_mut(&id){st.head_roar[slot]=st.head_roar[slot].max(12);}
                                    send_particles(host,level,1,h.beam.origin,[0.6,0.6,0.6],0.15,8);
                                }
                            }
                            if let Some(p)=first{play_sound(host,level,"wither_storm:wither_storm_shoot",p,5.0,0.9);}
                        }
                    }
                    if stage == 0 && age < 100 && age % 20 == 0 {
                        play_sound(host, level, "wither_storm:command_block_activates", [pos[0], pos[1] + 3.0, pos[2]], 5.0, 0.7);
                        send_particles(host, level, 0, [pos[0], pos[1] + 4.0, pos[2]], [2.0, 3.0, 2.0], 0.3, 24);
                    }
                    if took_hit && age % 4 == 0 {
                        play_sound(host, level, "wither_storm:wither_storm_hurt", [pos[0], pos[1] + 6.0, pos[2]], 4.0, 0.8);
                        send_particles(host, level, 1, [pos[0], pos[1] + 6.0, pos[2]], [3.0, 4.0, 3.0], 0.15, 18);
                    }
                    // 近战反击：命中本体也能累计“击中光束头部”，让玩家有反制手段。
                    if took_hit && phase_now > 1 {
                        let yaw_hit = ent.rotation(host).map(|r| r[0] as f64).unwrap_or(body_yaw_deg);
                        let apex_hit = head_anchors(pos, yaw_hit, stage).into_iter().next().unwrap_or(pos);
                        let dim_hit = lock(&STORMS).get(&id).map(|s| s.dimension.clone()).unwrap_or_default();
                        let aim_hit = shot_target.unwrap_or([apex_hit[0] + 1.0, apex_hit[1] - 2.0, apex_hit[2]]);
                        injure_head_hit(host, level, &dim_hit, id, stage, 0, apex_hit, aim_hit);
                    }
                    // 原版各头独立咆哮节拍（200-400 tick）：激活光束的头朝最近玩家吐出火焰凋灵头颅。
                    if head_roar_ready.iter().any(|b| *b) {
                        let dim=lock(&STORMS).get(&id).map(|s|s.dimension.clone()).unwrap_or_default();
                        for (i,h) in head_rays(id,stage).into_iter().enumerate(){
                            let Some(h)=h else{continue};
                            if head_roar_ready[i]{
                                let Some(aim)=storm_attack_target(host,level,id,phase_now,h.beam.origin,128.)else{continue};
                                if spawn_flaming_skull(host,level,&dim,id,h.beam.origin,aim,false){
                                    if let Some(st)=lock(&STORMS).get_mut(&id){st.head_roar[i]=st.head_roar[i].max(25);}
                                }
                            }
                        }
                    }
                    tick_flaming_skulls(host, level, id, age);
                    // 原版方块簇来源（Hunchback / Default / Small）每 tick 独立调度，
                    // 到达风暴时按方块数量 1:1 计入 consumed；没有任何自定义倍率。
                    {
                        let cur_consumed = lock(&STORMS).get(&id).map(|s| s.consumed).unwrap_or(0);
                        let phase_now = STAGE_PHASE[stage.min(16) as usize];
                        let body_yaw_now = ent.rotation(host).map(|r| r[0] as f64).unwrap_or(0.0);
                        // 原版牵引光束沿视线吸方块：每个头独立节拍，phase2 起主头、phase4 起三头。
                        let injury_now = injuries_now_for(id, 0);
                        let mut inj = [injury_now, injuries_now_for(id, 1), injuries_now_for(id, 2)];
                        let dying_now = lock(&STORMS).get(&id).map(|s| s.dying).unwrap_or(false);
                        let _ = &mut inj;
                        let beam_taken = if stage >= 4 {
                            // 原版每个头每 tick 检查自己的 nextClusterPickup；冷却在函数内按头独立维护。
                            beam_pickup_original(host, level, id, pos, body_yaw_now, stage, age, inj, dying_now)
                        } else { 0 };
                        let _ = beam_taken; // 光束挖掉的方块已由返回的簇实体/延迟队列计入，不重复加
                        let (ready,mut intake) = tick_cluster_sources(host, level, pos, id, phase_now, cur_consumed, age);
                        intake.add(tick_block_jobs(host, level, id, age, phase_now));
                        // Actual removal drives animation; only solid non-vegetation mass
                        // advances the original consumption count, without double credit.
                        gained += ready + intake.growth + tick_clusters(host, level, pos, id, stage, body_yaw_now, age,1);
                        if intake.removed > 0 {
                            if let Some(st) = lock(&STORMS).get_mut(&id) { st.eat_anim = 26; }
                        }
                        // 移动端进化节奏：真实方块删除保持 1:1，吞噬进度按倍率折算。
                        gained = gained.saturating_mul(consume_scale(phase_now));
                    }
                    // 腹腔：阶段 ≥14 站进风暴体内会被卷进去，视线受阻、视线扭曲并持续掉血。
                    if stage >= 15 && age % 2 == 0 {
                        bowels_tick(host, level, pos, stage, id);
                    }
                    // 原版 phase>3 牵引光束会从地表/水体中抽水抽岩浆（每 5 tick 处理一次）。
                    if stage >= 9 && server_config::current().tractor_beams_remove_fluids {
                        if age % 40 == 0 && !lock(&FLUID_JOBS).contains_key(&id) {
                            let yaw = ent.rotation(host).map(|r| r[0] as f64).unwrap_or(0.0);
                            queue_fluid_from_look(host, level, id, pos, yaw, stage, age);
                        }
                        tick_fluid_job(host, level, id);
                    }
                    if age % 100 == 0 {
                        play_sound(host, level, "wither_storm:wither_storm_ambient", [pos[0], pos[1] + 10.0, pos[2]], 3.0, 0.55);
                        let h = if stage >= 9 { 34.0 } else { 9.0 };
                        send_particles(host, level, 0, [pos[0], pos[1] + h, pos[2]], [4.0, 4.0, 4.0], 0.1, if stage >= 9 { 24 } else { 8 });
                    }
                    // 原版实体吸取：tracked 物品/史莱姆按 0.5 朝吸收点拉；牵引光束内生物按 0.15~0.25 拉；
                    // 进入吸收盒后物品按堆叠数、生物按 1 计入 consumed。
                    if phase_now <= 3 || age % 6 == 0 {
                        gained += pull_entities_original(host, level, pos, ent, id, stage, age);
                    }else{tick_cached_mob_beam_pulls(host,level,ent,id,stage);}
                    }
                }
            }
            // 吞噬量与阶段推进：达到 STAGE_REQ[stage+1] 时进化一个视觉子阶段。
            if gained > 0 {
                let mut map = lock(&STORMS);
                if let Some(st) = map.get_mut(&id) {
                    st.consumed = st.consumed.saturating_add(gained);
                }
            }
            let mut evolve = false;
            let mut just_torn = false;
            let mut consumed_now = 0u64;
            let mut tagged_now = 0u64;
            {
                let mut map = lock(&STORMS);
                if let Some(st) = map.get_mut(&id) {
                    if st.stage == 12 { st.consumed = st.consumed.min(STAGE_REQ[13] - 1); }
                    if logic::can_evolve(st.stage, STAGE_COUNT, st.recovery_ticks) && st.consumed >= STAGE_REQ[(st.stage + 1) as usize] {
                        st.stage += 1;
                        st.evolve_anim = 34;
                        evolve = true;
                    }
                    if !st.final_torn && st.stage >= 15 && st.consumed >= FINAL_REQ {
                        st.final_torn = true;
                        just_torn = true;
                    }
                    consumed_now = st.consumed;
                    tagged_now = st.tagged_consumed;
                }
            }
            if just_torn {
                if let Some(level) = level {
                    if let Some(p) = pos {
                        play_sound(host, level, "wither_storm:wither_storm_splits", [p[0], p[1] + 20.0, p[2]], 8.0, 0.4);
                        play_sound(host, level, "wither_storm:wither_storm_death", [p[0], p[1] + 10.0, p[2]], 8.0, 0.5);
                        send_particles(host, level, 0, [p[0], p[1] + 25.0, p[2]], [12.0, 12.0, 12.0], 1.0, 120);
                    }
                    if let Some(players) = level.online_players(host) {
                        for p in players {
                            let _ = p.action_bar(host, Text::literal("凋零风暴已吞噬 2,125,000 单位 — 风暴内核完全暴露，它开始被撕碎"));
                        }
                    }
                }
            }
            if evolve {
                let new_stage = stage + 1;
                if let Some(ent_ref) = host.entity(id) {
                    set_stage_tag(host, ent_ref, stage, new_stage);
                    if let Some(living) = host.living(ent_ref) {
                        let _ = living.set_attribute_base(host, "minecraft:max_health", max_health_for(new_stage) as f64);
                        let _ = living.set_attribute_base(host, "minecraft:armor", armor_for(new_stage));
                    }
                    if save_consumed_tag(host, ent_ref, consumed_now) {
                        if let Some(st) = lock(&STORMS).get_mut(&id) { st.tagged_consumed = consumed_now; }
                    }
                }
                if let Some(level) = level {
                    let snd = if new_stage >= 9 { "wither_storm:wither_storm_evolves" } else { "wither_storm:wither_storm_thump" };
                    if let Some(p) = pos { play_sound(host, level, snd, [p[0], p[1] + 8.0, p[2]], 6.0, 0.6); }
                    // 进入完全体（阶段 14）时切入原版最终 BOSS 主题曲。
                    if new_stage == 14 {
                        if let Some(p) = pos { play_music(host, level, "wither_storm:wither_storm_final_boss_theme", [p[0], p[1] + 20.0, p[2]], 0.8, 1.0); }
                    }
                    // 每阶段推进播放一次血肉蠕动/震颤底噪，强化体量变化。
                    if let Some(p) = pos { play_block_sound(host, level, "wither_storm:block_cluster_shake", [p[0], p[1] + 2.0, p[2]], 3.0, 0.8); }
                }
                if let Some(bar) = host.boss_bar(&bar_id) {
                    let _ = bar.set_name(host, Text::literal(stage_title(new_stage)));
                }
                if let Some(level) = level {
                    sync_state(host, id, new_stage, look_yaw, look_pitch, level);
                }
            } else if consumed_now != tagged_now {
                // 每 5 秒持久化一次当前吞噬量
                if age % 100 == 0 {
                    if let Some(ent_ref) = host.entity(id) {
                        if save_consumed_tag(host, ent_ref, consumed_now) {
                            if let Some(st) = lock(&STORMS).get_mut(&id) { st.tagged_consumed = consumed_now; }
                        }
                    }
                }
            }
            // Count actual loaded active storm ticks, never wall-clock or
            // dismantled recovery. The tick with remaining=1 is protected.
            if resummon_grace{
                let rem={
                    let mut states=lock(&STORMS);
                    states.get_mut(&id).map(|st|{st.resummon_grace=logic::resummon_grace_step(st.resummon_grace);st.resummon_grace})
                };
                if let Some(n)=rem.filter(|n|n%100==0){save_resummon_grace_tag(host,ent,n);}
            }
        }
        if now % 20 == 0 { tick_bowels_players(host, now); }
        tick_symbionts(host, now);
        symbiont_reward::snapshot(host);
        ambience::sync(host,now);
    }
}

fn rot_y(v: [f64; 3], yaw_deg: f64) -> [f64; 3] {
    let a = -yaw_deg.to_radians();
    [v[0] * a.cos() + v[2] * a.sin(), v[1], -v[0] * a.sin() + v[2] * a.cos()]
}

/// 与 draw_tractor_beams 相同的原版头部锚点（世界坐标），主头在前。
fn head_anchors(pos: [f64; 3], body_yaw: f64, stage: u8) -> Vec<[f64; 3]> {
    let scale = head_model_scale(stage) as f64;
    // Renderer: Ry(180-yaw) * S(-2,-2,2) * T(0,-1.501,0)
    // * S(headScale) * T(PartPose / 16). Head root offset is in model pixels.
    let root = HEAD.parts[0].offset;
    (0..active_head_slots(stage)).map(|slot| {
        let d = head_model_pos(stage, slot);
        let local = [(d[0]+root[0]) as f64 /8.0*scale,
                     3.002-(d[1]+root[1]) as f64 /8.0*scale,
                     -(d[2]+root[2]) as f64 /8.0*scale];
        let r=rot_y(local,body_yaw);
        [pos[0]+r[0],pos[1]+r[1],pos[2]+r[2]]
    }).collect()
}

/// One authoritative aim per head. Every consumer reads the same truncated ray.
fn storm_targetable(host:&dyn ServerHost,e:EntityRef,storm_id:u32,phase:u8)->bool{
    if e.id()==storm_id{return false}
    let Some(kind)=e.kind(host).map(|k|k.id(host))else{return false};
    if logic::storm_ignores_mob(&kind,phase)||kind.starts_with("wither_storm:"){return false}
    if e.tags(host).is_none_or(|tags|tags.iter().any(|v|matches!(v.as_str(),"wither_storm"|"ws_core"|"ws_minion"|"ws_infected"|"ws_symbiont"|"ws_symbiont_add"|"ws_cluster"|FRAGMENT_MARK|BOMB_TAG))){return false}
    host.living(e).is_some_and(|l|l.health(host).is_some_and(|hp|hp.is_finite()&&hp>0.))
}
fn distraction_protection(id:u32)->chase::Protection{
    lock(&STORMS).get(&id).map_or(chase::Protection::None,|s|s.chase.protection())
}
fn storm_attack_target(host:&mut dyn ServerHost,level:LevelRef,id:u32,phase:u8,apex:[f64;3],range:f64)->Option<[f64;3]>{
    // Avoid player splash damage while the resummoned storm has its
    // source three-minute protection. Mob-only tractor beams still run.
    if grace_active(id)||distraction_protection(id).projectiles(){return None}
    let players=level.online_players(host).unwrap_or_default();
    let player_ids:std::collections::HashSet<_>=players.iter().map(|p|p.entity().id()).collect();
    let mut candidates:Vec<(u32,[f64;3],f64)>=Vec::new();
    let mut offer=|e:EntityRef,p:[f64;3]|{
        let d=logic::distance_sq(apex,p);
        if d.is_finite()&&d>1e-6&&d<=range*range{candidates.push((e.id(),p,d));}
    };
    for p in players{
        if p.is_creative(host).unwrap_or(true)||p.is_spectator(host).unwrap_or(true){continue}
        let e=p.entity();if !host.living(e).is_some_and(|l|l.health(host).is_some_and(|hp|hp.is_finite()&&hp>0.)){continue}
        if let Some(at)=e.position(host){offer(e,[at[0],at[1]+1.0,at[2]]);}
    }
    let lower=apex.map(|n|n-range);let upper=apex.map(|n|n+range);
    for e in level.entities_in(host,lower,upper).unwrap_or_default(){
        if player_ids.contains(&e.id())||!storm_targetable(host,e,id,phase){continue}
        if let Some(at)=e.position(host){offer(e,[at[0],at[1]+0.8,at[2]]);}
    }
    candidates.sort_unstable_by(|a,b|a.2.total_cmp(&b.2).then(a.0.cmp(&b.0)));
    candidates.into_iter().take(24).map(|(_,p,_)|p).find(|&p|level.clip(host,apex,p,ClipBlock::Collider,ClipFluid::None).is_some_and(|h|h.miss&&!h.world_border))
}
fn refresh_head_rays(host:&mut dyn ServerHost,level:LevelRef,id:u32,pos:[f64;3],yaw:f64,stage:u8,age:u64){
    let Some((old_stage,injury,dying,old))=lock(&STORMS).get(&id).map(|s|(s.head_ray_stage,s.head_injury,s.dying,s.head_rays)) else{return};
    let mask_changed=(0..3).any(|i|old[i].is_some()&&!head_beam_active(stage,i,injury[i],dying));
    if old_stage==stage && age%2!=0 && !mask_changed{return}
    let mut rays=[None;3];
    if !dying && STAGE_PHASE[stage.min(16) as usize]>1 {
        let anchors=head_anchors(pos,yaw,stage);
        let scale=head_model_scale(stage)as f64;
        let (len,_,_)=logic::tractor_visual_profile(scale,None);
        for (i,a) in anchors.into_iter().enumerate(){
            if !head_beam_active(stage,i,injury[i],dying){continue}
            let dir=logic::scan_head_direction(id,age,i);
            let target=std::array::from_fn(|j|a[j]+dir[j]*len);
            let Some(mut beam)=logic::Beam::toward(a,target,len) else{continue};
            let Some(hit)=level.clip(host,a,beam.endpoint(),ClipBlock::Collider,ClipFluid::None) else{continue};
            let clipped=hit.world_border||!hit.miss;
            if clipped {beam.truncate(hit.location);}
            if !beam.length.is_finite(){continue}
            let (hy,hp)=logic::head_angles(beam.dir,yaw);
            rays[i]=Some(HeadRay{target,beam,solid:(!hit.miss&&!hit.world_border).then_some(hit.block),cutoff:clipped.then_some(beam.length),yaw:hy,pitch:hp});
        }
    }
    if let Some(s)=lock(&STORMS).get_mut(&id){if s.head_ray_stage!=stage{s.beam_contacts.clear();}s.head_ray_stage=stage;s.head_rays=rays;}
}
fn head_rays(id:u32,stage:u8)->[Option<HeadRay>;3]{
    lock(&STORMS).get(&id).filter(|s|s.head_ray_stage==stage).map(|s|std::array::from_fn(|i|if head_beam_active(stage,i,s.head_injury[i],s.dying){s.head_rays[i]}else{None})).unwrap_or([None;3])
}

fn injuries_now_for(storm_id: u32, idx: usize) -> u16 {
    lock(&STORMS).get(&storm_id).map(|s| s.head_injury[idx]).unwrap_or(0)
}

/// 原版 healFromChomp：吞噬非玩家生物时，风暴回复其最大生命的一半。
// Count and heal only after one successful lethal native transaction. A corpse,
 // cancelled damage, or a surviving victim (e.g. another mod's protection) cannot
 // grow the storm repeatedly. Read the health and maximum before the call.
fn swallow_living(host:&mut dyn ServerHost,storm:EntityRef,e:EntityRef,living:Option<LivingRef>)->bool{
    let Some(l)=living else{return false};
    let Some(hp)=l.health(host) else{return false};
    if !hp.is_finite() || hp<=0.0{return false}
    let max=l.max_health(host).filter(|v|v.is_finite()&&*v>0.0);
    if e.hurt(host,"minecraft:out_of_world",100000.0,Some(storm),Some(storm))!=Some(true){return false}
    // A successful damage call alone is not proof of a dead victim
    // (totem, cancellation or missing/NaN readback). Only native death or
    // a finite nonpositive HP observation may grant the storm mass/heal.
    if e.is_alive(host)!=Some(false)&&!l.health(host).is_some_and(|v|v.is_finite()&&v<=0.){return false}
    if let (Some(vmax),Some(sl))=(max,host.living(storm)){
        if let (Some(cur),Some(smax))=(sl.health(host),sl.max_health(host)){
            if let Some(hp)=server_config::chomp_health(server_config::current(),cur,smax,vmax){
                let _=sl.set_health(host,hp);
            }
        }
    }
    true
}

fn head_mouth_masks(stage:u8,roar:[u16;3],bite:[u8;3])->(u8,u8){
    let (mut r,mut b)=(0,0);
    for i in 0..active_head_slots(stage){
        if roar[i]>0{r|=1<<i;}
        if bite[i]>0{b|=1<<i;}
    }
    (r,b)
}
fn active_head_slots(stage: u8) -> usize {
    let single = stage <= 8;
    let only_main = single || stage == 13;
    if only_main { 1 } else { 3 }
}

/// 原版 tractorBeamActive(index)：phase>1；phase2-3 仅主头；stage13 仅主头；头部受伤期间熄灭。
fn head_beam_active(stage: u8, idx: usize, injury: u16, dying: bool) -> bool {
    if dying || idx >= active_head_slots(stage) { return false; }
    if STAGE_PHASE[stage.min(16) as usize] <= 1 { return false; }
    injury == 0
}

/// 原版 FlamingWitherSkull / BlueFlamingWitherSkull 发射：沿目标方向 0.1*方向*速度修正
/// (默认 flamingSkullSpeedModifier=1.0)，这里以适合手感的 0.85 格/tick 直线飞行并记录尾焰。
fn storm_skull_nbt(owner: Option<u128>, apex: [f64; 3], target: [f64; 3], speed: f64, blue: bool, tracked: bool) -> Compound {
    let mut v = [target[0] - apex[0], target[1] - apex[1], target[2] - apex[2]];
    let len = (v[0]*v[0] + v[1]*v[1] + v[2]*v[2]).sqrt().max(0.001);
    v = [v[0]/len*speed, v[1]/len*speed, v[2]/len*speed];
    let mut nbt = Compound::new();
    nbt.insert("Motion".into(), Tag::List(vec![
        Tag::Double(v[0].to_bits()),
        Tag::Double(v[1].to_bits()),
        Tag::Double(v[2].to_bits()),
    ]));
    // 引擎 NBT 字段名是 `dangerous`（小写）与 `Owner`；缺 Owner 的头颅只造成 5 点无来源魔法伤害，
    // 带 Owner 才是原版 8 点 wither_skull 伤害与正确的爆炸归属。
    if blue { nbt.insert("dangerous".into(), Tag::Byte(1)); }
    nbt.insert("LeftOwner".into(), Tag::Byte(1));
    nbt.insert("HasBeenShot".into(), Tag::Byte(1));
    if let Some(u) = owner {
        let uu = [(u >> 96) as i32, (u >> 64) as i32, (u >> 32) as i32, u as i32];
        nbt.insert("Owner".into(), Tag::IntArray(uu.to_vec()));
    }
    if tracked { nbt.insert("Tags".into(), Tag::List(vec![Tag::String("ws_flaming_skull".into())])); }
    nbt
}

fn spawn_normal_skull(
    host: &mut dyn ServerHost,
    level: LevelRef,
    dim: &str,
    storm_id: u32,
    apex: [f64; 3],
    target: [f64; 3],
) -> bool {
    if grace_active(storm_id)||distraction_protection(storm_id).projectiles(){return false}
    let owner: Option<u128> = None; // API 暂未向 ServerHost 暴露实体 UUID 读取
    let nbt = storm_skull_nbt(owner, apex, target, 1.05, false, false);
    // 朝目标方向前移 2.2 格再生成，避免无 Owner 的头颅第一 tick 撞进风暴自身碰撞箱。
    let mut dir = [target[0]-apex[0], target[1]-apex[1], target[2]-apex[2]];
    let dl = (dir[0]*dir[0] + dir[1]*dir[1] + dir[2]*dir[2]).sqrt().max(0.001);
    dir = [dir[0]/dl, dir[1]/dl, dir[2]/dl];
    let spawn = [apex[0] + dir[0]*2.2, apex[1] + dir[1]*2.2, apex[2] + dir[2]*2.2];
    if host.summon(dim,"minecraft:wither_skull",spawn,nbt).is_none(){return false}
    play_sound(host, level, "wither_storm:wither_storm_shoot", apex, 4.0, 1.0);
    true
}

fn spawn_flaming_skull(
    host: &mut dyn ServerHost,
    level: LevelRef,
    dim: &str,
    storm_id: u32,
    apex: [f64; 3],
    target: [f64; 3],
    blue: bool,
) -> bool {
    if grace_active(storm_id)||distraction_protection(storm_id).projectiles(){return false}
    let owner: Option<u128> = None; // API 暂未向 ServerHost 暴露实体 UUID 读取
    let spd = server_config::flaming_skull_speed(server_config::current(),blue);
    let nbt = storm_skull_nbt(owner, apex, target, spd, blue, true);
    let mut dir = [target[0]-apex[0], target[1]-apex[1], target[2]-apex[2]];
    let dl = (dir[0]*dir[0] + dir[1]*dir[1] + dir[2]*dir[2]).sqrt().max(0.001);
    dir = [dir[0]/dl, dir[1]/dl, dir[2]/dl];
    let spawn = [apex[0] + dir[0]*2.2, apex[1] + dir[1]*2.2, apex[2] + dir[2]*2.2];
    if let Some(id) = host.summon(dim, "minecraft:wither_skull", spawn, nbt) {
        lock(&FLAMING_SKULLS).insert(id, (storm_id, blue, 0, spawn));
        play_sound(host, level, "wither_storm:wither_storm_shoot", apex, 4.0, if blue { 0.7 } else { 1.0 });
        true
    }else{false}
}

/// 原版 CheckForHeadHit + WitherStormHead.checkAndCountAttack：
/// 每个头需要 1-2 次（phase<=3）或 3-5 次（phase>3）命中，受伤 180/720 tick，期间光束熄灭，
/// 并立刻吐出一枚蓝色火焰凋灵头颅。
fn head_hit_requirement(phase:u8,seed:u64)->u8 {
    if phase>3 {3+(seed%3) as u8} else {1+(seed%2) as u8}
}
fn valid_head_requirement(phase:u8,need:u8)->bool {
    if phase>3 {(3..=5).contains(&need)} else {(1..=2).contains(&need)}
}
fn head_hit_flash(cd:u16)->u8 {cd.saturating_sub(4).min(8) as u8}
fn can_attack_head(enabled:bool,stage:u8,head_idx:usize)->bool{
    enabled&&STAGE_PHASE[stage.min(16) as usize]>1&&head_idx<active_head_slots(stage)
}
fn injure_head_hit(
    host: &mut dyn ServerHost,
    level: LevelRef,
    dim: &str,
    storm_id: u32,
    stage: u8,
    head_idx: usize,
    apex: [f64; 3],
    target: [f64; 3],
) {
    let phase = STAGE_PHASE[stage.min(16) as usize];
    // 牵引光束已激活的阶段（phase>1，即 stage>=4）都可以用箭/三叉戟/雪球等击中头部使其受伤熄火，
    // 给前期被烈焰头颅压制的玩家提供反制手段。
    if !can_attack_head(server_config::current().can_attack_heads,stage,head_idx) { return; }
    let mut injured_now = false;
    let (look_yaw,look_pitch) = {
        let mut map = lock(&STORMS);
        let Some(st) = map.get_mut(&storm_id) else { return };
        if st.head_injury[head_idx] > 0 || st.head_atk_cd[head_idx] > 0 || st.dying { return; }
        if !valid_head_requirement(phase,st.head_need[head_idx]) {
            let r = rnd64(st.age ^ (storm_id as u64) << 8 ^ head_idx as u64);
            st.head_need[head_idx] = head_hit_requirement(phase,r);
            st.head_hits[head_idx]=0;
        }
        st.head_hits[head_idx] = st.head_hits[head_idx].saturating_add(1);
        st.head_atk_cd[head_idx] = 12;
        st.head_roar[head_idx] = st.head_roar[head_idx].max(20);
        if st.head_hits[head_idx] >= st.head_need[head_idx] {
            st.head_hits[head_idx] = 0;
            // Reroll on recovery, using current phase.
            st.head_need[head_idx] = 0;
            st.head_injury[head_idx] = if phase > 3 { 720 } else { 180 };
            st.shake = 10;
            st.head_roar[head_idx] = st.head_roar[head_idx].max(40);
            injured_now = true;
        }
        (st.look_yaw,st.look_pitch)
    };
    sync_state(host,storm_id,stage,look_yaw,look_pitch,level);
    if injured_now {
        let _=spawn_flaming_skull(host, level, dim, storm_id, apex, target, true);
        play_sound(host, level, "wither_storm:wither_storm_hurt", apex, 4.0, 0.8);
        send_particles(host, level, 0, apex, [1.2, 1.2, 1.2], 0.3, 24);
    } else {
        play_sound(host, level, "wither_storm:wither_storm_shoot", apex, 2.0, 1.2);
    }
}

/// 火焰头颅每 tick 的尾焰与落地反馈；实体消失说明已爆炸或命中，触发镜头震动与冲击音效。
fn tick_flaming_skulls(host: &mut dyn ServerHost, level: LevelRef, storm_id: u32, age: u64) {
    let entries: Vec<(u32, bool, u32, [f64; 3])> = lock(&FLAMING_SKULLS).iter()
        .filter(|(_, (sid, _, _, _))| *sid == storm_id)
        .map(|(eid, (_, blue, life, last))| (*eid, *blue, *life, *last)).collect();
    for (eid, blue, life, last) in entries {
        if let Some(e) = host.entity(eid) {
            if let Some(p) = e.position(host) {
                if life % 2 == 0 {
                    send_particles(host, level, if blue { 1 } else { 0 }, p, [0.18, 0.18, 0.18], 0.02, 3);
                }
                lock(&FLAMING_SKULLS).insert(eid, (storm_id, blue, life + 1, p));
                if life > 240 {
                    let _ = e.discard(host);
                    lock(&FLAMING_SKULLS).remove(&eid);
                }
            }
        } else {
            lock(&FLAMING_SKULLS).remove(&eid);
            if age > 0 {
                play_sound(host, level, "wither_storm:flaming_skull_impact", last, 5.0, if blue { 0.8 } else { 1.0 });
                send_particles(host, level, 2, last, [2.0, 2.0, 2.0], 0.5, if blue { 30 } else { 16 });
                if let Some(st) = lock(&STORMS).get_mut(&storm_id) { st.shake = 8; }
            }
        }
    }
}

fn point_segment_distance(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> (f64, f64) {
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let len2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
    if len2 < 1e-9 { return (((p[0]-a[0]).powi(2)+(p[1]-a[1]).powi(2)+(p[2]-a[2]).powi(2)).sqrt(), 0.0); }
    let t = (((p[0]-a[0])*ab[0] + (p[1]-a[1])*ab[1] + (p[2]-a[2])*ab[2]) / len2).clamp(0.0, 1.0);
    let q = [a[0] + ab[0]*t, a[1] + ab[1]*t, a[2] + ab[2]*t];
    (((p[0]-q[0]).powi(2)+(p[1]-q[1]).powi(2)+(p[2]-q[2]).powi(2)).sqrt(), t * len2.sqrt())
}

/// 按原版 WitherStormEntity 的实体吸取逻辑实现（不扩大范围、不额外加分）：
/// 1. 物品/史莱姆：在 consumptionRadius+50 (+100 phase>=6) 内被 tracked，0.5 格/tick 拉向吸收点，
///    进入吸收盒后物品按堆叠数量、史莱姆按 1 计入 consumed；
/// 2. 牵引光束：3 个头各一条 90 格光束（phase<=1 未激活；phase2-3 仅主头；stage13 仅主头），
///    光束锥宽容差 = 4.0 * ((距头距离+30) * 0.014)，与原版 TractorBeamHelper 一致；
///    生物被拉速度 0.15~0.25（玩家 0.2），距离 clamp(0.1, 1.0)；
/// 3. 光束内距头 <20 的非玩家生物转为 tracked，以 0.5 拉向吸收点，进入吸收盒 +1 并吞噬。
fn pull_entities_original(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [f64; 3],
    storm: EntityRef,
    id: u32,
    stage: u8,
    age: u64,
) -> u64 {
    let now=*lock(&TICK_COUNTER);
    let phase = STAGE_PHASE[stage.min(16) as usize];
    let giant = stage >= 9;
    let center_y = pos[1] + if giant { 34.0 } else { 6.0 };
    let absorption = [pos[0], center_y, pos[2]];
    let (width, half_h) = if stage >= 13 { (15.0f64, 44.0f64) } else if giant { (10.0, 40.0) } else { (4.0, 7.0) };
    let absorb_r = width * 1.15;
    let consumed = lock(&STORMS).get(&id).map(|s| s.consumed).unwrap_or(0);
    let consumption_radius = if phase > 3 { 80.0 } else { (12.0 + (consumed as f64 * 0.00445).round()).min(48.0) };
    // 原版：consumptionRadius 内才加入 tracked；searchBox 额外 +50（phase>=6 再 +100）只用于垃圾清理。
    let track_dist = consumption_radius;
    // 性能：原版 searchBox 半径 230/高度 255 在 wasm 侧会一次返回数百实体并逐个体 host 查询；
    // 实际吞噬/牵引只需要吸收半径(80) + 头部附近，收缩到 96×110 足够且实体量下降一个数量级。
    let search_r = if phase > 3 { 80.0 } else { 60.0 };
    let search_y = if phase > 3 { 88.0 } else { 80.0 };

    let mut gained=0u64;
    let mut contacts=Vec::new();let mut mob_budget=64;
    let players = level.online_players(host).unwrap_or_default();
    let player_ids: Vec<u32> = players.iter().map(|p| p.entity().id()).collect();
    let player_pts: Vec<(u32, [f64; 3])> = players.iter()
        .filter(|p| !p.is_creative(host).unwrap_or(true) && !p.is_spectator(host).unwrap_or(true))
        .filter_map(|p| p.entity().position(host).map(|pp| (p.entity().id(), pp))).collect();
    // 性能：先做一次 AABB 实体查询，后面的掉落物、生物、投射物与头部命中检查全部复用这份列表。
    // 旧实现每 tick 调两次 level.item_entities（每次内部都全维度 all_entities）再调一次 all_entities。
    let beam_geoms:Vec<_>=head_rays(id,stage).into_iter().enumerate().filter_map(|(i,h)|h.map(|h|(i,h.beam))).collect();
    let beam_scale=head_model_scale(stage)as f64;
    let lo=[pos[0]-search_r,(pos[1]-search_y-60.).max(-64.),pos[2]-search_r];
    let hi=[pos[0]+search_r,(pos[1]+search_y+60.).min(320.),pos[2]+search_r];
    let mut ents=level.entities_in(host,lo,hi).unwrap_or_default();
    let mut seen:std::collections::HashSet<_>=ents.iter().map(|e|e.id()).collect();
    let margin=logic::tractor_query_margin(beam_scale);
    for (_,beam) in &beam_geoms{
        let end=beam.endpoint();
        let lower=std::array::from_fn(|i|beam.origin[i].min(end[i])-margin);
        let upper=std::array::from_fn(|i|beam.origin[i].max(end[i])+margin);
        if (0..3).all(|i|lower[i]>=lo[i]&&upper[i]<=hi[i]){continue}
        for e in level.entities_in(host,lower,upper).unwrap_or_default(){
            if !seen.contains(&e.id())&&e.position(host).is_some_and(|p|logic::tractor_contains(*beam,[p[0],p[1]+0.5,p[2]],beam_scale)){
                seen.insert(e.id());ents.push(e);
            }
        }
    }
    let mut item_counts: HashMap<u32, u32> = HashMap::new();
    let mut item_ids: HashMap<u32, String> = HashMap::new();
    for e in &ents {
        if let Some(ie) = host.item_entity(*e) {
            if let Some(st) = ie.stack(host) {
                item_counts.insert(e.id(), st.count());
                item_ids.insert(e.id(), st.item().id(host).to_string());
            }
        }
    }

    let body_yaw=storm.rotation(host).map(|r|r[0] as f64).unwrap_or(0.0);
    let all_anchors=if phase>1{head_anchors(pos,body_yaw,stage)}else{Vec::new()};
    let (injuries,dying_now)=lock(&STORMS).get(&id).map(|s|(s.head_injury,s.dying)).unwrap_or(([0;3],false));
    let inside_beam = |ep: [f64; 3]| -> Option<(usize,[f64;3],f64)> {
        beam_geoms.iter().filter(|(_,b)| logic::tractor_contains(*b,ep,beam_scale))
            .map(|(i,b)|(*i,b.origin,logic::distance_sq(b.origin,ep).sqrt()))
            .min_by(|a,b|a.2.total_cmp(&b.2))
    };
    let in_absorb = |ep: [f64; 3]| -> bool {
        let dx = ep[0] - absorption[0];
        let dz = ep[2] - absorption[2];
        dx * dx + dz * dz <= absorb_r * absorb_r && (ep[1] - absorption[1]).abs() <= half_h
    };

    // 玩家：原版通过牵引光束/头部目标以 0.2 拉向头部；进入头 BB（x±2, y-4..+2, z±2）
    // 会被咬合造成原版 AttackDamage=3.5 伤害，而不是被吸收盒吞噬。
    let protection=distraction_protection(id);
    if !grace_active(id)&&!beam_geoms.is_empty() {
        for p in &players {
            let pe = p.entity();
            if protection.player(p.uuid()){continue}
            if !logic::beam_player_eligible(p.is_creative(host),p.is_spectator(host),pe.is_alive(host)){continue}
            let Some(pp) = pe.position(host) else { continue };
            let pid = pe.id();
            if let Some((_,a, _)) = inside_beam([pp[0],pp[1]+0.9,pp[2]]).filter(|(_,a,_)|level.clip(host,*a,[pp[0],pp[1]+0.9,pp[2]],ClipBlock::Collider,ClipFluid::None).is_some_and(|h|h.miss&&!h.world_border)) {
                let v = logic::pull_velocity([pp[0],pp[1]+0.9,pp[2]],a,0.2);
                if p.set_velocity(host,v){tractor_sickness::pulled(host,*p,now);}
            }
            let mut chomped = None;
            for (slot,beam) in &beam_geoms {
                let a=beam.origin;
                if (pp[0] - a[0]).abs() <= 2.3 && (pp[2] - a[2]).abs() <= 2.3
                    && pp[1] + 1.8 >= a[1] - 4.0 && pp[1] <= a[1] + 2.0
                {
                    if pe.hurt(host, "minecraft:mob_attack", 3.5, Some(storm), Some(storm))==Some(true){chomped=Some(*slot);}
                    break;
                }
            }
            if let Some(slot)=chomped {
                if let Some(st) = lock(&STORMS).get_mut(&id) { st.head_bite[slot] = 10; }
                if (age as u32 + pid) % 6 == 0 {
                    play_sound(host, level, "wither_storm:wither_storm_bite", pp, 2.0, 0.9);
                }
            }
        }
    }
    // 原版 CheckForHeadHit：箭/三叉戟/雪球/蛋/末影珍珠命中激活光束的头部时计数受伤；
    // 满次数后头部进入 180/720 tick 受伤状态并吐出蓝色火焰凋灵头颅。
    // The original option disables the contact scan, not projectile flight.
    // Never discard an otherwise untouched arrow simply because head attacks
    // are disabled. Native ordinary body damage (early phases) is unchanged.
    let mut proj_hits: Vec<(usize, u32, [f64; 3])> = Vec::new();
    let attack_heads=server_config::current().can_attack_heads;
    for other in if attack_heads {ents.as_slice()} else {&[]} {
        let Some(kind) = other.kind(host) else { continue };
        let kid = kind.id(host);
        let short = kid.strip_prefix("minecraft:").unwrap_or(&kid);
        if !matches!(short, "arrow" | "spectral_arrow" | "trident" | "snowball" | "egg" | "ender_pearl" | "experience_bottle") { continue; }
        let Some(pp) = other.position(host) else { continue };
        if STAGE_PHASE[stage.min(16) as usize] <= 1 { continue; }
        for (hi, a) in all_anchors.iter().enumerate() {
            if !head_beam_active(stage, hi, injuries[hi], dying_now) { continue; }
            if (pp[0]-a[0]).abs() <= 2.4 && (pp[1]-a[1]).abs() <= 2.8 && (pp[2]-a[2]).abs() <= 2.4 {
                if proj_hits.iter().any(|(x, _, _)| *x == hi) { continue; }
                let mut target = [a[0], a[1], a[2] + 6.0];
                let mut best_d = 64.0f64;
                for (_, tp) in &player_pts {
                    let d2 = (tp[0]-a[0]).powi(2)+(tp[1]-a[1]).powi(2)+(tp[2]-a[2]).powi(2);
                    if d2 < best_d { best_d = d2; target = [tp[0], tp[1]+1.0, tp[2]]; }
                }
                proj_hits.push((hi, other.id(), pp));
                let dim = lock(&STORMS).get(&id).map(|s| s.dimension.clone()).unwrap_or_default();
                injure_head_hit(host, level, &dim, id, stage, hi, *a, target);
                let _ = other.discard(host);
                break;
            }
        }
    }
    // Rotate the existing broad result so heavily populated chunks do
    // not permanently monopolize the capped live-mob contacts.
    if !ents.is_empty(){let count=ents.len();ents.rotate_left((age as usize/6)%count);}
    for other in ents {
        let oid = other.id();
        if oid == id || player_ids.contains(&oid) { continue; }
        let Some(op) = other.position(host) else { continue };
        let dx = op[0] - pos[0];
        let dy = op[1] - pos[1];
        let dz = op[2] - pos[2];
        if (dx*dx+dz*dz>search_r*search_r||dy.abs()>search_y+60.)&&inside_beam([op[0],op[1]+0.5,op[2]]).is_none(){continue}
        let Some(kind)=other.kind(host).map(|k|k.id(host)) else{continue};
        // Falling entities have their own default-off conversion route.
        // Only a visible currently-scanned beam may absorb an existing block;
        // the broad search radius alone never deletes one.
        if kind=="minecraft:falling_block" {
            if server_config::falling_cluster_enabled(server_config::current()) {
                let ep=[op[0],op[1]+0.5,op[2]];
                if let Some((slot,a,_))=inside_beam(ep) {
                    if level.clip(host,a,ep,ClipBlock::Collider,ClipFluid::None).is_some_and(|h|h.miss&&!h.world_border)
                        && falling_cluster::convert(host,level,storm,other,op,slot as i8,now) {
                        // Main-storm terrain mass is accounted once at the
                        // committed removal; carrier count remains zero.
                        gained=gained.saturating_add(1);
                    }
                }
            }
            continue
        }
        if kind=="minecraft:block_display"||logic::storm_ignores_mob(&kind,phase){continue;}
        if other.tags(host).map(|t| t.iter().any(|x| x == "wither_storm" || x == FRAGMENT_MARK || x == "ws_core" || x == "ws_minion" || x == "ws_infected" || x == "ws_flaming_skull" || x == "ws_cluster")).unwrap_or(false) { continue; }
        let living = host.living(other);
        let name = other.name(host).unwrap_or_default();
        let is_item = item_counts.contains_key(&oid);
        let item_id = item_ids.get(&oid).map(|s| s.as_str()).unwrap_or("");
        let short = item_id.strip_prefix("minecraft:").unwrap_or(item_id);
        // 原版 ABSORBABLE 排除 TNT；PICKABLE 道具过滤：垃圾在附近无玩家时删除；不可食物品仅在近距离才拉。
        if name.to_lowercase().contains("tnt") || item_id.ends_with(":tnt") { continue; }
        let junk = matches!(short, "kelp" | "stick" | "bamboo" | "cocoa_beans" | "wheat_seeds"
            | "ink_sac" | "dirt" | "moss_carpet" | "egg" | "sapling" | "oak_sapling" | "spruce_sapling"
            | "birch_sapling" | "jungle_sapling" | "acacia_sapling" | "dark_oak_sapling"
            | "cherry_sapling" | "cod" | "salmon" | "pufferfish" | "tropical_fish"
            | "dandelion" | "poppy" | "blue_orchid" | "allium" | "azure_bluet" | "red_tulip"
            | "orange_tulip" | "white_tulip" | "pink_tulip" | "oxeye_daisy" | "cornflower"
            | "lily_of_the_valley" | "wither_rose" | "sunflower" | "lilac" | "rose_bush" | "peony");
        if is_item && phase > 3 && junk {
            let near_player = player_pts.iter().any(|(_, pp)| {
                (pp[0]-op[0]).powi(2) + (pp[1]-op[1]).powi(2) + (pp[2]-op[2]).powi(2) <= 8.0 * 8.0
            });
            if !near_player {
                let _ = other.hurt(host, "minecraft:out_of_world", 100000.0, Some(storm), Some(storm));
                continue;
            }
        }
        let unappetizing = matches!(short, "wither_rose" | "wither_skeleton_skull" | "ender_pearl"
            | "ender_eye" | "withered_flesh" | "withered_bone" | "super_tnt" | "formidibomb"
            | "golden_apple_stew" | "withered_nether_star") || item_id.contains("command_block_");
        if is_item && unappetizing {
            let lim = if phase > 3 { 35.0 } else { 2.0 };
            let d = ((op[0]-pos[0]).powi(2)+(op[1]-pos[1]).powi(2)+(op[2]-pos[2]).powi(2)).sqrt();
            if d >= lim { continue; }
        }
        let is_slime= living.is_some() && matches!(kind.as_str(),"minecraft:slime"|"minecraft:magma_cube")
            && logic::tracked_small_slime(&kind,other.dimensions(host));
        let ep3 = [op[0], op[1] + 0.5, op[2]];

        // 1. tracked 物品/史莱姆：consumptionRadius+50(+100) 内，以 0.5 拉向吸收点。
        if is_item || is_slime {
            let d2 = (op[0]-pos[0]).powi(2) + (op[2]-pos[2]).powi(2);
            if d2 <= track_dist * track_dist && (op[1] - center_y).abs() <= track_dist + 60.0 {
                if in_absorb(ep3) {
                    let count = if is_item { item_counts.get(&oid).copied().unwrap_or(1) as u64 } else { 1 };
                    let swallowed=if is_item {other.discard(host)} else {swallow_living(host,storm,other,living)};
                    if !swallowed{continue}
                    gained += count;
                    if let Some(st) = lock(&STORMS).get_mut(&id) { st.eat_anim=10; if stage<9 {st.head_bite[0]=10;} }
                    if (age as u32 + oid) % 8 == 0 {
                        play_sound(host, level, "wither_storm:wither_storm_bite", op, 2.0, 0.9);
                        send_particles(host, level, 0, op, [0.5, 0.5, 0.5], 0.25, 10);
                    }
                    continue;
                }
                // Only passive tracked item/small-slime absorption spirals.
                // Do not teleport a distant candidate straight into the body.
                let _=other.set_velocity(host,logic::tracked_absorption_velocity(ep3,absorption,0.5));
                continue;
            }
            // 掉落物/史莱姆不在 tracked 范围时，仍可能落在牵引光束里被拉。
        }

        // Player and ordinary-mob eligibility are independent. Scanned
        // rays never chase a target; any live eligible mob inside a visible
        // ray is pulled toward its center (original CWSM 3.3).
        if living.is_some(){
            if protection.mobs()||mob_budget==0||!mob_beam_eligible(host,other,id,phase){continue}
            let Some((slot,beam))=visible_mob_beam(host,level,&beam_geoms,ep3,beam_scale)else{continue};
            mob_budget-=1;
            let head_dist=logic::distance_sq(beam.origin,ep3).sqrt();
            if head_dist<20.&&(in_absorb(ep3)||head_dist<4.5){
                if swallow_living(host,storm,other,living){
                    gained+=1;
                    if let Some(st)=lock(&STORMS).get_mut(&id){st.head_bite[slot]=10;st.eat_anim=10;}
                    if (age as u32+oid)%8==0{play_sound(host,level,"wither_storm:wither_storm_bite",op,2.2,0.9);send_particles(host,level,0,op,[0.5;3],0.25,12);}
                }
                continue
            }
            if pull_live_mob(host,level,other,ep3,beam,absorption,now){
                if let Some(uuid)=other.uuid(host){contacts.push((other,uuid));}
            }
            continue
        }
        let Some((_,anchor,_))=inside_beam(ep3) else{continue};
        if !level.clip(host,anchor,ep3,ClipBlock::Collider,ClipFluid::None).is_some_and(|h|h.miss&&!h.world_border){continue}
        let pullable_nonliving = name.contains("船") || name.to_lowercase().contains("boat")
            || name.contains("矿车") || name.to_lowercase().contains("minecart");
        if !pullable_nonliving {continue}
        let d=[anchor[0]-op[0],anchor[1]-op[1]-0.5,anchor[2]-op[2]];
        let dl=(d[0]*d[0]+d[1]*d[1]+d[2]*d[2]).sqrt().max(0.001);
        let sp=0.4*dl.clamp(0.1,1.0);
        let _=other.set_velocity(host,[d[0]/dl*sp,d[1]/dl*sp,d[2]/dl*sp]);
    }
    if let Some(st)=lock(&STORMS).get_mut(&id){st.beam_contacts=contacts;}
    gained
}

// Excludes all players here, including unknown/spectator/creative modes;
// those are checked only by the PlayerRef loop.
fn mob_beam_eligible(host:&dyn ServerHost,e:EntityRef,storm_id:u32,phase:u8)->bool{
 e.kind(host).is_some_and(|k|k.id(host)!="minecraft:player")&&e.is_alive(host)==Some(true)&&storm_targetable(host,e,storm_id,phase)
}
fn visible_mob_beam(host:&dyn ServerHost,l:LevelRef,beams:&[(usize,logic::Beam)],p:[f64;3],scale:f64)->Option<(usize,logic::Beam)>{
 beams.iter().copied().filter(|(_,b)|logic::tractor_contains(*b,p,scale)&&
  l.clip(host,b.origin,p,ClipBlock::Collider,ClipFluid::None).is_some_and(|h|h.miss&&!h.world_border))
 .min_by(|(_,a),(_,b)|logic::distance_sq(a.origin,p).total_cmp(&logic::distance_sq(b.origin,p)))
}
fn pull_live_mob(host:&mut dyn ServerHost,l:LevelRef,e:EntityRef,p:[f64;3],beam:logic::Beam,absorb:[f64;3],now:u64)->bool{
 let near=logic::distance_sq(p,beam.origin)<400.;
 let v=if near{
  let target=if l.clip(host,p,absorb,ClipBlock::Collider,ClipFluid::None).is_some_and(|h|h.miss&&!h.world_border){absorb}else{beam.origin};
  logic::pull_velocity(p,target,0.5)
 }else{logic::mob_beam_center_velocity(beam,p,0.15+rnd01(e.id() as u64)*0.1)};
 if v==[0.;3]||!v.iter().all(|n|n.is_finite())||!e.set_velocity(host,v){return false}
 tractor_sickness::pulled_mob(host,e,now);true
}
// Bound late-stage broad scans to the normal six-tick cadence. Current
// ray geometry, dimension, native ID+UUID, eligibility and LOS rechecked
// before every intervening pull. Do not swallow or grow twice.
fn tick_cached_mob_beam_pulls(host:&mut dyn ServerHost,l:LevelRef,storm:EntityRef,id:u32,stage:u8){
 if distraction_protection(id).mobs(){if let Some(st)=lock(&STORMS).get_mut(&id){st.beam_contacts.clear();}return}
 let contacts=lock(&STORMS).get(&id).map(|st|st.beam_contacts.clone()).unwrap_or_default();
 if contacts.is_empty(){return}
 let beams:Vec<_>=head_rays(id,stage).into_iter().enumerate().filter_map(|(i,ray)|ray.map(|r|(i,r.beam))).collect();
 let phase=STAGE_PHASE[stage.min(16)as usize];
 let now=*lock(&TICK_COUNTER);
 let Some(pos)=storm.position(host)else{return};let absorb=[pos[0],pos[1]+34.,pos[2]];
 let mut kept=Vec::with_capacity(contacts.len());
 for (e,u) in contacts.into_iter().take(64){
  if host.entity(e.id())!=Some(e)||e.uuid(host)!=Some(u)||e.level(host)!=Some(l)||!mob_beam_eligible(host,e,id,phase){continue}
  let Some(p)=e.position(host)else{continue};let p=[p[0],p[1]+0.5,p[2]];
  let Some((_,beam))=visible_mob_beam(host,l,&beams,p,head_model_scale(stage)as f64)else{continue};
  if pull_live_mob(host,l,e,p,beam,absorb,now){kept.push((e,u));}
 }
 if let Some(st)=lock(&STORMS).get_mut(&id){st.beam_contacts=kept;}
}

// One clock per loaded target; NBT and entity tags provide restart-safe checkpoints.
fn read_player_sickness(host:&dyn ServerHost,p:PlayerRef)->Option<logic::Sickness> {
    let data=p.persistent_data(host)?;
    let Tag::Compound(persisted)=comp_get(&data,"PlayerPersisted")? else{return None};
    let Tag::String(s)=comp_get(persisted,SICKNESS_SAVE_KEY)? else{return None};
    logic::Sickness::decode(&s.to_string_lossy())
}
fn save_player_sickness(host:&mut dyn ServerHost,p:PlayerRef,state:logic::Sickness)->bool {
    let Some(mut data)=p.persistent_data(host) else{return false};
    let mut persisted=match comp_remove(&mut data,"PlayerPersisted"){Some(Tag::Compound(c))=>c,_=>Compound::new()};
    comp_remove(&mut persisted,SICKNESS_SAVE_KEY);
    if state.pending(){persisted.insert(SICKNESS_SAVE_KEY.into(),Tag::String(state.encode().as_str().into()));}
    data.insert("PlayerPersisted".into(),Tag::Compound(persisted));p.set_persistent_data(host,data).is_ok()
}
fn mob_sickness(tags:&[String])->Option<logic::Sickness> {
    tags.iter().filter_map(|t|logic::Sickness::decode(t.strip_prefix(SICKNESS_TAG)?)).max_by_key(|s|(s.immunity,s.loss,s.incubation,s.exposure,s.pulse))
}
fn save_mob_sickness(host:&mut dyn ServerHost,e:EntityRef,tags:&[String],state:logic::Sickness)->bool {
    let tag=format!("{SICKNESS_TAG}{}",state.encode());
    if state.pending() && !tags.iter().any(|t|t==&tag) && !e.add_tag(host,&tag){return false}
    for old in tags.iter().filter(|t|t.starts_with(SICKNESS_TAG)&&(!state.pending()||*t!=&tag)){let _=e.remove_tag(host,old);}
    true
}
fn sickness_base(host:&dyn ServerHost,l:LivingRef)->f64{l.attribute_base(host,"minecraft:max_health").unwrap_or_else(||l.max_health(host).unwrap_or(20.) as f64)}
fn apply_sickness(host:&mut dyn ServerHost,e:EntityRef,l:LivingRef,state:logic::Sickness){
    if state.immunity>0 && (sickness_base(host,l)-state.base).abs()>0.01 {let _=l.set_attribute_base(host,"minecraft:max_health",state.base);}
    if state.active(){
        let target=state.target_health();
        if (sickness_base(host,l)-target).abs()>0.01 {
            let _=l.set_attribute_base(host,"minecraft:max_health",target);
            if let Some(hp)=l.health(host){if hp>target as f32{let _=l.set_health(host,target as f32);}}
        }
        if state.lethal(){let _=e.hurt(host,"minecraft:wither",100000.,None,None);}
    }
}
fn cure_player_sickness(host:&mut dyn ServerHost,p:PlayerRef)->bool{
    let Some(l)=host.living(p.entity()) else{return false};
    let mut state=read_player_sickness(host,p).unwrap_or_else(||logic::Sickness::new(sickness_base(host,l)));
    state.cure();
    if !save_player_sickness(host,p,state){return false}
    tractor_sickness::forget(host,p.entity());
    let _=l.set_attribute_base(host,"minecraft:max_health",state.base);
    if let Some(token)=lock(&SICKNESS_TOKEN).clone(){let _=token.send(host,p,&"0".to_string());}
    true
}
fn cure_mob_sickness(host:&mut dyn ServerHost,e:EntityRef,tags:&[String]){
    if sickened::field(tags)&&!sickened::restore_villager_trade(host,e){return}
    let Some(l)=host.living(e) else{return};
    let base=tags.iter().find_map(|t|t.strip_prefix("ws_mx_")?.parse::<f64>().ok()).unwrap_or_else(||sickness_base(host,l));
    let mut state=mob_sickness(tags).unwrap_or_else(||logic::Sickness::new(base)); state.cure();
    if !save_mob_sickness(host,e,tags,state){return}
    tractor_sickness::forget(host,e);
    sickened::clear_environment(host,e);
    sickened::cure_animal_speed(host,e);
    sickened::clear_awareness(host,e);
    let _=l.set_attribute_base(host,"minecraft:max_health",state.base);
    for t in tags.iter().filter(|t|t.starts_with("ws_mx_")||matches!(t.as_str(),"ws_infected"|SICKENED_TAG)){let _=e.remove_tag(host,t);}
    if e.tags(host).is_some_and(|t|!t.iter().any(|v|v==SICKENED_TAG||v=="ws_infected")){sickened::clear_villager_trade(host,e);}
    if let Some(mob)=host.mob(e){let _=mob.set_target(host,None);}
    let name=e.name(host).unwrap_or_default();
    if let Some(plain)=name.strip_prefix("患病的"){let _=e.set_custom_name(host,Some(Text::literal(plain.to_string())));let _=e.set_custom_name_visible(host,false);}
    if let Some(k)=host.effect_key("minecraft:glowing"){let _=l.remove_effect(host,k);}
}
fn cure_loaded_sickness(host:&mut dyn ServerHost){
    for p in host.players().server_players().to_vec(){if read_player_sickness(host,p).is_some(){let _=cure_player_sickness(host,p);}}
    for level in online_levels(host){
        for e in level.all_entities(host).unwrap_or_default(){
            let tags=e.tags(host).unwrap_or_default();
            if tags.iter().any(|t|t.starts_with(SICKNESS_TAG)||t=="ws_infected"||t==SICKENED_TAG){cure_mob_sickness(host,e,&tags);}
        }
    }
}
fn tick_sickness(host:&mut dyn ServerHost,now:u64){
    let acquire=server_config::current().wither_sickness_enabled;
    let main_ids:Vec<_>=lock(&STORMS).iter().filter(|(_,s)|s.stage>=3&&!s.dying&&!s.lethal_pending&&s.recovery_ticks==0).map(|(&id,s)|(id,s.stage,s.resummon_grace>0)).collect();
    let mut sources=Vec::new();
    for (id,stage,grace) in main_ids{
        if let Some(e)=host.entity(id){if let (Some(level),Some(pos))=(e.level(host),e.position(host)){sources.push((level.dimension_id().to_string(),pos,(20.+stage as f64*2.).min(56.),grace));}}
    }
    let near=|dim:&str,pos:[f64;3],player:bool|acquire&&sources.iter().any(|(d,p,r,grace)|d==dim&&(!player||!*grace)&&logic::sickness_near(*p,pos,*r));
    let players=host.players().server_players().to_vec();
    let player_ids:Vec<_>=players.iter().map(|p|p.entity().id()).collect();
    let token=lock(&SICKNESS_TOKEN).clone();
    for p in &players{
        let e=p.entity();
        if p.is_creative(host).unwrap_or(true)||p.is_spectator(host).unwrap_or(true){if let Some(t)=&token{let _=t.send(host,*p,&"0".to_string());}continue}
        let (Some(l),Some(level),Some(pos))=(host.living(e),e.level(host),e.position(host))else{continue};
        if !e.is_alive(host).unwrap_or(false){continue}
        let prev=read_player_sickness(host,*p);
        let inside=near(level.dimension_id(),pos,true);
        let mut state=prev.unwrap_or_else(||logic::Sickness::new(sickness_base(host,l)));
        state.advance(1,inside,true,acquire);
        if (prev.is_some()||state.pending()) && prev!=Some(state) && !save_player_sickness(host,*p,state){continue}
        apply_sickness(host,e,l,state);
        if state.active()&&!prev.map(|s|s.active()).unwrap_or(false){play_sound(host,level,"wither_storm:mob_infected",pos,1.2,0.9);}
        if let Some(t)=&token{let _=t.send(host,*p,&if state.active(){1}else{0}.to_string());}
    }
    if now%100!=0{return}
    for level in online_levels(host){
        let mut new_count=0;
        let mut field_budget=0;
        let mut entities=level.all_entities(host).unwrap_or_default();
        let n=entities.len();
        if n>0 { entities.rotate_left(((now/100).wrapping_mul(32) % n as u64) as usize); }
        for e in entities{
            if player_ids.contains(&e.id())||!e.is_alive(host).unwrap_or(false){continue}
            let (Some(l),Some(pos),Some(kind),Some(tags))=(host.living(e),e.position(host),e.kind(host),e.tags(host))else{continue};
            let kind_id=kind.id(host);
            sickened::clear_obsolete_wither_target(host,e,&kind_id,&tags);
            sickened::refresh_environment(host,e,&kind_id,&tags);
            sickened::refresh_animal_speed(host,e,&kind_id,&tags);
            sickened::refresh_awareness(host,e,&kind_id,&tags);
            if tags.iter().any(|t|t==SICKENED_TAG){
                if let Some(glow)=host.effect_key("minecraft:glowing"){let _=l.add_effect(host,&ActiveEffect::new(glow,120,0,false,false,false));}
                if let Some(mob)=host.mob(e){
                    let field_mob=sickened::field(&tags);
                    let awareness=sickened::awareness_radius(&kind_id,&tags);
                    let target=players.iter().filter(|p|!p.is_creative(host).unwrap_or(true)&&!p.is_spectator(host).unwrap_or(true)&&p.entity().is_alive(host)==Some(true)&&p.entity().level(host).map(|lv|lv.dimension_id()==level.dimension_id()).unwrap_or(false))
                        .filter_map(|p|p.entity().position(host).map(|pp|(p.entity(),pp))).filter(|(_,pp)|logic::in_range(pos,*pp,awareness))
                        .min_by(|a,b|logic::distance_sq(pos,a.1).total_cmp(&logic::distance_sq(pos,b.1)))
                        .or_else(||if field_mob {sickened::field_target(host,level,e,pos,now,&mut field_budget,awareness)}else{None});
                    if field_mob {sickened::track(host,e,target.map(|(t,_)|t),now);}
                    if let Some((target,pp))=target{
                        if let Some(tl)=host.living(target){let _=mob.set_target(host,Some(tl));}
                        if field_mob{sickened::queue_alert(host,mob,target);sickened::refresh_pursuit(host,e,&kind_id,Some(target));}
                        if logic::in_range(pos,pp,2.5){sickened::attack(host,level,e,target,pos,pp);}
                        else{let _=mob.move_to(host,pp,1.0);}
                    }else{let _=mob.set_target(host,None);if field_mob{sickened::refresh_pursuit(host,e,&kind_id,None);}}
                }
                continue
            }
            if logic::sickness_immune(&kind_id)||core_guard_slot(&tags).is_some()||defense_slot(&tags).is_some()||defense_part(&tags).is_some()||tags.iter().any(|t|matches!(t.as_str(),"ws_core"|"ws_minion"|"ws_symbiont"|"wither_storm")){continue}
            let previous=mob_sickness(&tags);
            let inside=near(level.dimension_id(),pos,false);
            let legacy=tags.iter().any(|t|t=="ws_infected");
            if previous.is_none()&&!legacy && (!inside||new_count>=64){continue}
            if previous.is_none(){new_count+=1;}
            let mut state=previous.unwrap_or_else(||{
                let base=tags.iter().find_map(|t|t.strip_prefix("ws_mx_")?.parse::<f64>().ok()).unwrap_or_else(||sickness_base(host,l));
                let mut s=logic::Sickness::new(base);
                if legacy{s.exposure=420;s.incubation=720;s.loss=(base-sickness_base(host,l)).round().max(0.) as u32;}
                s
            });
            state.advance(5,inside,false,acquire);
            if previous!=Some(state)&&!save_mob_sickness(host,e,&tags,state){continue}
            if state.active(){
                if !legacy{let _=e.add_tag(host,"ws_infected");play_sound(host,level,"wither_storm:mob_infected",pos,1.0,0.9);}
                if let Some(glow)=host.effect_key("minecraft:glowing"){let _=l.add_effect(host,&ActiveEffect::new(glow,120,0,false,false,false));}
            }
            apply_sickness(host,e,l,state);
        }
    }
}

/// 触手鞭打：风暴身周的触手横扫玩家，造成魔法伤害并把玩家推开，
/// 播放原版触手尖刺音效与粒子（每 2 秒最多一次，按阶段决定范围与伤害）。
/// 原版 WitherStormEntity.removeFluidFromLook：phase>3 时每根激活的光束沿视线命中方块/流体后，
/// 在命中点 13×13×13 内清掉水/岩浆（仅 y>63 的原版 tractorBeamFluidRemovalHeight 默认值）。
// Keep the original 9^3 search volume but amortize host calls and block writes.
struct FluidJob { center: [i32;3], cursor: usize, air: BlockState, owner_uuid:u128, dimension:String }
static FLUID_JOBS: LazyLock<Mutex<HashMap<u32, FluidJob>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn cancel_fluid_jobs(){lock(&FLUID_JOBS).clear();}

fn fluid_job_matches(job_owner:u128,job_dim:&str,current_owner:Option<u128>,current_dim:&str)->bool{
 current_owner==Some(job_owner)&&job_dim==current_dim
}

fn queue_fluid_from_look(host: &mut dyn ServerHost, level: LevelRef, id: u32, _pos: [f64; 3], _body_yaw: f64, stage: u8, age: u64) {
    if !server_config::current().tractor_beams_remove_fluids{return}
    let Some(owner_uuid)=host.entity(id).and_then(|e|e.uuid(host))else{return};
    let dimension=level.dimension_id().to_string();
    let pick=((age/40) as usize)%active_head_slots(stage);
    let Some(ray)=head_rays(id,stage)[pick] else{return};
    let Some(hit)=level.clip(host,ray.beam.origin,ray.beam.endpoint(),ClipBlock::Collider,ClipFluid::Any) else{return};
    if hit.miss || hit.world_border || hit.block[1] <= 63 || !level.is_loaded(host,hit.block) { return; }
    let hp = hit.block;
    if !level.block(host,hp).map(|k| matches!(k.id(host).as_str(),"minecraft:water" | "minecraft:lava")).unwrap_or(false) { return; }
    // Never substitute an arbitrary non-air block when draining fluid.
    let Some(air) = (hp[1]+4..319).step_by(8).take(16).find_map(|y| {
        let bp = [hp[0],y,hp[2]];
        if !level.is_loaded(host,bp) { return None; }
        let key = level.block(host,bp)?;
        if !matches!(key.id(host).as_str(),"minecraft:air" | "minecraft:cave_air" | "minecraft:void_air") { return None; }
        level.block_state(host,bp)
    }) else { return; };
    lock(&FLUID_JOBS).insert(id,FluidJob{center:hp,cursor:0,air,owner_uuid,dimension});
}

fn tick_fluid_job(host: &mut dyn ServerHost, level: LevelRef, id: u32) {
    let Some(mut job) = lock(&FLUID_JOBS).remove(&id) else { return };
    if !server_config::current().tractor_beams_remove_fluids{return}
    if !fluid_job_matches(job.owner_uuid,&job.dimension,host.entity(id).and_then(|e|e.uuid(host)),level.dimension_id()){return}
    let mut writes = 0;
    for _ in 0..24 {
        if writes >= 4 { break; }
        let Some(off) = logic::fluid_offset(job.cursor) else { return };
        job.cursor += 1;
        let p = std::array::from_fn(|i| job.center[i] + off[i]);
        if p[1] <= 63 || p[1] >= 319 || !level.is_loaded(host,p) { continue; }
        if level.block(host,p).map(|k| matches!(k.id(host).as_str(),"minecraft:water" | "minecraft:lava")).unwrap_or(false) {
            writes += 1;
            let _ = level.set_block(host,p,job.air,BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        }
    }
    if job.cursor < 729 { lock(&FLUID_JOBS).insert(id,job); }
}

fn tentacle_lash(host: &mut dyn ServerHost, level: LevelRef, pos: [f64; 3], storm: EntityRef, stage: u8) {
    let Some(players) = level.online_players(host) else { return };
    let radius = if stage >= 9 { 22.0 } else { 12.0 };
    let radius2 = radius * radius;
    let dim_id = level.dimension_id();
    let dmg = 3.0 + stage as f32 * 0.35;
    let mut hits = 0;
    for p in players {
        if hits >= 4 { break; }
        let pe = p.entity();
        let Some(pp) = pe.position(host) else { continue };
        let Some(pl) = pe.level(host) else { continue };
        if pl.dimension_id() != dim_id { continue; }
        let (dx, dy, dz) = (pp[0] - pos[0], pp[1] - pos[1], pp[2] - pos[2]);
        if dx * dx + dz * dz > radius2 { continue; }
        // 只打风暴体量覆盖的高度范围，避免隔空扫到地面以下的玩家。
        let top = if stage >= 9 { 40.0 } else { 14.0 };
        if dy < -6.0 || dy > top { continue; }
        let flat = (dx * dx + dz * dz).sqrt().max(0.001);
        let _ = pe.set_velocity(host, [dx / flat * 1.6, 0.75, dz / flat * 1.6]);
        let _ = pe.hurt(host, "minecraft:magic", dmg, Some(storm), Some(storm));
        play_sound(host, level, "wither_storm:tentacle_spike_stab", pp, 2.2, 0.9);
        send_particles(host, level, 1, [pp[0], pp[1] + 1.0, pp[2]], [0.7, 0.9, 0.7], 0.25, 14);
        hits += 1;
    }
}

/// 风暴腹腔：阶段 ≥14 时，玩家进入本体内侧会被真正“吞下”——传送到独立维度
/// `wither_storm:bowels`（原版 flat 硬化血肉地面 + 原版腹腔生物群系），压黑/反胃、
/// 播放腹腔循环音并周期性受到凋零伤害；风暴被击败或超过 60 秒后送回原位置。
const BOWELS_DIM: &str = "wither_storm:bowels";
const BOWELS_SPAWN: [f64; 3] = [8.5, 128.0, 26.5];
#[derive(Clone)]
struct BowelsReturn { pos:[f64;3],dim:String,owner:Option<u128>,released:bool,owner_chunk:Option<[i32;2]>,arena:Arena,layout:u8 }
// Runtime-only, bounded flight residency. At most two primary storms, at most
// current + next chunk per storm. Never enable natural spawning or save tickets.
#[derive(Clone)]
struct FlightHold { dim: String, owner: u128, chunks: Vec<[i32;2]> }
static FLIGHT_TICKET: Mutex<Option<TicketController>> = Mutex::new(None);
static FLIGHT_HOLDS: LazyLock<Mutex<HashMap<u32,FlightHold>>> = LazyLock::new(||Mutex::new(HashMap::new()));
fn flight_release_record(host:&mut dyn ServerHost,hold:FlightHold){
    let Some(controller)=*lock(&FLIGHT_TICKET) else{return};
    let Some(level)=host.level(&hold.dim) else{return}; // runtime ticket ends with level
    for pos in hold.chunks {
        if let Some(ch)=level.chunk_ref(host,pos){let _=ch.set_transient_forced(host,controller,hold.owner,false,false);}
    }
}
fn flight_release(host:&mut dyn ServerHost,id:u32){
    let old={lock(&FLIGHT_HOLDS).remove(&id)};
    if let Some(old)=old{flight_release_record(host,old);}
}
fn flight_release_all(host:&mut dyn ServerHost){
    let old=std::mem::take(&mut *lock(&FLIGHT_HOLDS));
    for (_,h) in old{flight_release_record(host,h);}
}
fn flight_hold(host:&mut dyn ServerHost,level:LevelRef,ent:EntityRef,id:u32,pos:[f64;3],next:[f64;3]){
    let Some(controller)=*lock(&FLIGHT_TICKET)else{return};
    let desired=logic::flight_chunks(pos,next);
    if desired.is_empty(){flight_release(host,id);return}
    let dim=level.dimension_id().to_string();
    let previous={lock(&FLIGHT_HOLDS).get(&id).cloned()};
    if previous.as_ref().is_some_and(|h|h.dim==dim&&h.chunks==desired){return}
    if previous.is_none()&&lock(&FLIGHT_HOLDS).len()>=2{return}
    let Some(owner)=ent.uuid(host)else{return};
    let mut held=Vec::with_capacity(2);
    if let Some(old)=previous {
        if old.dim!=dim||old.owner!=owner{flight_release_record(host,old);}
        else {
            for c in old.chunks {
                if desired.contains(&c){held.push(c);}
                else if let Some(ch)=level.chunk_ref(host,c){let _=ch.set_transient_forced(host,controller,owner,false,false);}
            }
        }
    }
    for c in desired {
        if !held.contains(&c) {
            if let Some(ch)=level.chunk_ref(host,c){
                if ch.set_transient_forced(host,controller,owner,true,false){held.push(c);}
            }
        }
    }
    if !held.is_empty(){lock(&FLIGHT_HOLDS).insert(id,FlightHold{dim,owner,chunks:held});}
    else{lock(&FLIGHT_HOLDS).remove(&id);}
}
fn flight_prune(host:&mut dyn ServerHost){
    let holds:Vec<_>=lock(&FLIGHT_HOLDS).iter().map(|(&id,h)|(id,h.clone())).collect();
    for (id,h) in holds {
        let active=lock(&STORMS).contains_key(&id);
        let valid=active&&host.entity(id).is_some_and(|e|{
            if e.uuid(host)!=Some(h.owner){return false}
            let (Some(p),Some(lv))=(e.position(host),e.level(host))else{return false};
            lv.dimension_id()==h.dim && lv.online_players(host).unwrap_or_default().iter().any(|pl|{
                !pl.is_spectator(host).unwrap_or(true)&&pl.entity().position(host).is_some_and(|tp|logic::hypot2(tp[0]-p[0],tp[2]-p[2])<=logic::FLIGHT_TRACK_RANGE)
            })
        });
        if !valid{flight_release(host,id);}
    }
}
static BOWELS_TICKET:LazyLock<Mutex<Option<TicketController>>>=LazyLock::new(||Mutex::new(None));
static BOWELS_HOLDS:LazyLock<Mutex<HashMap<u128,(String,[i32;2])>>>=LazyLock::new(||Mutex::new(HashMap::new()));
fn bowels_owner_chunk(host:&mut dyn ServerHost,uuid:u128)->Option<[i32;2]>{
    let ids:Vec<_>=lock(&STORMS).keys().copied().collect();
    for id in ids{if let Some(e)=host.entity(id){if e.uuid(host)==Some(uuid){return e.position(host).and_then(logic::chunk_for_position)}}}
    None
}
fn bowels_ticket_region(host:&mut dyn ServerHost,owner:u128,dim:&str,center:[i32;2],on:bool){
    let Some(controller)=*lock(&BOWELS_TICKET)else{return};
    let Some(level)=host.level(dim)else{return};
    for pos in logic::chunk_neighborhood(center){
        if let Some(chunk)=level.chunk_ref(host,pos){let _=chunk.set_transient_forced(host,controller,owner,on,false);}
    }
}
fn bowels_hold(host:&mut dyn ServerHost,owner:u128,dim:&str,center:[i32;2]){
    let prior=lock(&BOWELS_HOLDS).get(&owner).cloned();
    if host.level(dim).is_none()||lock(&BOWELS_TICKET).is_none(){return}
    if prior.as_ref().is_some_and(|(d,p)|d==dim&&*p==center){return}
    // Release only chunks that are no longer required; don't churn overlapping tickets.
    let Some(controller)=*lock(&BOWELS_TICKET)else{return};
    let Some(level)=host.level(dim)else{return};
    let next=logic::chunk_neighborhood(center);
    if let Some((d,p))=prior{
        if d!=dim{bowels_ticket_region(host,owner,&d,p,false)}else{
            for c in logic::chunk_neighborhood(p){if !next.contains(&c){if let Some(ch)=level.chunk_ref(host,c){let _=ch.set_transient_forced(host,controller,owner,false,false);}}}
        }
    }
    for c in next{if let Some(ch)=level.chunk_ref(host,c){let _=ch.set_transient_forced(host,controller,owner,true,false);}}
    lock(&BOWELS_HOLDS).insert(owner,(dim.to_string(),center));
}
fn bowels_update_holds(host:&mut dyn ServerHost){
    let mut active=std::collections::HashSet::new();
    for p in host.players().server_players().to_vec(){
        if !p.entity().level(host).is_some_and(|l|l.dimension_id()==BOWELS_DIM){continue}
        let Some(mut r)=saved_bowels_return(host,p)else{continue};
        let Some(uuid)=r.owner else{continue};
        if r.released||lock(&BOWELS_RELEASED).contains(&uuid){continue}
        let held=lock(&BOWELS_HOLDS).get(&uuid).filter(|(d,_)|d==&r.dim).map(|(_,c)|*c);
        let c=bowels_owner_chunk(host,uuid).or(held).or(r.owner_chunk).or_else(||logic::chunk_for_position(r.pos));
        if let Some(c)=c{
            if r.owner_chunk!=Some(c){r.owner_chunk=Some(c);let _=save_bowels_return(host,p,Some(&r));}
            bowels_hold(host,uuid,&r.dim,c);active.insert(uuid);
        }
    }
    let stale:Vec<_>=lock(&BOWELS_HOLDS).iter().filter(|(u,_)|!active.contains(u)).map(|(&u,v)|(u,v.clone())).collect();
    for (u,(d,c)) in stale{bowels_ticket_region(host,u,&d,c,false);lock(&BOWELS_HOLDS).remove(&u);}
}
fn bowels_release_holds(host:&mut dyn ServerHost){
    let old=std::mem::take(&mut *lock(&BOWELS_HOLDS));
    for (u,(d,c)) in old{bowels_ticket_region(host,u,&d,c,false);}
}
#[derive(Clone)]
struct PearlEntry { player_uuid:u128,storm_uuid:u128,impact:[f64;3],origin:[f64;3],dimension:String,expires:u64 }
static BOWELS_RETURN:LazyLock<Mutex<HashMap<u32,(BowelsReturn,u64)>>>=LazyLock::new(||Mutex::new(HashMap::new()));
static BOWELS_PEARL_PATHS:LazyLock<Mutex<HashMap<(u32,u32),(u128,[f64;3],u64)>>>=LazyLock::new(||Mutex::new(HashMap::new()));
static BOWELS_PEARLS:LazyLock<Mutex<HashMap<u32,PearlEntry>>>=LazyLock::new(||Mutex::new(HashMap::new()));
static BOWELS_RELEASED:LazyLock<Mutex<std::collections::HashSet<u128>>>=LazyLock::new(||Mutex::new(std::collections::HashSet::new()));
const BOWELS_SAVE_KEY:&str="wither_storm_bowels_return";
const VICTORY_SAVE_KEY:&str="wither_storm_victories_v1";
static VICTORY_HISTORY:LazyLock<Mutex<Vec<logic::VictoryRecord>>>=LazyLock::new(||Mutex::new(Vec::new()));
fn saved_victories(data:&Compound)->Vec<logic::VictoryRecord>{
    let mut out=Vec::new();
    if let Some(Tag::List(items))=comp_get(data,VICTORY_SAVE_KEY){
        for tag in items.iter().rev().take(logic::VICTORY_HISTORY_LIMIT).rev(){
            if let Tag::String(v)=tag{if let Some(r)=logic::VictoryRecord::decode(&v.to_string_lossy()){logic::merge_victory(&mut out,r);}}
        }
    }
    out
}
// Load the native dimension-owned ledger even with no online players.
fn refresh_victories(host:&mut dyn ServerHost,new:Option<logic::VictoryRecord>){
    let disk=victory_store::read(host.attachments());
    let mut legacy=Vec::new();
    for p in host.players().server_players(){
        if let Some(data)=p.persistent_data(host){
            legacy=victory_store::merge_older(&legacy,&saved_victories(&data));
        }
    }
    let prior=match &disk {
        Ok(Some(saved))=>victory_store::merge_older(&legacy,saved),
        _=>legacy,
    };
    let merged={
        let mut history=lock(&VICTORY_HISTORY);
        let mut merged=victory_store::merge_older(&prior,&history);
        if let Some(r)=new{logic::merge_victory(&mut merged,r);}
        *history=merged.clone();
        merged
    };
    // No mutex across native host calls. Failure leaves the fallback intact.
    let _=victory_store::write_if_changed(host.attachments(),&disk,&merged);
}
fn load_victories(host:&mut dyn ServerHost){refresh_victories(host,None);}
fn victory_status(owner:u128)->Option<logic::VictoryStatus>{
    lock(&VICTORY_HISTORY).iter().find(|r|r.owner==owner).map(|r|r.status)
}
fn record_victory(host:&mut dyn ServerHost,owner:u128,status:logic::VictoryStatus){
    if owner==0{return}
    let r=logic::VictoryRecord{owner,status};
    refresh_victories(host,Some(r));
    let r=logic::VictoryRecord{owner,status:victory_status(owner).unwrap_or(status)};
    for p in host.players().server_players().to_vec(){
        if let Some(mut data)=p.persistent_data(host){
            let mut records=saved_victories(&data);logic::merge_victory(&mut records,r);
            comp_remove(&mut data,VICTORY_SAVE_KEY);
            data.insert(VICTORY_SAVE_KEY.into(),Tag::List(records.into_iter().map(|v|Tag::String(v.encode().as_str().into())).collect()));
            let _=p.set_persistent_data(host,data);
        }
    }
}
fn find_storm_owner(host:&mut dyn ServerHost,owner:u128)->Option<EntityRef>{
    let ids:Vec<_>=lock(&STORMS).keys().copied().collect();
    for id in ids {if let Some(e)=host.entity(id){if e.uuid(host)==Some(owner){return Some(e)}}}
    // A saved core can die before its parent's runtime entity ID is adopted.
    for level in online_levels(host){
        if let Some(ents)=level.all_entities(host){
            for e in ents{
                if e.uuid(host)==Some(owner)&&e.tags(host).is_some_and(|t|t.iter().any(|v|v=="wither_storm")&&!t.iter().any(|v|v==FRAGMENT_MARK)){
                    return Some(e)
                }
            }
        }
    }
    None
}
fn clean_completed_core_entities(host:&mut dyn ServerHost){
    if lock(&VICTORY_HISTORY).is_empty(){return}
    let Some(level)=online_levels(host).into_iter().find(|l|l.dimension_id()==BOWELS_DIM)else{return};
    let Some(entities)=level.all_entities(host)else{return};
    for e in entities{
        let Some(tags)=e.tags(host)else{continue};
        let Some(owner)=core_owner_uuid(&tags)else{continue};
        if victory_status(owner).is_none(){continue}
        // A completed arena never revives an orphan through a late chunk load.
        // Only entities carrying both this mod's owner and its own role tags qualify.
        let marked=tags.iter().any(|t|matches!(t.as_str(),"ws_core"|"ws_core_visual"|"ws_core_mob"|"ws_symbiont"))
            ||core_guard_slot(&tags).is_some()||defense_slot(&tags).is_some()||defense_part(&tags).is_some();
        if !marked{continue}
        if defense_slot(&tags).is_some(){defender_forget_root(host,e);}
        lock(&CORE_DEFENSE_PARTS).remove(&e.id());
        lock(&CORE_DEFENSE_WARN).remove(&e.id());
        let removed=lock(&SYMBIONTS).remove(&e.id());
        if let Some(bar_id)=removed.and_then(|s|s.bar_id){
            if let Some(bar)=host.boss_bar(&bar_id){let _=bar.remove(host);}
        }
        let _=e.discard(host);
    }
}
fn saved_bowels_return(host:&dyn ServerHost,player:PlayerRef)->Option<BowelsReturn>{
    let data=player.persistent_data(host)?;
    let Tag::Compound(ret)=comp_get(&data,BOWELS_SAVE_KEY)? else{return None};
    let Tag::String(dim)=comp_get(ret,"dim")? else{return None};
    let mut pos=[0.;3];
    for (i,k) in ["x","y","z"].iter().enumerate(){
        let Tag::Double(bits)=comp_get(ret,k)? else{return None};
        pos[i]=f64::from_bits(*bits);
        if !pos[i].is_finite(){return None}
    }
    let dim=dim.to_string_lossy();
    if dim==BOWELS_DIM{return None}
    let owner=match comp_get(ret,"owner"){Some(Tag::String(v))=>u128::from_str_radix(&v.to_string_lossy(),16).ok(),_=>None};
    let released=matches!(comp_get(ret,"released"),Some(Tag::Byte(1)));
    let owner_chunk=match (comp_get(ret,"owner_cx"),comp_get(ret,"owner_cz")){
        (Some(Tag::Int(x)),Some(Tag::Int(z))) if logic::valid_chunk([*x,*z])=>Some([*x,*z]),_=>None};
    let arena=match (comp_get(ret,"arena_x"),comp_get(ret,"arena_z")){
        (Some(Tag::Int(x)),Some(Tag::Int(z))) if logic::valid_arena([*x,*z])=>[*x,*z],_=>[0,0]};
    let layout=match comp_get(ret,"layout"){Some(Tag::Int(v))=>logic::arena_layout_version(*v),_=>1};
    Some(BowelsReturn{pos,dim,owner,released,owner_chunk,arena,layout})
}
fn save_bowels_return(host:&mut dyn ServerHost,player:PlayerRef,point:Option<&BowelsReturn>)->bool{
    let Some(mut data)=player.persistent_data(host) else{return false};
    comp_remove(&mut data,BOWELS_SAVE_KEY);
    if let Some(p)=point{
        let mut ret=Compound::new();
        for (i,k) in ["x","y","z"].iter().enumerate(){ret.insert((*k).into(),Tag::Double(p.pos[i].to_bits()));}
        ret.insert("dim".into(),Tag::String(p.dim.as_str().into()));
        if let Some(uuid)=p.owner{ret.insert("owner".into(),Tag::String(format!("{uuid:032x}").as_str().into()));}
        ret.insert("released".into(),Tag::Byte(p.released as i8));
        if let Some([x,z])=p.owner_chunk{ret.insert("owner_cx".into(),Tag::Int(x));ret.insert("owner_cz".into(),Tag::Int(z));}
        ret.insert("layout".into(),Tag::Int(p.layout as i32));
        ret.insert("arena_x".into(),Tag::Int(p.arena[0]));ret.insert("arena_z".into(),Tag::Int(p.arena[1]));
        data.insert(BOWELS_SAVE_KEY.into(),Tag::Compound(ret));
    }
    player.set_persistent_data(host,data).is_ok()
}
fn bowels_release_owner(host:&mut dyn ServerHost,uuid:u128){
    lock(&BOWELS_RELEASED).insert(uuid);
    for p in host.players().server_players().to_vec(){
        let Some(mut r)=saved_bowels_return(host,p) else{continue};
        if r.owner!=Some(uuid){continue}
        r.released=true;
        let _=save_bowels_return(host,p,Some(&r));
        lock(&BOWELS_RETURN).insert(p.entity().id(),(r,0));
    }
}
fn bowels_return_player(host:&mut dyn ServerHost,p:PlayerRef,r:&BowelsReturn)->bool{
    let ent=p.entity();
    if !ent.teleport_to_level(host,&r.dim,r.pos,None){return false}
    let _=ent.set_velocity(host,[0.;3]);
    let _=ent.reset_fall_distance(host);
    // The saved entry point can be airborne; prevent immediate lethal fall on the return.
    if let (Some(k),Some(l))=(host.effect_key("minecraft:slow_falling"),host.living(ent)){
        let _=l.add_effect(host,&ActiveEffect::new(k,400,0,false,false,true));
    }
    lock(&BOWELS_RETURN).remove(&ent.id());
    let _=save_bowels_return(host,p,None);
    let _=p.action_bar(host,Text::literal("你从风暴腹腔里爬了出来"));
    true
}
fn bowels_opening(host:&mut dyn ServerHost,id:u32)->Option<([f64;3],u128,String)>{
    let (stage,open,dying,lethal)={lock(&STORMS).get(&id).map(|s|(s.stage,s.hole_open,s.dying,s.lethal_pending))?};
    if stage<15||!open||dying||lethal{return None}
    let e=host.entity(id)?;
    let pos=e.position(host)?;let yaw=e.rotation(host).map(|r|r[0] as f64).unwrap_or(0.);
    let anchor=head_anchors(pos,yaw,stage).into_iter().next()?;
    Some((anchor,e.uuid(host)?,e.level(host)?.dimension_id().to_string()))
}
// Check real, already-loaded floor and clear body volume, including fluids,
// before choosing a randomized entrance. No changes to terrain/arena claims.
fn bowels_entry_safe(host:&dyn ServerHost,level:LevelRef,p:[f64;3],occupied:&[[f64;3]])->bool{
    let feet=p.map(|v|v.floor() as i32);
    let floor=[feet[0],feet[1]-1,feet[2]];
    let head=[feet[0],feet[1]+1,feet[2]];
    if ![floor,feet,head].into_iter().all(|q|level.is_loaded(host,q)){return false}
    if level.block_face_sturdy(host,floor,BlockFace::Up,SupportType::Full)!=Some(true){return false}
    if ![feet,head].into_iter().all(|q|level.fluid_state(host,q).is_some_and(|f|f.is_empty())){return false}
    if level.has_collisions(host,[p[0]-0.31,p[1]+0.01,p[2]-0.31,p[0]+0.31,p[1]+1.82,p[2]+0.31])!=Some(false){return false}
    !occupied.iter().any(|q|(q[1]-p[1]).abs()<2.&&logic::in_range([p[0],q[1],p[2]],*q,1.25))
}
fn bowels_entry_destination(host:&mut dyn ServerHost,player:PlayerRef,source:LevelRef,point:&BowelsReturn)->[f64;3]{
    let enabled=server_config::current().random_bowels_entrance;
    if !enabled{return arena_pos(BOWELS_SPAWN,point.arena)}
    let Some(bl)=host.level(BOWELS_DIM)else{return arena_pos(BOWELS_SPAWN,point.arena)};
    // Do not scatter a first entrant into unfinished, unloaded terrain.
    let markers=[arena_block(BOWELS_DONE_MARKER,point.arena),arena_block(PODIUM_DONE_MARKER,point.arena)];
    let ready=markers.into_iter().all(|q|bl.is_loaded(host,q)&&bowels_marker(host,bl,q));
    if !ready{return arena_pos(BOWELS_SPAWN,point.arena)}
    let occupied:Vec<_>=bl.online_players(host).unwrap_or_default().iter()
        .filter_map(|p|p.entity().position(host)).collect();
    let u=player.uuid();
    let owner=point.owner.unwrap_or_default();
    let time=source.game_time(host).unwrap_or_default() as u64;
    let seed=rnd64(time^(u as u64)^((u>>64)as u64).rotate_left(13)^(owner as u64).rotate_left(23)^((owner>>64)as u64));
    logic::select_bowels_entry(point.arena,enabled,ready,seed,|p|bowels_entry_safe(host,bl,p,&occupied))
}
fn bowels_enter(host:&mut dyn ServerHost,player:PlayerRef,level:LevelRef,mut point:BowelsReturn)->bool{
    let ent=player.entity();
    if !sym_player_eligible(host,player,level)||saved_bowels_return(host,player).is_some(){return false}
    if let Some(uuid)=point.owner{
        let ids:Vec<_>=lock(&STORMS).keys().copied().collect();
        for id in ids{if let Some(e)=host.entity(id){if e.uuid(host)==Some(uuid){point.arena=storm_arena(host,e);point.layout=storm_arena_layout(host,e);break}}}
    }
    // Loaded encounters at different offsets are isolated; refuse a rare slot collision.
    if let Some(bl)=host.level(BOWELS_DIM){
    if let Some(ents)=bl.all_entities(host){
        if ents.iter().any(|e|e.position(host).is_some_and(|p|arena_at(p)==point.arena)&&e.tags(host).map(|t|t.iter().any(|v|v=="ws_core")&&core_owner_uuid(&t).is_some()&&core_owner_uuid(&t)!=point.owner).unwrap_or(false)){
            let _=player.action_bar(host,Text::literal("另一场腹腔战斗正在进行"));
            return false
        }
    }
    for p in bl.online_players(host).unwrap_or_default(){
        if let Some(r)=saved_bowels_return(host,p){if r.arena==point.arena&&r.owner.is_some()&&r.owner!=point.owner&&!r.released{return false}}
    }
    }
    if let Some(uuid)=point.owner{
        point.owner_chunk=bowels_owner_chunk(host,uuid).or_else(||logic::chunk_for_position(point.pos));
    }
    if !save_bowels_return(host,player,Some(&point)){return false}
    if let (Some(uuid),Some(c))=(point.owner,point.owner_chunk){bowels_hold(host,uuid,&point.dim,c);}
    let destination=bowels_entry_destination(host,player,level,&point);
    if ent.teleport_to_level(host,BOWELS_DIM,destination,None){
        let _=ent.set_velocity(host,[0.;3]);let _=ent.reset_fall_distance(host);
        lock(&BOWELS_RETURN).insert(ent.id(),(point.clone(),0));
        play_sound(host,level,"wither_storm:bowels_transport",point.pos,3.0,0.9);
        let _=player.action_bar(host,Text::literal("你进入了风暴的腹腔"));
        true
    }else{let _=save_bowels_return(host,player,None);false}
}
/// 腹腔维度地形：原版是整片硬化血肉里挖出的洞穴，这里分 tick 在出生点/基座周围
/// 生成封闭的血肉洞窟（两层实心地面、穹顶、洞壁、肉柱、骨堆与顶灯），避免传送进去
/// 只看到虚空并直接掉下去。方块类型索引：0 硬化血肉、1 感染血肉、2 腐化血肉、
/// 3 凋灵痰块、4 萤石、5 腐化骨堆。
struct BowelsPlan { blocks:std::collections::VecDeque<([i32;3],u8)> }
static BOWELS_PLANS:LazyLock<Mutex<HashMap<Arena,BowelsPlan>>>=LazyLock::new(||Mutex::new(HashMap::new()));

fn bowels_hash(x: i32, z: i32, y: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(374761393)
        ^ (z as u32).wrapping_mul(668265263)
        ^ (y as u32).wrapping_mul(2147483647);
    h ^= h >> 13;
    h = h.wrapping_mul(1274126177);
    h ^ (h >> 16)
}

fn bowels_floor_kind(x: i32, z: i32) -> u8 {
    match bowels_hash(x, z, 127) % 100 {
        0..=11 => 1,
        12..=19 => 2,
        20..=21 => 3,
        _ => 0,
    }
}

fn bowels_shell_kind(x: i32, z: i32, y: i32) -> u8 {
    match bowels_hash(x, z, y) % 100 {
        0..=7 => 1,
        8..=13 => 2,
        14..=15 => 3,
        _ => 0,
    }
}

fn build_bowels_plan(arena:Arena,layout:u8) -> BowelsPlan {
    let (cx, cz) = (8i32, 16i32);
    let bound=if matches!(layout,2|3){34}else{28};
    let spawn = [8.0f64, 26.0f64];
    let mut floor_cols: Vec<(i32, i32, f64)> = Vec::new();
    for x in (cx - bound)..=(cx + bound) {
        for z in (cz - bound)..=(cz + bound) {
            if logic::arena_column(arena,layout,x,z).is_none(){continue}
            let ds = (x as f64 - spawn[0]).powi(2) + (z as f64 - spawn[1]).powi(2);
            floor_cols.push((x, z, ds));
        }
    }
    floor_cols.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal));
    let mut blocks: Vec<([i32; 3], u8)> = Vec::with_capacity(22000);
    // 先铺基座与出生点脚下的安全地面，再按离出生点由近到远铺满整层地面。
    for x in 0..=16 {
        for z in 0..=16 {
            blocks.push(([x, 127, z], bowels_floor_kind(x, z)));
            blocks.push(([x, 126, z], 0));
        }
    }
    for (x, z, _) in &floor_cols {
        blocks.push(([*x, 127, *z], bowels_floor_kind(*x, *z)));
        blocks.push(([*x, 126, *z], 0));
    }
    // 穹顶、洞壁与穹顶垂下的肉瘤/石钟乳，按离出生点距离排序，近处先成形。
    let mut shell: Vec<([i32; 3], u8, f64)> = Vec::new();
    for x in (cx - bound)..=(cx + bound) {
        for z in (cz - bound)..=(cz + bound) {
            let Some((d,top))=logic::arena_column(arena,layout,x,z)else{continue};
            let ds = (x as f64 - spawn[0]).powi(2) + (z as f64 - spawn[1]).powi(2);
            if d > 0.84 {
                for y in 128..=(top + 2) {
                    shell.push(([x, y, z], bowels_shell_kind(x, z, y), ds));
                }
            } else {
                for y in top..=(top + 2) {
                    shell.push(([x, y, z], bowels_shell_kind(x, z, y), ds));
                }
                // 穹顶向内垂下的短肉刺，增加洞窟轮廓。
                if d < 0.78 && bowels_hash(x, z, 7) % 19 == 0 {
                    shell.push(([x, top - 1, z], 1, ds));
                    if bowels_hash(x, z, 9) % 3 == 0 {
                        shell.push(([x, top - 2, z], 0, ds));
                    }
                }
            }
        }
    }
    shell.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal));
    for (p, k, _) in shell { blocks.push((p, k)); }
    // 四根连接地面与穹顶的血肉支柱（避开中央基座与出生点）。
    for (i,(px,pz)) in [(22i32,30i32),(-6,30),(22,2),(-6,2)].into_iter().enumerate(){
        let [dx,dz]=logic::arena_feature_offset(arena,layout,i as u32);let (px,pz)=(px+dx,pz+dz);
        let top=logic::arena_column(arena,layout,px,pz).map(|(_,t)|t).unwrap_or(136).max(136);
        for x in px..=(px + 1) {
            for z in pz..=(pz + 1) {
                for y in 128..top {
                    let k = match (x + z + y) % 7 { 0 => 1, 1 => 2, 2 => 3, _ => 0 };
                    blocks.push(([x, y, z], k));
                }
            }
        }
    }
    // 穹顶照明：中央与四角嵌入萤石，照亮整座洞窟。
    for (gx, gz) in [(8i32, 16i32), (0, 8), (16, 8), (0, 24), (16, 24), (8, 34), (8, 0)] {
        let top=logic::arena_column(arena,layout,gx,gz).map(|(_,t)|t).unwrap_or(0);
        if top > 0 {
            blocks.push(([gx, top, gz], 4));
        }
    }
    // 地面散落几处原版腐化骨堆作为洞窟地标。
    for (i,(bx,bz)) in [(1i32,20i32),(15,35),(2,33),(15,21)].into_iter().enumerate(){
        let [dx,dz]=logic::arena_feature_offset(arena,layout,10+i as u32);let (bx,bz)=(bx+dx,bz+dz);
        if logic::arena_column(arena,layout,bx,bz).is_some_and(|(d,_)|d<0.84){blocks.push(([bx,128,bz],5));}
    }
    // Peripheral cover is deliberately confined to new layouts; old save geometry stays unchanged.
    blocks.extend(logic::arena_cover_blocks(arena,layout));
    BowelsPlan {blocks:logic::dedup_last(blocks).into_iter().map(|(p,k)|(arena_block(p,arena),k)).collect()}
}

fn bowels_state<'a>(host: &dyn ServerHost, keys: &'a HashMap<String, BlockKey>) -> [Option<BlockState>; 6] {
    [
        palette_state(host, "wither_storm:hardened_flesh_block", keys),
        palette_state(host, "wither_storm:infected_flesh_block", keys),
        palette_state(host, "wither_storm:tainted_flesh_block", keys),
        palette_state(host, "wither_storm:withered_phlegm_block", keys),
        palette_state(host, "minecraft:glowstone", keys),
        palette_state(host, "wither_storm:tainted_bone_pile", keys),
    ]
}

const BOWELS_DONE_MARKER:[i32;3]=[8,125,8];
const PODIUM_DONE_MARKER:[i32;3]=[8,124,8];
fn bowels_marker(host:&dyn ServerHost,level:LevelRef,p:[i32;3])->bool{
    level.block(host,p).map(|k|k.id(host)=="minecraft:glowstone").unwrap_or(false)
}
fn set_bowels_marker(host:&mut dyn ServerHost,level:LevelRef,p:[i32;3]){
    // The flat generator already fills y=0..127 with hardened flesh. Marker positions at
    // y=124/125 are reserved, so accept that native subfloor in addition to air. Never
    // replace any other saved block, and only allow the two reserved positions.
    let arena=arena_at(p.map(|v|v as f64));
    if p!=arena_block(BOWELS_DONE_MARKER,arena)&&p!=arena_block(PODIUM_DONE_MARKER,arena){return}
    if !level.is_loaded(host,p)||!level.block(host,p).map(|k|logic::arena_marker_can_set(&k.id(host))).unwrap_or(false){return}
    let keys=lock(&STRUCT_KEYS).clone();
    if let Some(st)=palette_state(host,"minecraft:glowstone",&keys){let _=level.set_block(host,p,st,BlockUpdateFlags::CLIENTS);}
}
fn process_bowels_plan(host:&mut dyn ServerHost,level:LevelRef,budget:usize,arena:Arena){
    let Some(mut plan)=lock(&BOWELS_PLANS).remove(&arena)else{return};
    let marker=arena_block(BOWELS_DONE_MARKER,arena);
    if bowels_marker(host,level,marker){plan.blocks.clear();}
    if !plan.blocks.is_empty(){
        let keys=lock(&STRUCT_KEYS).clone();
        let states=bowels_state(host,&keys);
        // Bound both inspections and writes; unloaded positions rotate to the back, not stall the queue.
        logic::bounded_retry_queue(&mut plan.blocks,budget,|(p,k)|{
            if !level.is_loaded(host,*p){return false}
            let Some(current)=level.block(host,*p)else{return false};
            if !logic::repair_can_fill(&current.id(host)){return true}
            states[*k as usize].map(|st|level.set_block(host,*p,st,BlockUpdateFlags::CLIENTS).unwrap_or(false)).unwrap_or(false)
        });
    }
    if plan.blocks.is_empty()&&!bowels_marker(host,level,marker){set_bowels_marker(host,level,marker);}
    lock(&BOWELS_PLANS).insert(arena,plan);
}
fn prepare_arena(host:&mut dyn ServerHost,level:LevelRef,arena:Arena,layout:u8){
    place_bowels_podium(host,level,arena);
    if bowels_marker(host,level,arena_block(BOWELS_DONE_MARKER,arena)){
        lock(&BOWELS_PLANS).remove(&arena);return
    }
    let mut plans=lock(&BOWELS_PLANS);
    let first=!plans.contains_key(&arena);
    if first{plans.insert(arena,build_bowels_plan(arena,layout));}
    drop(plans);
    process_bowels_plan(host,level,if first{768}else{256},arena);
}
fn bowels_safety_floor(host: &mut dyn ServerHost, level: LevelRef, x: i32, z: i32) {
    let keys: HashMap<String, BlockKey> = lock(&STRUCT_KEYS).clone();
    let states = bowels_state(host, &keys);
    let Some(state) = states[0] else { return };
    for dx in -1..=1 {
        for dz in -1..=1 {
            for y in 126..=127 {
                let p = [x + dx, y, z + dz];
                if level.is_loaded(host,p)&&level.block(host,p).map(|k|logic::repair_can_fill(&k.id(host))).unwrap_or(false){
                    let _=level.set_block(host,p,state,BlockUpdateFlags::CLIENTS);
                }
            }
        }
    }
}

/// 每 tick 检查：只要玩家在腹腔维度、或腹腔核心/洞口已出现，就铺基座并推进洞窟建造；
/// 同时兜底防止玩家落在尚未建好的地面上方掉进虚空。
fn bowels_ensure(host:&mut dyn ServerHost){
    let mut active=HashMap::new();
    let mut level=None;
    for p in host.players().server_players().to_vec(){
        let e=p.entity();let (Some(l),Some(pos))=(e.level(host),e.position(host))else{continue};
        if l.dimension_id()!=BOWELS_DIM{continue}
        let saved=saved_bowels_return(host,p);
        // Do not confine administrative visitors without an encounter record.
        let a=saved.as_ref().map(|r|r.arena).unwrap_or_else(||arena_at(pos));
        let sp=arena_pos(BOWELS_SPAWN,a);
        let outside=saved.is_some()&&!logic::in_range([sp[0],pos[1],sp[2]],pos,55.0);
        if saved.is_none()&&a!=[0,0]{continue}
        level=Some(l);active.insert(a,saved.as_ref().map(|r|r.layout).unwrap_or(1));
        if pos[1]<126.5||outside{
            if !bowels_marker(host,l,arena_block(BOWELS_DONE_MARKER,a)){
                bowels_safety_floor(host,l,sp[0].floor() as i32,sp[2].floor() as i32);
            }
            if pos[1]<122.0||outside{
                let _=e.teleport_to_level(host,BOWELS_DIM,[sp[0],128.6,sp[2]],None);
                let _=e.set_velocity(host,[0.;3]);let _=e.reset_fall_distance(host);
            }
        }
    }
    if let Some(l)=level{for (&a,&layout) in &active{prepare_arena(host,l,a,layout);}}
    // No unbounded accumulation of geometry plans. Persisted completion marks survive eviction.
    lock(&BOWELS_PLANS).retain(|a,_|active.contains_key(a));
    lock(&PODIUM_READY).retain(|a|active.contains_key(a));
}

fn bowels_tick(host:&mut dyn ServerHost,level:LevelRef,_pos:[f64;3],_stage:u8,storm_id:u32){
    let Some((anchor,uuid,dim))=bowels_opening(host,storm_id)else{return};
    if level.dimension_id()!=dim{return}
    let now=*lock(&TICK_COUNTER);
    if now%20==0{send_particles(host,level,0,anchor,[1.5,1.5,1.5],0.04,18);}
    lock(&BOWELS_PEARLS).retain(|_,p|p.expires>=now);
    lock(&BOWELS_PEARL_PATHS).retain(|_,(_,_,t)|now.saturating_sub(*t)<=4);
    // The rendered giant head is outside the carrier's vanilla collision box.
    // Detect real nearby flying pearls crossing the virtual opening, without inventing a hitbox API.
    let min=anchor.map(|v|v-12.0);let max=anchor.map(|v|v+12.0);
    if let Some(ents)=level.entities_in(host,min,max){
        let players=level.online_players(host).unwrap_or_default();
        for pearl in ents{
            if !pearl.kind(host).map(|k|k.id(host)=="minecraft:ender_pearl").unwrap_or(false){continue}
            let Some(pos)=pearl.position(host)else{continue};
            let Some(puuid)=pearl.uuid(host)else{continue};
            let old=lock(&BOWELS_PEARL_PATHS).insert((storm_id,pearl.id()),(puuid,pos,now));
            let before=old.filter(|(u,_,t)|*u==puuid&&now.saturating_sub(*t)<=4).map(|(_,p,_)|p).unwrap_or(pos);
            if !logic::pearl_crosses_opening(anchor,before,pos){continue}
            let Some(proj)=host.projectile(pearl)else{continue};
            let Some(owner)=proj.owner(host)else{continue};
            let Some(player)=players.iter().copied().find(|p|p.entity().id()==owner.id())else{continue};
            let Some(origin)=owner.position(host)else{continue};
            if bowels_enter(host,player,level,BowelsReturn{pos:origin,dim:dim.clone(),owner:Some(uuid),released:false,owner_chunk:None,arena:[0,0],layout:1}){
                // Vanilla has already consumed the thrown item. Prevent a second ordinary impact.
                if !pearl.discard(host){let _=proj.set_owner(host,None);}
                lock(&BOWELS_PEARLS).remove(&owner.id());
            }
        }
    }
    for p in level.online_players(host).unwrap_or_default(){
        if !sym_player_eligible(host,p,level){continue}
        let e=p.entity();let Some(pos)=e.position(host)else{continue};
        let candidate={lock(&BOWELS_PEARLS).get(&e.id()).cloned()};
        let pearl=candidate.filter(|q|{
            q.storm_uuid==uuid&&q.dimension==dim&&e.uuid(host)==Some(q.player_uuid)&&logic::pearl_entry_confirmed(q.impact,pos,now,q.expires)
        });
        let eye=[pos[0],pos[1]+1.0,pos[2]];
        if pearl.is_none()&&!logic::bowels_entry_near(anchor,eye){continue}
        let origin=pearl.as_ref().map(|q|q.origin).unwrap_or(pos);
        let r=BowelsReturn{pos:origin,dim:dim.clone(),owner:Some(uuid),released:false,owner_chunk:None,arena:[0,0],layout:1};
        if bowels_enter(host,p,level,r){lock(&BOWELS_PEARLS).remove(&e.id());}
    }
}
fn tick_bowels_players(host:&mut dyn ServerHost,age:u64){
    let ids:Vec<_>=lock(&STORMS).iter().filter(|(_,s)|s.stage>=15&&!s.dying&&!s.lethal_pending).map(|(&id,_)|id).collect();
    let alive:Vec<_>=ids.iter().filter_map(|id|host.entity(*id).and_then(|e|e.uuid(host))).collect();
    let players=host.players().server_players().to_vec();
    let online:Vec<_>=players.iter().map(|p|p.entity().id()).collect();
    lock(&BOWELS_RETURN).retain(|id,_|online.contains(id));
    for p in players{
        let ent=p.entity();
        let Some(r)=saved_bowels_return(host,p) else{lock(&BOWELS_RETURN).remove(&ent.id());continue};
        let Some(bl)=ent.level(host).filter(|l|l.dimension_id()==BOWELS_DIM)else{
            lock(&BOWELS_RETURN).remove(&ent.id());let _=save_bowels_return(host,p,None);continue
        };
        let active=r.owner.map(|u|alive.contains(&u)).unwrap_or(!alive.is_empty());
        let released=r.released||r.owner.map(|u|lock(&BOWELS_RELEASED).contains(&u)).unwrap_or(false);
        let missing={let mut m=lock(&BOWELS_RETURN);let e=m.entry(ent.id()).or_insert((r.clone(),0));
            if active||e.0.owner!=r.owner||e.0.dim!=r.dim||e.0.pos!=r.pos{e.1=0}else{e.1=e.1.saturating_add(20);}
            e.0=r.clone();e.1};
        if logic::bowels_should_return(released,active,missing){
            let _=bowels_return_player(host,p,&r);continue
        }
        if !sym_player_eligible(host,p,bl){continue}
        if let Some(living)=host.living(ent){
            if let Some(k)=host.effect_key("minecraft:darkness"){let _=living.add_effect(host,&ActiveEffect::new(k,120,0,false,false,false));}
            if let Some(k)=host.effect_key("minecraft:nausea"){let _=living.add_effect(host,&ActiveEffect::new(k,120,0,false,false,false));}
        }
        let bp=ent.position(host).unwrap_or(arena_pos(BOWELS_SPAWN,r.arena));
        if age%60==0{play_sound(host,bl,"wither_storm:bowels_loop",[bp[0],bp[1]+1.0,bp[2]],2.2,1.0);}
        if age%120==0{play_sound(host,bl,"wither_storm:bowels_tremble",[bp[0],bp[1]+1.0,bp[2]],2.6,0.9);}
        if age%40==0{play_sound(host,bl,"wither_storm:bowels_mood",[bp[0],bp[1]+1.0,bp[2]],1.8,1.0);let _=ent.hurt(host,"minecraft:wither",1.5,None,None);}
    }
}

// ===== 腐化（tainting）：风暴经过的地表逐格转成原版腐化方块 =====
// 原版用 52 条 tainting 数据映射（石/土/沙/圆石/木板/原木/树叶/玻璃/南瓜/蘑菇/砂岩/火把）。
// 这里把常用方块归成 14 类，注册期缓存目标方块 key，运行时直接写 BlockState。
static TAINT_KEYS: LazyLock<Mutex<HashMap<&'static str, BlockKey>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static STRUCT_KEYS: LazyLock<Mutex<HashMap<String, BlockKey>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static PODIUM_READY:LazyLock<Mutex<std::collections::HashSet<Arena>>>=LazyLock::new(||Mutex::new(std::collections::HashSet::new()));
static TAINT_RNG: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0x2545F4914F6CDD1D);

fn taint_rand() -> u64 {
    let mut y = TAINT_RNG.load(std::sync::atomic::Ordering::Relaxed);
    y ^= y << 13;
    y ^= y >> 7;
    y ^= y << 17;
    TAINT_RNG.store(y, std::sync::atomic::Ordering::Relaxed);
    y
}

fn tainted_state(kind: &'static str) -> Option<BlockState> {
    let key = *lock(&TAINT_KEYS).get(kind)?;
    Some(BlockState::from(BlockStateRecord::new(key, 0)))
}

/// 原版方块 → 腐化类别的映射（按原版 tainting/block 数据归纳）。
fn taint_kind(name: &str) -> Option<&'static str> {
    let n = name.strip_prefix("minecraft:").unwrap_or(name);
    if n.ends_with("_planks") { return Some("planks"); }
    if n.ends_with("_log") || n.ends_with("_wood") || n.ends_with("_stem") || n.ends_with("_hyphae") {
        return Some("log");
    }
    if n.ends_with("_leaves") { return Some("leaves"); }
    if n.ends_with("_sandstone") { return Some("sandstone"); }
    Some(match n {
        "stone" | "granite" | "diorite" | "andesite" | "deepslate" | "cobbled_deepslate" | "tuff"
        | "calcite" | "stone_bricks" | "smooth_stone" | "gravel" | "basalt" | "blackstone"
        | "dripstone_block" | "pointed_dripstone" => "stone",
        "dirt" | "grass_block" | "podzol" | "coarse_dirt" | "rooted_dirt" | "mud" | "mycelium"
        | "farmland" | "dirt_path" | "snow_block" | "moss_block" => "dirt",
        "sand" | "red_sand" | "suspicious_sand" => "sand",
        "cobblestone" | "mossy_cobblestone" | "cobblestone_slab" | "cobblestone_stairs"
        | "cobblestone_wall" => "cobblestone",
        "glass" | "glass_pane" => "glass",
        "pumpkin" => "pumpkin",
        "carved_pumpkin" => "carved_pumpkin",
        "jack_o_lantern" => "jack_o_lantern",
        "sandstone" | "cut_sandstone" | "chiseled_sandstone" | "smooth_sandstone" => "sandstone",
        "brown_mushroom" | "red_mushroom" | "brown_mushroom_block" | "red_mushroom_block" => "mushroom",
        "torch" | "wall_torch" => "torch",
        _ => return None,
    })
}

fn taint_one(host: &mut dyn ServerHost, level: LevelRef, p: [i32; 3]) -> bool {
    let Some(key) = level.block(host, p) else { return false };
    let name = key.id(host);
    let Some(kind) = taint_kind(&name) else { return false };
    let Some(state) = tainted_state(kind) else { return false };
    level.set_block(host, p, state, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS).unwrap_or(false)
}

/// 腐化风暴周围的地表：每 10 tick 采样一批柱状位置，找到第一块固体后向下腐化 1-3 格。
fn taint_around(host: &mut dyn ServerHost, level: LevelRef, pos: [f64; 3], stage: u8, storm_id: u32) {
    if stage < 2 { return; }
    // 没人在附近看就别刷腐化：腐化是观赏性效果，无观察者时跳过以省 CPU。
    let watched = level.online_players(host).map(|ps| {
        ps.iter().any(|p| {
            p.entity().position(host).map(|pp| {
                let (dx, dz) = (pp[0] - pos[0], pp[2] - pos[2]);
                dx * dx + dz * dz < 96.0 * 96.0
            }).unwrap_or(false)
        })
    }).unwrap_or(false);
    if !watched { return; }
    let radius = (14.0 + stage as f64 * 4.0).min(64.0);
    let samples = (12 + stage as u32 * 2).min(44);
    let cx = pos[0].floor() as i32;
    let cy = pos[1].floor() as i32;
    let cz = pos[2].floor() as i32;
    let gy = lock(&GROUND_CACHE).get(&storm_id).map(|(_, y)| *y).filter(|&y|y>=-64).unwrap_or(cy);
    let scan_top = (cy + 8).min(gy + 20).min(318);
    let scan_bottom = (gy - 30).max(-64);
    for _ in 0..samples {
        let r = taint_rand();
        let ang = (r & 0xFFFF) as f64 / 65535.0 * std::f64::consts::TAU;
        let dist = ((r >> 20) & 0xFFFF) as f64 / 65535.0 * radius;
        let x = cx + (ang.cos() * dist).round() as i32;
        let z = cz + (ang.sin() * dist).round() as i32;
        let top = column_top_solid(host, level, x, scan_top, z, false);
        let mut hit = false;
        if top > -64 && top >= scan_bottom {
            let y = top;
            if let Some(key) = level.block(host, [x, y, z]) {
                let name = key.id(host);
                if !(name.contains("water") || name.contains("lava") || name.contains("bedrock")
                    || name.contains("barrier") || name.contains("wither_storm:")) {
                    // 首块固体及其下面 1-2 格（同一类才继续），形成有厚度的腐化层。
                    for dy in 0..3 {
                        if !taint_one(host, level, [x, y - dy, z]) {
                            break;
                        }
                    }
                    hit = true;
                }
            }
        }
        let _ = hit;
    }
}

/// `/witherstorm taint`：以玩家为中心强制腐化一片区域，用于调试与演示。
fn taint_manual(host: &mut dyn ServerHost, radius: i32) {
    let Some(player) = host.players().server_players().first().copied() else { return };
    let (Some(pp), Some(level)) = (player.entity().position(host), player.entity().level(host)) else { return };
    let cx = pp[0].floor() as i32;
    let cy = pp[1].floor() as i32;
    let cz = pp[2].floor() as i32;
    let mut n = 0;
    for dx in -radius..=radius {
        for dz in -radius..=radius {
            if dx * dx + dz * dz > radius * radius { continue; }
            for y in (cy - 12)..=(cy + 12) {
                if taint_one(host, level, [cx + dx, y, cz + dz]) { n += 1; }
            }
        }
    }
    let _ = host.commands().feedback(Text::literal(format!("已腐化 {n} 个方块（半径 {radius}）")));
    play_block_sound(host, level, "wither_storm:wither_storm_ambient", pp, 3.0, 1.0);
}

/// 结构方块表的方块状态：用方块自己的默认状态（`Block.defaultBlockState`），
/// 不能拿 ordinal 0——带 `waterlogged` 的方块排列里第一项可能就是 waterlogged=true，
/// 铺下去整屋都会变成水源。
fn default_state(host: &dyn ServerHost, key: BlockKey) -> BlockState {
    host.block_state_default(key)
        .unwrap_or_else(|| BlockState::from(BlockStateRecord::new(key, 0)))
}

/// 在 Compound 里按字符串键取值（JavaString 是 UTF-16，不在 mod 导出面里）。
fn comp_get<'a>(c: &'a Compound, key: &str) -> Option<&'a Tag> {
    c.iter().find(|(k, _)| k.to_string_lossy() == key).map(|(_, v)| v)
}

fn comp_int(c: &Compound, key: &str) -> Option<i32> {
    match comp_get(c, key)? {
        Tag::Int(v) => Some(*v),
        _ => None,
    }
}

fn comp_remove(c: &mut Compound, key: &str) -> Option<Tag> {
    let found = c.keys().find(|k| k.to_string_lossy() == key).cloned();
    found.and_then(|k| c.remove(&k))
}

/// 玩家存档里记着的小屋：(屋心, 结构原点, 维度, 标记方块坐标)。放在 `PlayerPersisted` 子 compound 里，
/// 死亡重生/首次离开末地时也会跟着走。
fn read_saved_hut(host: &dyn ServerHost, p: PlayerRef) -> Option<([i32; 3], [i32; 3], String, [i32; 3])> {
    let data = p.persistent_data(host)?;
    let Tag::Compound(persisted) = comp_get(&data, "PlayerPersisted")? else { return None };
    let Tag::Compound(hut) = comp_get(persisted, HUT_SAVE_KEY)? else { return None };
    let Tag::String(dim) = comp_get(hut, "dim")? else { return None };
    Some((
        [comp_int(hut, "cx")?, comp_int(hut, "cy")?, comp_int(hut, "cz")?],
        [comp_int(hut, "ox")?, comp_int(hut, "oy")?, comp_int(hut, "oz")?],
        dim.to_string_lossy(),
        [comp_int(hut, "mx")?, comp_int(hut, "my")?, comp_int(hut, "mz")?],
    ))
}

/// 把小屋位置写进玩家持久化数据（保留 PlayerPersisted 里其它键）。
fn write_saved_hut(host: &mut dyn ServerHost, p: PlayerRef, center: [i32; 3], origin: [i32; 3], dim: &str, mark: Option<[i32; 3]>) {
    let mut data = p.persistent_data(host).unwrap_or_default();
    let mut persisted = match comp_remove(&mut data, "PlayerPersisted") {
        Some(Tag::Compound(c)) => c,
        _ => Compound::new(),
    };
    let mut hut = Compound::new();
    hut.insert("cx".into(), Tag::Int(center[0]));
    hut.insert("cy".into(), Tag::Int(center[1]));
    hut.insert("cz".into(), Tag::Int(center[2]));
    hut.insert("ox".into(), Tag::Int(origin[0]));
    hut.insert("oy".into(), Tag::Int(origin[1]));
    hut.insert("oz".into(), Tag::Int(origin[2]));
    let m = mark.unwrap_or([origin[0] + 6, origin[1] + 1, origin[2] + 6]);
    hut.insert("mx".into(), Tag::Int(m[0]));
    hut.insert("my".into(), Tag::Int(m[1]));
    hut.insert("mz".into(), Tag::Int(m[2]));
    hut.insert("dim".into(), Tag::String(dim.into()));
    persisted.insert(HUT_SAVE_KEY.into(), Tag::Compound(hut));
    data.insert("PlayerPersisted".into(), Tag::Compound(persisted));
    let _ = p.set_persistent_data(host, data);
}

/// 小屋还在原地：模板里那块命令方块还在（各变体位置不同，所以按 build 时记下的坐标查）。
fn hut_intact(host: &dyn ServerHost, level: LevelRef, mark: [i32; 3]) -> bool {
    match level.block(host, mark) {
        Some(key) => key.id(host).ends_with("command_block"),
        None => false,
    }
}

fn is_command_block_id(n: &str) -> bool {
    n == "minecraft:command_block" || n == "minecraft:repeating_command_block" || n == "minecraft:chain_command_block"
}
fn is_summon_base_id(n: &str) -> bool {
    n == "minecraft:soul_sand" || n == "minecraft:soul_soil"
}
fn is_wither_skull_id(n: &str) -> bool {
    n.ends_with("wither_skeleton_skull") || n.ends_with("wither_skeleton_wall_skull")
}
fn is_air_id(n: &str) -> bool {
    n == "minecraft:air" || n == "minecraft:cave_air" || n == "minecraft:void_air"
}
fn block_is(host: &dyn ServerHost, level: LevelRef, p: [i32; 3], f: fn(&str) -> bool) -> bool {
    level.block(host, p).map(|k| f(&k.id(host))).unwrap_or(false)
}

/// 原版祭坛召唤（CWSM `WitherStormPatternChecker`）：
/// 玩家把凋灵骷髅头放到 `^^^ / #$# / ~#~` 祭坛的最后一个空位（顶排中间或两侧）时，
/// 清空 3×3 图案，在底排中间魂土上方生成凋零风暴并广播命令方块激活音效。
fn try_altar_summon(host: &mut dyn ServerHost, level: LevelRef, dimension: &str, skull_pos: [i32; 3], placer: PlayerRef) -> bool {
    let mut found: Option<([i32; 3], [i32; 3], bool)> = None; // (命令方块, 顶排中心, 是否沿 X)
    'outer: for axis_x in [true, false] {
        let (ux, uz) = if axis_x { (1, 0) } else { (0, 1) };
        for d in [-1i32, 0, 1] {
            // 落点骷髅是顶排三格中的第 d 格，反推顶排中心 t
            let t = [skull_pos[0] - d * ux, skull_pos[1], skull_pos[2] - d * uz];
            let c = [t[0], t[1] - 1, t[2]];
            if !block_is(host, level, c, is_command_block_id) { continue; }
            let mut ok = true;
            // 顶排 ^^^：三只凋灵骷髅头（落点那格马上会被放下，当作已有）
            for k in [-1i32, 0, 1] {
                let q = [t[0] + k * ux, t[1], t[2] + k * uz];
                if q == skull_pos { continue; }
                if !block_is(host, level, q, is_wither_skull_id) { ok = false; break; }
            }
            // 中排 #$#：命令方块两侧是魂土/魂沙
            if ok {
                for k in [-1i32, 1] {
                    if !block_is(host, level, [c[0] + k * ux, c[1], c[2] + k * uz], is_summon_base_id) { ok = false; break; }
                }
            }
            // 底排 ~#~：中间魂土/魂沙，两侧空气
            if ok && !block_is(host, level, [c[0], c[1] - 1, c[2]], is_summon_base_id) { ok = false; }
            if ok {
                for k in [-1i32, 1] {
                    if !block_is(host, level, [c[0] + k * ux, c[1] - 1, c[2] + k * uz], is_air_id) { ok = false; break; }
                }
            }
            if ok { found = Some((c, t, axis_x)); break 'outer; }
        }
    }
    let Some((c, t, axis_x)) = found else { return false };
    let (ux, uz) = if axis_x { (1, 0) } else { (0, 1) };
    // 清空 3×3 图案（落点骷髅还没写入，放下一 tick 清单里清，同时消耗玩家手里的头颅）。
    for row in 0..3 {
        for k in [-1i32, 0, 1] {
            let q = [t[0] + k * ux, t[1] - row, t[2] + k * uz];
            if q == skull_pos { continue; }
            let _ = level.remove_block(host, q, true);
            send_particles(host, level, 1, [q[0] as f64 + 0.5, q[1] as f64 + 0.5, q[2] as f64 + 0.5], [0.25, 0.25, 0.25], 0.1, 8);
        }
    }
    lock(&PENDING_ALTAR_CLEAR).push((dimension.to_string(), skull_pos));
    // 用的是自动生成那座小屋的祭坛：小屋已经用掉，重进世界也不再重建。
    if *lock(&HUT_MARK) == Some(c) {
        *lock(&HUT) = None;
        HUT_SEALED.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    // 原版在底排中间魂土上方 0.55 格生成风暴本体。
    let spawn_pos = [c[0] as f64 + 0.5, (c[1] - 1) as f64 + 0.55, c[2] as f64 + 0.5];
    play_sound(host, level, "wither_storm:command_block_activates", spawn_pos, 4.0, 1.0);
    let players: Vec<PlayerRef> = level.online_players(host).unwrap_or_default();
    let mut nbt = Compound::new();
    nbt.insert("CustomName".into(), text_component("凋零风暴"));
    nbt.insert("Tags".into(), Tag::List(vec![
        Tag::String("wither_storm".into()),
        Tag::String("ws_stage_0".into()),
    ]));
    nbt.insert("NoAI".into(), Tag::Byte(1));
    nbt.insert("NoGravity".into(), Tag::Byte(1));
    nbt.insert("Invulnerable".into(), Tag::Byte(0));
    nbt.insert("PersistenceRequired".into(), Tag::Byte(1));
    nbt.insert("Silent".into(), Tag::Byte(1));
    nbt.insert("Health".into(), Tag::Float(BASE_HEALTH.to_bits()));
    let mut attr = Compound::new();
    attr.insert("id".into(), Tag::String("minecraft:max_health".into()));
    attr.insert("base".into(), Tag::Double((BASE_HEALTH as f64).to_bits()));
    attr.insert("modifiers".into(), Tag::List(vec![]));
    let mut follow = Compound::new();
    follow.insert("id".into(), Tag::String("minecraft:follow_range".into()));
    follow.insert("base".into(), Tag::Double(0.0f64.to_bits()));
    follow.insert("modifiers".into(), Tag::List(vec![]));
    nbt.insert("Attributes".into(), Tag::List(vec![Tag::Compound(attr), Tag::Compound(follow)]));
    let Some(id) = host.summon(dimension, "wither_storm:wither_storm", spawn_pos, nbt) else { return true };
    if let Some(ent) = host.entity(id) {
        let _ = ent.set_render_bounding_box(host, Some(logic::storm_render_bounds()));
        if let Some(living) = host.living(ent) {
            let _ = living.set_attribute_base(host, "minecraft:max_health", BASE_HEALTH as f64);
            let _ = living.set_health(host, 1.0);
        }
    }
    let bar_id = format!("wither_storm:bar_{id}");
    let bar_players: Vec<PlayerRef> = if players.is_empty() { vec![placer] } else { players };
    setup_boss_bar(host, &bar_id, 0, &bar_players);
    lock(&STORMS).insert(
        id,
        ServerStorm { stage: 0, age: 0, bar_id, last_hp: 1.0, dimension: dimension.to_string(), look_yaw: 0.0, look_pitch: 0.0, consumed: 0, tagged_consumed: 0, final_torn: false, dying: false, death_ticks: 0, recovery_ticks: 0, resummon_grace: 0, lethal_pending: false, core_id: None, hurt: 0, core_hp: 0.0, head_roar: [0;3], next_roar: 120, head_bite: [0;3], eat_anim: 0, evolve_anim: 0, vx: 0.0, vy: 0.0, vz: 0.0, target_id: None, last_target_pos: None, head_rays: [None;3], beam_contacts:Vec::new(), head_ray_stage: 255, chase: chase::Chase::new(0), hole_open: false, hole_timer: 0, hole_need: 0, shot_cd: 20, head_injury: [0; 3], head_hits: [0; 3], head_need: [0; 3], head_atk_cd: [0; 3], head_roar_cd: server_config::initial_roar_cooldowns(server_config::current(),id as u64), pickup_cd: [0; 3], shake: 0 },
    );
    lock(&CLIENT_STORMS).insert(id, ClientStorm::default());
    sync_stage(host, id, 0, level);
    true
}

/// 下一 tick 清掉祭坛召唤时放下的那只骷髅（此时它已被原版放置，顺带消耗了玩家的头颅）。
fn process_altar_cleanup(host: &mut dyn ServerHost) {
    let list: Vec<(String, [i32; 3])> = {
        let mut q = lock(&PENDING_ALTAR_CLEAR);
        if q.is_empty() { return; }
        std::mem::take(&mut *q)
    };
    for (dim, pos) in list {
        let level = {
            let players = host.players();
            let mut lv = None;
            for p in players.server_players() {
                if p.dimension(host).map(|d| d.to_string()).as_deref() == Some(dim.as_str()) {
                    lv = p.entity().level(host);
                    break;
                }
            }
            lv
        };
        let Some(level) = level else {
            lock(&PENDING_ALTAR_CLEAR).push((dim, pos));
            continue;
        };
        if block_is(host, level, pos, is_wither_skull_id) {
            let _ = level.remove_block(host, pos, true);
            send_particles(host, level, 1, [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5], [0.25, 0.25, 0.25], 0.1, 8);
        }
    }
}

/// 调色板状态串（`name[k=v,...]`）转 BlockState：走原版 NBT 读状态（容错保留合法属性，
/// 未知/非法属性回落默认值），读不出来再退回该方块的默认状态。
fn palette_state(host: &dyn ServerHost, spec: &str, keys: &HashMap<String, BlockKey>) -> Option<BlockState> {
    let (base, props) = match spec.find('[') {
        Some(i) if spec.ends_with(']') => (&spec[..i], Some(&spec[i + 1..spec.len() - 1])),
        _ => (spec, None),
    };
    if let Some(inner) = props {
        let mut props_nbt = Compound::new();
        for pair in inner.split(',') {
            if let Some((k, v)) = pair.split_once('=') {
                props_nbt.insert(k.into(), Tag::String(v.into()));
            }
        }
        let mut nbt = Compound::new();
        nbt.insert("Name".into(), Tag::String(base.into()));
        nbt.insert("Properties".into(), Tag::Compound(props_nbt));
        if let Some(state) = host.block_state_from_nbt(&nbt) {
            return Some(state);
        }
    }
    let key = keys.get(base).copied()?;
    Some(default_state(host, key))
}

/// 把一张结构方块表铺到 `origin`（表的 (0,0,0) 对齐到 origin），只发客户端更新。
fn place_table(
    host: &mut dyn ServerHost,
    level: LevelRef,
    origin: [i32; 3],
    blocks: &[[i16; 4]],
    palette: &[&str],
) -> u32 {
    let keys: HashMap<String, BlockKey> = lock(&STRUCT_KEYS).clone();
    let mut placed = 0;
    for b in blocks {
        let Some(spec) = palette.get(b[3] as usize) else { continue };
        let Some(state) = palette_state(host, spec, &keys) else { continue };
        let p = [origin[0] + b[0] as i32, origin[1] + b[1] as i32, origin[2] + b[2] as i32];
        if level.set_block(host, p, state, BlockUpdateFlags::CLIENTS).unwrap_or(false) {
            placed += 1;
        }
    }
    placed
}

/// 只在风暴脚下铺平台的“地面那一层”（模板 y<=2 的方块），
/// 不把小屋的墙和屋顶盖到风暴头上——那正是之前模型被埋掉的原因。
fn place_platform_floor(host: &mut dyn ServerHost, level: LevelRef, pos: [f64; 3]) {
    let (blocks, palette, size) = platform_for_biome(host, level, pos);
    let cx = pos[0].floor() as i32;
    let cy = pos[1].floor() as i32 - 1;
    let cz = pos[2].floor() as i32;
    let origin = [cx - size[0] / 2, cy, cz - size[2] / 2];
    let keys: HashMap<String, BlockKey> = lock(&STRUCT_KEYS).clone();
    for b in blocks {
        if b[1] > 2 { continue; }
        let Some(spec) = palette.get(b[3] as usize) else { continue };
        let Some(state) = palette_state(host, spec, &keys) else { continue };
        let p = [origin[0] + b[0] as i32, origin[1] + b[1] as i32, origin[2] + b[2] as i32];
        let _ = level.set_block(host, p, state, BlockUpdateFlags::CLIENTS);
    }
}

/// 从 `from` 往下找第一块地面（跳过空气/水/岩浆/水生植物/冰/树叶），用于把小屋摆在地表。
fn surface_y(host: &dyn ServerHost, level: LevelRef, x: i32, z: i32, from: i32) -> Option<i32> {
    // 只认玩家脚边这一层附近的地面，别把海底/洞底当成地表。
    for y in (from - 18..=from + 20).rev() {
        let Some(key) = level.block(host, [x, y, z]) else { continue };
        let name = key.id(host);
        if name.ends_with("air")
            || name == "minecraft:water" || name == "minecraft:lava" || name == "minecraft:bubble_column"
            || name.contains("ice")
            || name == "minecraft:seagrass" || name == "minecraft:tall_seagrass"
            || name == "minecraft:kelp" || name == "minecraft:kelp_plant"
            || name.ends_with("_leaves") || name == "minecraft:vine"
            || name.ends_with("_log") || name.ends_with("_wood") || name.ends_with("_stem")
            || name == "minecraft:bamboo_block"
        {
            continue;
        }
        return Some(y);
    }
    None
}

/// `(x, gy, z)` 这一柱是不是“干地”：地面往上的三层里不能有水/岩浆/冰/水生植物。
fn column_dry(host: &dyn ServerHost, level: LevelRef, x: i32, gy: i32, z: i32) -> bool {
    for dy in 1..=3 {
        let Some(k) = level.block(host, [x, gy + dy, z]) else { return false };
        let n = k.id(host);
        if n == "minecraft:water" || n == "minecraft:lava" || n.contains("ice")
            || n == "minecraft:bubble_column"
            || n == "minecraft:seagrass" || n == "minecraft:tall_seagrass"
            || n == "minecraft:kelp" || n == "minecraft:kelp_plant"
            || n.ends_with("_leaves")
        {
            return false;
        }
    }
    true
}

/// 让风暴从小屋里破壳：以屋心为中轴掏空屋身与屋顶，屋基与四角残墙保留。
fn carve_hut(host: &mut dyn ServerHost, level: LevelRef, feet: [i32; 3]) {
    let floor_y = feet[1] - 1;
    for dx in -6..=6i32 {
        for dz in -6..=6i32 {
            if dx * dx + dz * dz > 42 { continue; }
            for dy in 1..=18i32 {
                let bp = [feet[0] + dx, floor_y + dy, feet[2] + dz];
                let Some(key) = level.block(host, bp) else { continue };
                let name = key.id(host);
                if name.ends_with("air") || name == "minecraft:bedrock" || name == "minecraft:barrier" {
                    continue;
                }
                let _ = level.remove_block(host, bp, true);
            }
        }
    }
}

/// 原版 storm_spawn_platform：启动分 tick 任务，逐 tick 检测地形、清障并放置小屋。
fn place_storm_hut(host: &mut dyn ServerHost, level: LevelRef, feet: [f64; 3], dimension: &str, player: PlayerRef) -> bool {
    if lock(&HUT_JOB).is_some() { return false; }
    let storm_pos: Vec<[f64; 3]> = {
        let ids: Vec<u32> = lock(&STORMS).keys().copied().collect();
        ids.into_iter()
            .filter_map(|id| host.entity(id).and_then(|e| e.position(host)))
            .collect()
    };
    let (blocks, palette, size) = platform_for_biome(host, level, feet);
    let budget = 32u32;
    *lock(&HUT_JOB) = Some(HutJob {
        player,
        dim: dimension.to_string(),
        feet,
        fx: feet[0].floor() as i32,
        fy: feet[1].floor() as i32,
        fz: feet[2].floor() as i32,
        blocks, palette, size, storm_pos,
        phase: 0, candidate: 0, fallback: None, origin: [0; 3],
        cursor: 0, total: 0, budget, ops: 0, placed: 0, mark: None, center: [0; 3], stall: 0,
    });
    {
        let mut d = lock(&DIAG);
        if d.hut_start_tick.is_none() { d.hut_start_tick = Some(*lock(&TICK_COUNTER) as u64); }
    }
    true
}

/// 推进小屋分 tick 任务：每 tick 最多处理 budget 个方块，按实际完成量动态升降预算（8..=96）。
fn progress_storm_hut(host: &mut dyn ServerHost) -> Option<HutResult> {
    let mut job = lock(&HUT_JOB).take()?;
    let Some(level) = job.player.entity().level(host) else { return None };
    if job.player.dimension(host).map(|d| d.to_string()).as_deref() != Some(job.dim.as_str()) {
        // 玩家切维度/退出世界：放弃任务，不写存档标记。
        return None;
    }
    let before = (job.phase, job.candidate, job.cursor);
    let candidates: [(i32, i32); 16] = [
        (26, 0), (-26, 0), (0, 26), (0, -26),
        (40, 22), (-40, 22), (40, -22), (-40, -22),
        (56, 0), (-56, 0), (0, 56), (0, -56),
        (64, 40), (-64, 40), (64, -40), (-64, -40),
    ];
    let mut finished: Option<HutResult> = None;
    let mut keep = true;
    loop {
        match job.phase {
            0 => {
                if job.candidate >= candidates.len() {
                    if let Some(origin) = job.fallback.take() {
                        job.origin = origin;
                        job.phase = 1;
                        job.cursor = 0;
                        job.total = ((job.size[0] + 2).max(1) * (job.size[2] + 2).max(1) * 20) as usize;
                        job.ops = 0;
                        continue;
                    }
                    finished = Some(HutResult { center: job.center, origin: job.origin, dim: job.dim.clone(), mark: job.mark, placed: 0 });
                    keep = false;
                    break;
                }
                let (ox, oz) = candidates[job.candidate];
                job.candidate += 1;
                let bx = job.fx + ox;
                let bz = job.fz + oz;
                if job.storm_pos.iter().any(|p| (p[0] - bx as f64).abs() < 40.0 && (p[2] - bz as f64).abs() < 40.0) {
                    continue;
                }
                // 不强制加载区块：中心/四角任一区块未加载就换下一个候选点。
                let sx = job.size[0] / 2; let sz = job.size[2] / 2;
                let probe = [[bx, job.fy, bz], [bx + sx, job.fy, bz + sz], [bx - sx, job.fy, bz - sz],
                             [bx + sx, job.fy, bz - sz], [bx - sx, job.fy, bz + sz]];
                if probe.iter().any(|p| !level.is_loaded(host, *p)) { continue; }
                let Some(gy) = surface_y(host, level, bx, bz, job.fy) else { continue };
                if !column_dry(host, level, bx, gy, bz) { continue; }
                let mut hs: Vec<i32> = Vec::new();
                let mut corners_dry = true;
                for (dx, dz) in [(0, 0), (sx, sz), (-sx, -sz), (sx, -sz), (-sx, sz)] {
                    if let Some(h) = surface_y(host, level, bx + dx, bz + dz, job.fy) {
                        if !column_dry(host, level, bx + dx, h, bz + dz) { corners_dry = false; }
                        hs.push(h);
                    }
                }
                if hs.is_empty() || !corners_dry { continue; }
                let flat = hs.iter().max().unwrap() - hs.iter().min().unwrap() <= 4;
                let origin = [bx - sx, gy, bz - sz];
                if flat {
                    job.origin = origin;
                    job.phase = 1;
                    job.cursor = 0;
                    job.total = ((job.size[0] + 2).max(1) * (job.size[2] + 2).max(1) * 20) as usize;
                    job.ops = 0;
                } else if job.fallback.is_none() {
                    job.fallback = Some(origin);
                }
                // 每 tick 只检测一个候选点，避免卡服。
                break;
            }
            1 => {
                let w = (job.size[0] + 2).max(1);
                let dpt = (job.size[2] + 2).max(1);
                while (job.ops < job.budget) && (job.cursor < job.total) {
                    let i = job.cursor;
                    job.cursor += 1;
                    let dx = (i % w as usize) as i32 - 1;
                    let t = i / w as usize;
                    let dz = (t % dpt as usize) as i32 - 1;
                    let dy = (t / dpt as usize) as i32 + 1;
                    let bp = [job.origin[0] + dx, job.origin[1] + dy, job.origin[2] + dz];
                    if !level.is_loaded(host, bp) { job.cursor = i; break; }
                    job.ops += 1;
                    let Some(key) = level.block(host, bp) else { continue };
                    let name = key.id(host);
                    if name.ends_with("air") || name == "minecraft:bedrock" || name == "minecraft:barrier" { continue; }
                    let _ = level.remove_block(host, bp, true);
                }
                if job.cursor >= job.total {
                    job.phase = 2;
                    job.cursor = 0;
                    job.ops = 0;
                    break;
                }
                // 达到预算说明本 tick 已饱和：轻微降速；未饱和则回升。
                if job.ops >= job.budget { job.budget = (job.budget * 3 / 4).max(8); }
                else { job.budget = (job.budget + 8).min(96); }
                break;
            }
            2 => {
                let keys: HashMap<String, BlockKey> = lock(&STRUCT_KEYS).clone();
                let mut blocked = false;
                while (job.ops < job.budget) && (job.cursor < job.blocks.len()) {
                    let idx = job.cursor;
                    job.cursor += 1;
                    let b = job.blocks[idx];
                    let bp = [job.origin[0] + b[0] as i32, job.origin[1] + b[1] as i32, job.origin[2] + b[2] as i32];
                    if !level.is_loaded(host, bp) { blocked = true; job.cursor = idx; break; }
                    job.ops += 1;
                    let Some(spec) = job.palette.get(b[3] as usize) else { continue };
                    let Some(state) = palette_state(host, spec, &keys) else { continue };
                    if level.set_block(host, bp, state, BlockUpdateFlags::CLIENTS).unwrap_or(false) {
                        job.placed += 1;
                    }
                }
                if blocked { break; }
                if job.cursor >= job.blocks.len() {
                    let center = [job.origin[0] + job.size[0] / 2, job.origin[1] + 1, job.origin[2] + job.size[2] / 2];
                    let mark = job.blocks.iter().find_map(|b| {
                        let spec = job.palette.get(b[3] as usize)?;
                        let name = spec.split('[').next().unwrap_or(spec);
                        name.ends_with("command_block")
                            .then_some([job.origin[0] + b[0] as i32, job.origin[1] + b[1] as i32, job.origin[2] + b[2] as i32])
                    });
                    job.center = center;
                    job.mark = mark;
                    if job.placed > 0 {
                        let mut hut = lock(&HUT);
                        let mut mk = lock(&HUT_MARK);
                        *hut = Some((center, job.origin, job.dim.clone()));
                        *mk = mark;
                    }
                    finished = Some(HutResult { center, origin: job.origin, dim: job.dim.clone(), mark, placed: job.placed });
                    keep = false;
                    break;
                }
                if job.ops >= job.budget { job.budget = (job.budget * 3 / 4).max(8); }
                else { job.budget = (job.budget + 8).min(96); }
                break;
            }
            _ => { keep = false; break; }
        }
    }
    if keep {
        // 长时间完全无进展（区块始终未加载/玩家走远）则放弃本次任务，之后可重试。
        if (job.phase, job.candidate, job.cursor) == before { job.stall = job.stall.saturating_add(1); }
        else { job.stall = 0; }
        if job.stall > 1200 { keep = false; }
    }
    if keep { *lock(&HUT_JOB) = Some(job); }
    finished
}

/// 按当地生物群系选原版对应的召唤平台变体。
fn platform_for_biome(host: &dyn ServerHost, level: LevelRef, pos: [f64; 3]) -> (&'static [[i16; 4]], &'static [&'static str], [i32; 3]) {
    let p = [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32];
    let biome = level.biome_at(host, p).unwrap_or_default();
    let short = biome.strip_prefix("minecraft:").unwrap_or(&biome);
    match short {
        "desert" | "badlands" | "eroded_badlands" | "wooded_badlands" => {
            (&PLATFORM_DESERT_BLOCKS, &PLATFORM_DESERT_PALETTE, PLATFORM_DESERT_SIZE)
        }
        "snowy_plains" | "snowy_taiga" | "snowy_slopes" | "ice_spikes" | "frozen_peaks" => {
            (&PLATFORM_SNOWY_BLOCKS, &PLATFORM_SNOWY_PALETTE, PLATFORM_SNOWY_SIZE)
        }
        "jungle" | "sparse_jungle" | "bamboo_jungle" => {
            (&PLATFORM_JUNGLE_BLOCKS, &PLATFORM_JUNGLE_PALETTE, PLATFORM_JUNGLE_SIZE)
        }
        "taiga" | "old_growth_pine_taiga" | "old_growth_spruce_taiga" => {
            (&PLATFORM_TAIGA_BLOCKS, &PLATFORM_TAIGA_PALETTE, PLATFORM_TAIGA_SIZE)
        }
        "savanna" | "savanna_plateau" | "windswept_savanna" => {
            (&PLATFORM_SAVANNA_BLOCKS, &PLATFORM_SAVANNA_PALETTE, PLATFORM_SAVANNA_SIZE)
        }
        "forest" | "flower_forest" | "birch_forest" | "dark_forest" | "old_growth_birch_forest" => {
            (&PLATFORM_FOREST_BLOCKS, &PLATFORM_FOREST_PALETTE, PLATFORM_FOREST_SIZE)
        }
        _ => (&PLATFORM_BLOCKS, &PLATFORM_PALETTE, PLATFORM_SIZE),
    }
}

/// 铺出与原版一致的召唤平台（按生物群系选变体）。
fn place_platform(host: &mut dyn ServerHost, level: LevelRef, pos: [f64; 3]) {
    let (blocks, palette, size) = platform_for_biome(host, level, pos);
    let cx = pos[0].floor() as i32;
    let cy = pos[1].floor() as i32 - 1;
    let cz = pos[2].floor() as i32;
    let origin = [cx - size[0] / 2, cy, cz - size[2] / 2];
    place_table(host, level, origin, blocks, palette);
}

/// 在腹腔维度铺原版 bowels_podium 基座（进程内只铺一次，锚点 (8, 128, 8)）。
fn place_bowels_podium(host:&mut dyn ServerHost,level:LevelRef,arena:Arena){
    if lock(&PODIUM_READY).contains(&arena){return}
    let marker=arena_block(PODIUM_DONE_MARKER,arena);
    if bowels_marker(host,level,marker){lock(&PODIUM_READY).insert(arena);return}
    let origin=arena_block([8-PODIUM_SIZE[0]/2,128,8-PODIUM_SIZE[2]/2],arena);
    if !level.is_loaded(host,origin){return}
    let keys=lock(&STRUCT_KEYS).clone();
    let mut complete=true;
    for b in &PODIUM_BLOCKS{
        let pos=[origin[0]+b[0] as i32,origin[1]+b[1] as i32,origin[2]+b[2] as i32];
        if !level.is_loaded(host,pos){complete=false;continue}
        let Some(st)=PODIUM_PALETTE.get(b[3] as usize).and_then(|spec|palette_state(host,spec,&keys))else{complete=false;continue};
        let Some(current)=level.block(host,pos)else{complete=false;continue};
        if logic::repair_can_fill(&current.id(host))&&!level.set_block(host,pos,st,BlockUpdateFlags::CLIENTS).unwrap_or(false){complete=false;}
    }
    if complete{set_bowels_marker(host,level,marker);lock(&PODIUM_READY).insert(arena);}
}

/// `/witherstorm beacon <no|supports|max>`：在脚下生成对应档位的超级信标金字塔。
fn place_beacon(host: &mut dyn ServerHost, tier: &str) -> u32 {
    let Some(p) = host.players().server_players().first().copied() else { return 0 };
    let (Some(pp), Some(level)) = (p.entity().position(host), p.entity().level(host)) else { return 0 };
    let (blocks, palette, size): (&'static [[i16; 4]], &'static [&'static str], [i32; 3]) = match tier {
        "no" => (&BEACON_NO_BLOCKS, &BEACON_NO_PALETTE, BEACON_NO_SIZE),
        "supports" => (&BEACON_SUPPORTS_BLOCKS, &BEACON_SUPPORTS_PALETTE, BEACON_SUPPORTS_SIZE),
        _ => (&BEACON_MAX_BLOCKS, &BEACON_MAX_PALETTE, BEACON_MAX_SIZE),
    };
    let origin = [
        pp[0].floor() as i32 - size[0] / 2,
        pp[1].floor() as i32 - 1,
        pp[2].floor() as i32 - size[2] / 2,
    ];
    place_table(host, level, origin, blocks, palette)
}

/// 清出一块球形空腔（跳过空气、基岩与屏障），用于风暴成形与腹腔核心落地。
fn clear_area(host: &mut dyn ServerHost, level: LevelRef, pos: [f64; 3], r: i32) {
    let bx = pos[0].floor() as i32;
    let by = pos[1].floor() as i32;
    let bz = pos[2].floor() as i32;
    let rr = r * r;
    for dx in -r..=r {
        for dy in -r..=r {
            for dz in -r..=r {
                if dx * dx + dy * dy + dz * dz > rr { continue; }
                let bp = [bx + dx, by + dy, bz + dz];
                let Some(key) = level.block(host, bp) else { continue };
                let name = key.id(host);
                if name.ends_with("air") || name == "minecraft:bedrock" || name == "minecraft:barrier" { continue; }
                let _ = level.remove_block(host, bp, true);
            }
        }
    }
}

fn bomb_block(formidi: bool) -> &'static str {
    if formidi { "wither_storm:formidibomb" } else { "wither_storm:super_tnt" }
}

fn save_bomb_fuse(host: &mut dyn ServerHost, ent: EntityRef, remaining: u32) {
    let tag = format!("{BOMB_TIME_PREFIX}{remaining}");
    let Some(old) = ent.tags(host) else { return };
    if !old.iter().any(|t| t == &tag) && !ent.add_tag(host, &tag) { return; }
    for t in old {
        if t.starts_with(BOMB_TIME_PREFIX) && t != tag { let _ = ent.remove_tag(host, &t); }
    }
}

fn adopt_primed_bombs(host: &mut dyn ServerHost) {
    for lv in online_levels(host) {
        let Some(ents) = lv.all_entities(host) else { continue };
        for ent in ents {
            if lock(&PRIMED_BOMBS).contains_key(&ent.id()) { continue; }
            if !ent.kind(host).map(|k| k.id(host) == "minecraft:block_display").unwrap_or(false) { continue; }
            let Some(tags) = ent.tags(host) else { continue };
            if tags.iter().any(|t| t == BOMB_MASS_TAG) {
                if !lock(&MASS_DEBRIS).contains_key(&ent.id()){let _=ent.discard(host);}
                continue;
            }
            if !tags.iter().any(|t| t == BOMB_TAG) { continue; }
            let formidi = tags.iter().any(|t| t == BOMB_FORMIDI_TAG);
            let remaining = tags.iter().filter_map(|t| t.strip_prefix(BOMB_TIME_PREFIX)?.parse::<u32>().ok()).min();
            let Some(remaining) = remaining else { continue };
            lock(&PRIMED_BOMBS).insert(ent.id(), logic::BombFuse::restore(formidi, remaining));
        }
    }
}

fn spawn_primed_display(host: &mut dyn ServerHost, level: LevelRef, p: [f64; 3], fuse: logic::BombFuse) -> Option<u32> {
    if lock(&PRIMED_BOMBS).len() >= MAX_PRIMED_BOMBS { return None; }
    let mut nbt = Compound::new();
    let mut state = Compound::new();
    state.insert("Name".into(), Tag::String(bomb_block(fuse.formidi).into()));
    state.insert("Properties".into(), Tag::Compound(Compound::new()));
    nbt.insert("block_state".into(), Tag::Compound(state));
    let tag = format!("{BOMB_TIME_PREFIX}{}", fuse.remaining);
    let mut tags = vec![Tag::String(BOMB_TAG.into()), Tag::String(tag.as_str().into())];
    if fuse.formidi { tags.push(Tag::String(BOMB_FORMIDI_TAG.into())); }
    nbt.insert("Tags".into(), Tag::List(tags));
    nbt.insert("teleport_duration".into(), Tag::Int(1));
    host.summon(level.dimension_id(), "minecraft:block_display", p, nbt)
}

fn prime_bomb(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], formidi: bool) {
    let name = bomb_block(formidi);
    if !level.block(host, pos).map(|k| k.id(host) == name).unwrap_or(false) { return; }
    let fuse = logic::BombFuse::new(formidi);
    let p = [pos[0] as f64, pos[1] as f64, pos[2] as f64];
    let Some(id) = spawn_primed_display(host, level, p, fuse) else { return };
    let Some(ent) = host.entity(id) else { return };
    if !level.remove_block(host, pos, true) { let _ = ent.discard(host); return; }
    lock(&PRIMED_BOMBS).insert(id, fuse);
    let c = [p[0]+0.5, p[1]+0.5, p[2]+0.5];
    play_block_sound(host, level, "wither_storm:super_tnt_fuse", c, 2.0, 1.0);
}

const INVENTORY_FUSE_KEY: &str = "ws_formidi_inventory_ticks";

fn inventory_bomb_data(stack: &ItemStack) -> Compound {
    stack.components().and_then(|c| comp_get(c.as_nbt(), "minecraft:custom_data")).and_then(|tag| {
        if let Tag::Compound(d) = tag { Some(d.clone()) } else { None }
    }).unwrap_or_default()
}

fn set_inventory_bomb_timer(stack: &mut ItemStack, mut data: Compound, ticks: u32) -> bool {
    data.insert(INVENTORY_FUSE_KEY.into(), Tag::Int(ticks as i32));
    let mut patch = Compound::new();
    patch.insert("minecraft:custom_data".into(), Tag::Compound(data));
    stack.apply_components(&patch).is_ok()
}

fn tick_inventory_bombs(host: &mut dyn ServerHost) {
    for player in host.players().server_players().to_vec() {
        // Creative and spectator inventories are exempt; unavailable mode is treated as exempt.
        if player.is_creative(host).unwrap_or(true) || player.is_spectator(host).unwrap_or(true) { continue; }
        let Some(slots) = player.inventory_slots(host) else { continue };
        let mut earliest = None;
        for (slot, mut stack) in slots {
            if stack.item().id(host) != "wither_storm:formidibomb" { continue; }
            let data = inventory_bomb_data(&stack);
            let saved = match comp_get(&data, INVENTORY_FUSE_KEY) { Some(Tag::Int(n)) if *n >= 0 => Some(*n as u32), _ => None };
            let ticks = logic::inventory_fuse_step(saved);
            if ticks > logic::FORMIDI_FUSE {
                if set_inventory_bomb_timer(&mut stack, data, ticks) && player.set_inventory_slot(host, slot, Some(stack)).is_ok() {
                    earliest = Some(earliest.map_or(ticks, |v: u32| v.min(ticks)));
                }
                continue;
            }
            // Only remove the item if its primed entity is available. On a refused slot write, discard the provisional display.
            let ent = player.entity();
            let (Some(level), Some(pos)) = (ent.level(host), ent.position(host)) else { continue };
            let cell = [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32];
            if !level.is_loaded(host, cell) { continue; }
            let p = [pos[0]-0.5, pos[1]+0.2, pos[2]-0.5];
            let fuse = logic::BombFuse::new(true);
            let Some(id) = spawn_primed_display(host, level, p, fuse) else { continue };
            let Some(display) = host.entity(id) else { continue };
            // Legacy stacked bombs are ejected one at a time; the rest get a new timer.
            let remainder = if stack.count() > 1 {
                if stack.set_count(stack.count()-1).is_err() || !set_inventory_bomb_timer(&mut stack, data, logic::INVENTORY_FUSE_TICKS) {
                    let _ = display.discard(host); continue;
                }
                Some(stack)
            } else { None };
            if player.set_inventory_slot(host, slot, remainder).is_err() {
                let _ = display.discard(host); continue;
            }
            lock(&PRIMED_BOMBS).insert(id, fuse);
            play_block_sound(host, level, "wither_storm:super_tnt_fuse", pos, 2.0, 1.0);
            let _ = player.action_bar(host, Text::literal("最终炸弹已自动掉出物品栏！30 秒后引爆"));
        }
        if let Some(ticks) = earliest {
            let secs = ticks.div_ceil(20);
            if secs <= 120 || secs % 30 == 0 {
                let _ = player.action_bar(host, Text::literal(format!("最终炸弹不稳定：剩余 {:02}:{:02}", secs/60, secs%60)));
            }
        }
    }
}

fn process_blasts(host: &mut dyn ServerHost) {
    tick_bomb_shocks(host);tick_mass_debris(host);
    let requests = std::mem::take(&mut *lock(&PENDING_BLASTS));
    for (dim, pos, formidi) in requests {
        // Ignition is transient: never detonate a different future block at this coordinate.
        let Some(level) = host.level(&dim) else { continue };
        if level.is_loaded(host, pos) { prime_bomb(host, level, pos, formidi); }
    }
    let bombs: Vec<_> = lock(&PRIMED_BOMBS).iter().map(|(&id, &fuse)| (id, fuse)).collect();
    for (id, mut fuse) in bombs {
        let Some(ent) = host.entity(id) else { lock(&PRIMED_BOMBS).remove(&id); continue };
        if !ent.tags(host).map(|t| t.iter().any(|v| v == BOMB_TAG)).unwrap_or(false) {
            lock(&PRIMED_BOMBS).remove(&id); continue;
        }
        let (Some(level), Some(mut p)) = (ent.level(host), ent.position(host)) else { continue };
        let bp = [p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32];
        if !level.is_loaded(host, bp) { continue; }
        // Display-backed gravity: move down towards the next supporting block, never across unloaded terrain.
        let next_y = (p[1] - 0.25).max(-64.0);
        let below = [bp[0], next_y.floor() as i32, bp[2]];
        if next_y < p[1] && level.is_loaded(host, below) {
            let air = level.block(host, below).map(|k| matches!(k.id(host).as_str(), "minecraft:air"|"minecraft:cave_air"|"minecraft:void_air")).unwrap_or(false);
            let target = if air { next_y } else { p[1].floor().max(next_y) };
            if target < p[1] && ent.teleport_to(host, [p[0], target, p[2]], None) { p[1] = target; }
        }
        let c = [p[0]+0.5, p[1]+0.5, p[2]+0.5];
        if fuse.remaining > 0 {
            if fuse.formidi && fuse.remaining % fuse.pulse_interval() == 0 {
                play_block_sound(host, level, "wither_storm:formidibomb_pulse_loop", c, 2.0, 1.0 + (1.0 - fuse.remaining as f32 / 600.0)*0.5);
            }
            if fuse.formidi {emit_primed_bomb_fx(host,level,c,fuse.remaining);}
            else if fuse.remaining%5==0{send_particles(host,level,1,[c[0],p[1]+1.0,c[2]],[0.3,0.2,0.3],0.04,2);}
            if fuse.remaining % 20 == 0 {
                if let Some(players) = level.online_players(host) {
                    for player in players {
                        if player.entity().position(host).map(|pp| logic::in_range(c, pp, 48.0)).unwrap_or(false) {
                            let name = if fuse.formidi { "最终炸弹" } else { "超级 TNT" };
                            let _ = player.action_bar(host, Text::literal(format!("{name}：{} 秒", fuse.seconds_left())));
                        }
                    }
                }
            }
            fuse.tick();
            if fuse.remaining % 20 == 0 { save_bomb_fuse(host, ent, fuse.remaining); }
            lock(&PRIMED_BOMBS).insert(id, fuse);
        }
        if fuse.remaining == 0 {
            // Commit removal before the one-shot effect; retry safely if the host refuses.
            if ent.discard(host) {
                lock(&PRIMED_BOMBS).remove(&id);
                detonate_bomb(host, level, c, fuse.formidi);
            }
        }
    }
}

fn detonate_bomb(host: &mut dyn ServerHost, level: LevelRef, c: [f64; 3], formidi: bool) {
    let radius = if formidi { 22.0 } else { 14.0 };
    // Resolve the progression hit only on the eligible form; normal later forms stay immune.
    let mut changed = false;
    let mut mass_origins=Vec::new();
    if formidi {
        if let Some(ents) = level.all_entities(host) {
            for ent in ents {
                if !ent.tags(host).map(|t| t.iter().any(|x| x == "wither_storm")).unwrap_or(false) { continue; }
                let Some(ep) = ent.position(host) else { continue };
                if !logic::in_blast_range(c, ep) { continue; }
                let id = ent.id();
                let transition = {
                    let mut states = lock(&STORMS);
                    states.get_mut(&id).and_then(|st| {
                        if !logic::can_dismantle(st.stage, st.dying, st.recovery_ticks) { return None; }
                        st.stage = 13;
                        st.consumed = STAGE_REQ[13];
                        st.final_torn = false;
                        st.recovery_ticks = logic::RECOVERY_TICKS;
                        st.shake=st.shake.max(45);
                        st.last_target_pos = None; st.head_rays=[None;3];st.beam_contacts.clear();st.head_ray_stage=255; st.head_roar=[0;3]; st.head_bite=[0;3];
                        st.target_id = None;
                        st.vx = 0.0; st.vy = 0.0; st.vz = 0.0;
                        Some(st.consumed)
                    })
                };
                if let Some(consumed) = transition {
                    changed = true;
                    // Release the currently flying real shapes. While dismantled,
                    // clear incomplete terrain jobs so they cannot resume stale
                    // beam targets after recovery. Successful deletions were
                    // already accounted; no blocks are restored or dropped.
                    release_clusters(host,id);
                    lock(&BLOCK_JOBS).retain(|j|j.id!=id);
                    lock(&PENDING_CONSUMED).remove(&id);
                    lock(&FLUID_JOBS).remove(&id);
                    set_stage_tag(host, ent, 12, 13);
                    save_consumed_tag(host, ent, consumed);
                    save_recovery_tag(host, ent, logic::RECOVERY_TICKS);
                    let _ = ent.set_velocity(host, [0.0, 0.0, 0.0]);
                    sync_state(host, id, 13, 0.0, 0.0, level);
                    send_particles(host, level, 0, ep, [8.0,8.0,8.0], 0.4, 60);
                    mass_origins.push((ep,id));
                }
            }
        }
    }
    let _ = level.explode(host, None, c, radius, true, ExplosionInteraction::Tnt, ExplosionSettings::default());
    if formidi {
        for (origin,id) in mass_origins{spawn_bomb_mass(host,level,origin,id);}
        start_bomb_shock(host,level,c);
        play_block_sound(host, level, "wither_storm:formidibomb_explosion", c, 8.0, 0.6);
        if let Some(players) = level.online_players(host) {
            for p in players {
                if p.entity().position(host).map(|pp| logic::in_range(c, pp, 128.0)).unwrap_or(false) {
                    let msg = if changed { "最终炸弹引爆！风暴暂时失去活动能力" } else { "最终炸弹引爆！未击中可拆解阶段的风暴" };
                    let _ = p.action_bar(host, Text::literal(msg));
                }
            }
        }
    }
}

fn parse_fragment(tags: &[String]) -> Option<logic::FragmentIdentity> {
    if !tags.iter().any(|t| t == FRAGMENT_MARK) { return None; }
    let group = tags.iter().find_map(|t| u128::from_str_radix(t.strip_prefix(FRAGMENT_GROUP_PREFIX)?, 16).ok())?;
    let role = tags.iter().find_map(|t| t.strip_prefix(FRAGMENT_ROLE_PREFIX)?.parse::<u8>().ok())?;
    logic::FragmentIdentity::new(group, role)
}

fn adopt_fragments(host: &mut dyn ServerHost) {
    for level in online_levels(host) {
        let Some(ents) = level.all_entities(host) else { continue };
        for ent in ents {
            if !ent.kind(host).map(|k| k.id(host) == "wither_storm:wither_storm").unwrap_or(false) { continue; }
            let Some(tags) = ent.tags(host) else { continue };
            let Some(identity) = parse_fragment(&tags) else { continue };
            if victory_status(identity.group)==Some(logic::VictoryStatus::Retired){
                clear_fragment_clusters(host,ent.id());
                let _=ent.discard(host);lock(&FRAGMENTS).remove(&ent.id());continue
            }
            let matching: Vec<_> = lock(&FRAGMENTS).iter().filter(|(id, f)| **id != ent.id() && **f == identity).map(|(&id, _)| id).collect();
            let duplicate = matching.into_iter().any(|id| host.entity(id).is_some());
            if duplicate { let _ = ent.discard(host); continue; }
            let _ = ent.set_render_bounding_box(host, Some(logic::storm_render_bounds()));
            lock(&FRAGMENTS).insert(ent.id(), identity);
        }
    }
}

fn ensure_fragments(host: &mut dyn ServerHost) {
    let parents: Vec<u32> = lock(&STORMS).iter().filter(|(_, st)| st.stage >= 13 && st.recovery_ticks == 0 && st.resummon_grace==0 && !st.dying && !st.lethal_pending).map(|(&id, _)| id).collect();
    for parent_id in parents {
        let Some(parent) = host.entity(parent_id) else { continue };
        let (Some(group), Some(level), Some(pos)) = (parent.uuid(host), parent.level(host), parent.position(host)) else { continue };
        let yaw = parent.rotation(host).map(|r| r[0] as f64).unwrap_or(0.0);
        for role in 0..2u8 {
            let Some(identity) = logic::FragmentIdentity::new(group, role) else { continue };
            let done_tag = format!("ws_fragment_created_{role}");
            let Some(tags) = parent.tags(host) else { continue };
            if tags.iter().any(|t| t == &done_tag) { continue; }
            if lock(&FRAGMENTS).values().any(|&f| f == identity) {
                let _ = parent.add_tag(host, &done_tag); continue;
            }
            if lock(&FRAGMENTS).len() >= MAX_FRAGMENTS { continue; }
            let offset = logic::fragment_spawn_offset(role, yaw);
            let at = [pos[0]+offset[0], (pos[1]+offset[1]).min(310.0), pos[2]+offset[2]];
            let bp = [at[0].floor() as i32, at[1].floor() as i32, at[2].floor() as i32];
            if !level.is_loaded(host, bp) { continue; }
            // Reserve the slot first. A normal spawn refusal rolls it back; an unloaded child must not be recreated.
            if !parent.add_tag(host, &done_tag) { continue; }
            let group_tag = format!("{FRAGMENT_GROUP_PREFIX}{group:032x}");
            let role_tag = format!("{FRAGMENT_ROLE_PREFIX}{role}");
            let stage = stage_tag(FRAGMENT_STAGE);
            let mut nbt = Compound::new();
            nbt.insert("Tags".into(), Tag::List(vec![Tag::String("wither_storm".into()), Tag::String(FRAGMENT_MARK.into()), Tag::String(group_tag.as_str().into()), Tag::String(role_tag.as_str().into()), Tag::String(stage.as_str().into())]));
            nbt.insert("CustomName".into(), text_component(if role == 0 { "凋零风暴·左侧分体" } else { "凋零风暴·右侧分体" }));
            nbt.insert("NoAI".into(), Tag::Byte(1));
            nbt.insert("NoGravity".into(), Tag::Byte(1));
            nbt.insert("PersistenceRequired".into(), Tag::Byte(1));
            nbt.insert("Silent".into(), Tag::Byte(1));
            nbt.insert("Health".into(), Tag::Float(FRAGMENT_HEALTH.to_bits()));
            nbt.insert("Invulnerable".into(), Tag::Byte(1));
            if let Some(id) = host.summon(level.dimension_id(), "wither_storm:wither_storm", at, nbt) {
                lock(&FRAGMENTS).insert(id, identity);
                if let Some(ent) = host.entity(id) {
                    let _ = ent.set_render_bounding_box(host, Some(logic::storm_render_bounds()));
                    if let Some(living) = host.living(ent) {
                        let _ = living.set_attribute_base(host, "minecraft:max_health", FRAGMENT_HEALTH as f64);
                        let _ = living.set_attribute_base(host, "minecraft:armor", 6.0);
                        let _ = living.set_health(host, FRAGMENT_HEALTH);
                    }
                    let _ = ent.set_rotation(host, yaw as f32, 0.0);
                }
                sync_stage(host, id, FRAGMENT_STAGE, level);
                send_particles(host, level, 0, at, [2.0,2.0,2.0], 0.3, 20);
            } else { let _ = parent.remove_tag(host, &done_tag); }
        }
    }
}

fn retire_loaded_fragments(host: &mut dyn ServerHost, group: u128) {
    let ids: Vec<u32> = lock(&FRAGMENTS).iter().filter(|(_, f)| f.group == group).map(|(&id, _)| id).collect();
    for id in ids {
        if let Some(ent) = host.entity(id) {
            if let (Some(p), Some(lv)) = (ent.position(host), ent.level(host)) {
                send_particles(host, lv, 0, p, [2.0,2.0,2.0], 0.3, 30);
            }
            let _ = ent.discard(host);
        }
        clear_fragment_clusters(host,id);
        lock(&BLOCK_JOBS).retain(|j|j.id!=id);
        lock(&FRAGMENTS).remove(&id);
    }
}

fn clear_fragment_clusters(host: &mut dyn ServerHost, id: u32) {
    let entries:Vec<_>=lock(&CLUSTERS).iter().filter(|(_,c)|c.owner==id&&c.motion.pulling()).map(|(&cid,&c)|(cid,c)).collect();
    for (cid,c) in entries{let _=retire_cluster(host,cid,c);}
}

fn fragment_sync_message(id:u32,pitch:f32,ray:Option<HeadRay>,bite:bool)->String{
    let flags = FRAGMENT_SYNC | if bite { 8 } else { 0 };
    if let Some(h) = ray {
        let t=h.beam.endpoint();
        format!("{id},{FRAGMENT_STAGE},0,{pitch:.3},0,{flags},0,0,{:.2},{:.2},{:.2},1,0,H1,1,{:.2},{:.2},{:.2},{:.3},{:.3},{:.3},0,0,0,0,0,0,-1,0,0,0,0,0,0,-1",t[0],t[1],t[2],h.target[0],h.target[1],h.target[2],h.yaw,h.pitch,h.cutoff.unwrap_or(-1.))
    } else { format!("{id},{FRAGMENT_STAGE},0,0,0,{flags},0,0,0,0,0,0") }
}
fn sync_fragment(host: &mut dyn ServerHost, level: LevelRef, id: u32, pitch: f32, ray: Option<HeadRay>, bite: bool) {
    let msg=fragment_sync_message(id,pitch,ray,bite);
    if let Some(token) = lock(&SYNC_TOKEN).clone() {
        for p in level.online_players(host).unwrap_or_default() { let _ = token.send(host,p,&msg); }
    }
}

fn sync_fragment_collapse(host:&mut dyn ServerHost,level:LevelRef,id:u32,ticks:u64){
    let flags=FRAGMENT_SYNC|2;
    let msg=format!("{id},{FRAGMENT_STAGE},0,0,0,{flags},0,0,0,0,0,0,{}",ticks.min(logic::COLLAPSE_TICKS));
    if let Some(token)=lock(&SYNC_TOKEN).clone(){
        for p in level.online_players(host).unwrap_or_default(){let _=token.send(host,p,&msg);}
    }
}

fn fragment_beam(host: &mut dyn ServerHost, level: LevelRef, fragment: EntityRef, anchor: [f64;3], target: [f64;3], now: u64, protection:chase::Protection) -> (Option<HeadRay>, bool) {
    let Some(mut beam) = logic::Beam::toward(anchor,target,FRAGMENT_BEAM_LEN) else { return (None,false) };
    let Some(hit) = level.clip(host,anchor,beam.endpoint(),ClipBlock::Collider,ClipFluid::None) else { return (None,false) };
    let clipped=!hit.miss||hit.world_border;
    if clipped { beam.truncate(hit.location); }
    let end = beam.endpoint();
    let scale=head_model_scale(FRAGMENT_STAGE)as f64;
    let mut bite = false;
    let players = level.online_players(host).unwrap_or_default();
    let player_ids: Vec<_> = players.iter().map(|p| p.entity().id()).collect();
    for p in players {
        let e=p.entity();
        if protection.player(p.uuid()){continue}
        if !logic::beam_player_eligible(p.is_creative(host),p.is_spectator(host),e.is_alive(host)){continue}
        let Some(pos) = e.position(host) else { continue };
        let pp = [pos[0],pos[1]+0.9,pos[2]];
        if !logic::tractor_contains_with_length(beam,pp,scale,FRAGMENT_BEAM_LEN)||
            !level.clip(host,anchor,pp,ClipBlock::Collider,ClipFluid::None).is_some_and(|h|h.miss&&!h.world_border){continue}
        let _ = p.set_velocity(host,logic::pull_velocity(pp,anchor,0.2));
        if logic::in_range(pp,anchor,2.5) && now % 10 == 0 {
            let _ = e.hurt(host,"minecraft:mob_attack",3.5,Some(fragment),Some(fragment));
            bite = true;
        }
    }
    // A bounded beam volume rather than scanning the entire dimension.
    let margin=logic::tractor_query_margin(scale);
    let lower = std::array::from_fn(|i| anchor[i].min(end[i])-margin);
    let upper = std::array::from_fn(|i| anchor[i].max(end[i])+margin);
    let mut candidates=level.entities_in(host,lower,upper).unwrap_or_default();
    if !candidates.is_empty(){let n=candidates.len();candidates.rotate_left((now as usize/4)%n);}
    let mut budget=48;
    for e in candidates {
        if budget==0{break}
        if e.id()==fragment.id() || player_ids.contains(&e.id()) { continue; }
        if e.kind(host).is_none_or(|k|logic::storm_ignores_mob(&k.id(host),6)){continue;}
        if e.tags(host).map(|t| t.iter().any(|x| matches!(x.as_str(),"wither_storm" | "ws_core" | "ws_minion" | "ws_symbiont" | "ws_cluster" | BOMB_TAG | "ws_infected"))).unwrap_or(true) { continue; }
        let Some(pos) = e.position(host) else { continue };
        let pp = [pos[0],pos[1]+0.5,pos[2]];
        if !logic::tractor_contains_with_length(beam,pp,scale,FRAGMENT_BEAM_LEN){continue}
        if e.kind(host).is_some_and(|k|k.id(host)=="minecraft:falling_block") {
            if server_config::falling_cluster_enabled(server_config::current())
                && level.clip(host,anchor,pp,ClipBlock::Collider,ClipFluid::None).is_some_and(|h|h.miss&&!h.world_border) {
                let _=falling_cluster::convert(host,level,fragment,e,pos,0,now);
            }
            continue
        }
        let item=host.item_entity(e).and_then(|i|i.stack(host));
        if item.is_none()&&(protection.mobs()||!mob_beam_eligible(host,e,fragment.id(),6)){continue}
        budget-=1;
        if !level.clip(host,anchor,pp,ClipBlock::Collider,ClipFluid::None).is_some_and(|h|h.miss&&!h.world_border){continue}
        if let Some(item) = item {
            let name = item.item().id(host);
            // Progression items and explosives are never consumed by fragments.
            if name.starts_with("wither_storm:") || name.contains("tnt") { continue; }
            if logic::in_range(pp,anchor,2.5) { if e.discard(host) { bite = true; } }
            else { let _ = e.set_velocity(host,logic::pull_velocity(pp,anchor,0.5)); }
        }else if mob_beam_eligible(host,e,fragment.id(),6){
            if logic::in_range(pp,anchor,2.5)&&now%10==0{
                let living=host.living(e);
                if swallow_living(host,fragment,e,living){bite=true;}
            }else{
                let v=logic::mob_beam_center_velocity(beam,pp,0.2);
                if v!=[0.;3]{let _=e.set_velocity(host,v);}
            }
        }
    }
    // Small bounded block cluster at the ray impact, independent of the main storm's progression.
    if server_config::current().tractor_beam_cluster_pick_up && now % 20 == 0 && !hit.miss && !hit.world_border && lock(&CLUSTERS).len() < MAX_CLUSTER_DISPLAYS {
        let bp = preferred_surface_above(host,level,hit.block).unwrap_or(hit.block);
        if bp[1] > -63 && bp[1] < 319 && level.is_loaded(host,bp) && !symbiont_arena::snapshot(host,level).block(bp) {
            if let Some(key) = level.block(host,bp) {
                let name = key.id(host).to_string();
                if !cluster_blacklisted(&name,false) && !name.starts_with("wither_storm:") && !matches!(name.as_str(),"minecraft:tnt" | "minecraft:nether_portal" | "minecraft:end_gateway") {
                    let state = level.block_state(host,bp);
                    if level.remove_block(host,bp,true) {
                        let p = bp.map(|v| v as f64+0.5);
                        let voxels:Vec<_>=state.into_iter().map(|st|(bp,st)).collect();
                        let _ = spawn_cluster_display(host,level,p,fragment.id(),1,&name,0,&voxels);
                        if let Some(st) = state {
                            send_block_particles(host,level,p,st,4);
                            cluster_audio::small_break(host,level,p,st,1);
                        }
                    }
                }
            }
        }
    }
    let body_yaw=fragment.rotation(host).map(|r|r[0]as f64).unwrap_or(0.);
    let (yaw,pitch)=logic::head_angles(beam.dir,body_yaw);
    (Some(HeadRay{target,beam,solid:(!hit.miss&&!hit.world_border).then_some(hit.block),cutoff:clipped.then_some(beam.length),yaw,pitch}),bite)
}

fn tick_fragments(host: &mut dyn ServerHost, now: u64) {
    let fragments: Vec<_> = lock(&FRAGMENTS).iter().map(|(&id, &f)| (id,f)).collect();
    if fragments.is_empty() { return; }
    let parent_ids: Vec<_> = lock(&STORMS).iter().filter(|(_, st)| st.stage >= 13 && st.recovery_ticks == 0 && st.resummon_grace==0 && !st.dying && !st.lethal_pending)
        .map(|(&id, st)| (id,st.core_id.map(|_| st.core_hp),st.chase.protection())).collect();
    let mut parents = HashMap::new();
    for (id,core_hp,protection) in parent_ids {
        if let Some(parent) = host.entity(id) {
            if let (Some(group),Some(level),Some(pos)) = (parent.uuid(host),parent.level(host),parent.position(host)) {
                parents.insert(group,(level.dimension_id().to_string(),pos,parent.rotation(host).map(|r| r[0] as f64).unwrap_or(0.0),core_hp,protection));
            }
        }
    }
    for (id, identity) in fragments {
        let Some(ent) = host.entity(id) else { lock(&FRAGMENTS).remove(&id); clear_fragment_clusters(host,id); continue };
        if ent.tags(host).and_then(|tags| parse_fragment(&tags)) != Some(identity) { lock(&FRAGMENTS).remove(&id); clear_fragment_clusters(host,id); continue; }
        let (Some(level), Some(mut pos)) = (ent.level(host), ent.position(host)) else { continue };
        match victory_status(identity.group){
            Some(logic::VictoryStatus::Retired)=>{
                clear_fragment_clusters(host,id);let _=ent.discard(host);lock(&FRAGMENTS).remove(&id);continue
            }
            Some(logic::VictoryStatus::CoreDestroyed)=>{
                release_clusters(host,id);let _=ent.set_velocity(host,[0.0;3]);
                let y=logic::collapse_descent(pos[1],collapse_ground(host,level,pos),180);
                if y<pos[1]{let _=ent.teleport_to(host,[pos[0],y,pos[2]],None);}
                if now%10==0{
                    let roots:Vec<_>=lock(&STORMS).iter().filter(|(_,s)|s.dying).map(|(&id,s)|(id,s.death_ticks)).collect();
                    let progress=roots.into_iter().find_map(|(id,t)|host.entity(id).filter(|e|e.uuid(host)==Some(identity.group)).map(|_|t)).unwrap_or(180);
                    sync_fragment_collapse(host,level,id,progress);
                }
                continue
            }
            None=>{}
        }
        let Some((dimension, parent_pos, parent_yaw, core_hp, protection)) = parents.get(&identity.group) else {
            clear_fragment_clusters(host,id);
            if now % 10 == 0 { sync_fragment(host,level,id,0.0,None,false); }
            continue;
        };
        if dimension != level.dimension_id() {
            clear_fragment_clusters(host,id);
            if now % 10 == 0 { sync_fragment(host,level,id,0.0,None,false); }
            continue;
        }
        if logic::fragment_unstable(*core_hp,now,identity.role) {
            let cell = pos.map(|v| v.floor() as i32);
            if level.is_loaded(host,cell) {
                if let Some(hit) = level.clip(host,pos,[pos[0],-64.0,pos[2]],ClipBlock::Collider,ClipFluid::None) {
                    if !hit.miss && !hit.world_border {
                        let y = logic::dismantled_descent(pos[1],hit.block[1]);
                        if y < pos[1] { let _ = ent.teleport_to(host,[pos[0],y,pos[2]],None); }
                    }
                }
            }
            if now % 10 == 0 { sync_fragment(host,level,id,0.0,None,false); }
            continue;
        }
        let d = logic::fragment_motion(pos,*parent_pos,*parent_yaw,identity.role);
        let next = std::array::from_fn(|i| pos[i]+d[i]);
        let cell = next.map(|v| v.floor() as i32);
        if level.is_loaded(host,cell) && ent.teleport_to(host,next,None) { pos = next; }
        let dir=logic::scan_head_direction(id,now,identity.role as usize+1);
        let yaw=(-dir[0]).atan2(dir[2]).to_degrees() as f32;
        let pitch=(-dir[1]).atan2(dir[0].hypot(dir[2])).to_degrees() as f32;
        let _=ent.set_rotation(host,yaw,0.0);
        let anchor=head_anchors(pos,yaw as f64,FRAGMENT_STAGE)[0];
        let target=std::array::from_fn(|i|anchor[i]+dir[i]*FRAGMENT_BEAM_LEN);
        let (endpoint,mut bite)=fragment_beam(host,level,ent,anchor,target,now,*protection);
        if !protection.projectiles()&&(now/2+identity.role as u64*20)%50==0 {
            if let Some(aim)=storm_attack_target(host,level,id,6,anchor,72.) {
                let owner=ent.uuid(host);let nbt=storm_skull_nbt(owner,anchor,aim,0.9,false,false);
                let _=host.summon(level.dimension_id(),"minecraft:wither_skull",anchor,nbt);
                play_sound(host,level,"wither_storm:wither_storm_shoot",anchor,2.0,1.1);
            }
        }
        // Per-fragment display ownership ensures absorbed blocks never evolve the main entity.
        bite |= tick_clusters(host,level,pos,id,FRAGMENT_STAGE,yaw as f64,now,2)>0;
        if bite { play_sound(host,level,"wither_storm:wither_storm_bite",pos,1.6,0.95); }
        if now % 2 == 0 || bite { sync_fragment(host,level,id,pitch,endpoint,bite); }
    }
}

fn online_levels(host: &dyn ServerHost) -> Vec<LevelRef> {
    let mut levels: Vec<LevelRef> = Vec::new();
    for p in host.players().server_players() {
        if let Some(level) = p.entity().level(host) {
            if !levels.iter().any(|l| l.dimension_id() == level.dimension_id()) {
                levels.push(level);
            }
        }
    }
    for (dim,_) in lock(&BOWELS_HOLDS).values(){
        if !levels.iter().any(|l|l.dimension_id()==dim){if let Some(level)=host.level(dim){levels.push(level);}}
    }
    levels
}

fn adopt_storms(host: &mut dyn ServerHost) {
    for level in online_levels(host) {
    let dimension = level.dimension_id().to_string();
    let Some(ents) = level.all_entities(host) else { continue };
    for ent in ents {
        let Some(tags) = ent.tags(host) else { continue };
        if beacon_ritual::clean_orphan(host,ent,&tags){continue}
        if !tags.iter().any(|t| t == "wither_storm") || tags.iter().any(|t| t == FRAGMENT_MARK) { continue; }
        let id = ent.id();
        if lock(&STORMS).contains_key(&id) { continue; }
        let kind_id = ent.kind(host).map(|k| k.id(host)).unwrap_or_default();
        let status=ent.uuid(host).and_then(victory_status);
        let checkpoint=logic::collapse_checkpoint(&tags);
        let core_defeated=tags.iter().any(|t|t=="ws_core_defeated")||checkpoint.is_some()||status==Some(logic::VictoryStatus::CoreDestroyed);
        if status==Some(logic::VictoryStatus::Retired){let _=ent.discard(host);continue}
        let death_ticks=checkpoint.unwrap_or(0);
        let recovery_ticks = if core_defeated{0}else{tags.iter().filter_map(|t| t.strip_prefix("ws_recover_")?.parse::<u32>().ok()).min().unwrap_or(0).min(logic::RECOVERY_TICKS)};
        let stage = if core_defeated { logic::collapse_stage(death_ticks) } else if recovery_ticks > 0 { 13 } else {
            tags.iter().filter_map(|t| t.strip_prefix("ws_stage_")?.parse::<u8>().ok()).max().unwrap_or(0).min(STAGE_COUNT - 1)
        };
        let consumed = tags.iter()
            .filter_map(|t| t.strip_prefix("ws_c_").and_then(|s| s.parse::<u64>().ok()))
            .max()
            .unwrap_or(STAGE_REQ[stage as usize]);
        let emergency_marked=!core_defeated&&recovery_ticks==0&&tags.iter().any(|t|t==emergency::MARKER);
        let (stage,consumed,emergency_repair)=emergency::recovered_progress(stage,consumed,emergency_marked);
        let hp = if emergency_repair{max_health_for(stage)}else{host.living(ent).and_then(|l| l.health(host)).unwrap_or(BASE_HEALTH)};
        // 旧存档里的风暴本体是 minecraft:wither：迁移为新版自定义实体 ID，
        // 保留阶段/吞噬量/血量/位置，之后不再借用原版凋灵实体类型。
        let mut id = id;
        if kind_id == "minecraft:wither" && host.entity_type_exists("wither_storm:wither_storm") {
            if let Some(pos) = ent.position(host) {
                let mut nbt = Compound::new();
                nbt.insert("CustomName".into(), text_component("凋零风暴"));
                nbt.insert("Tags".into(), Tag::List(tags.iter().map(|t| Tag::String(t.as_str().into())).collect()));
                nbt.insert("NoAI".into(), Tag::Byte(1));
                nbt.insert("NoGravity".into(), Tag::Byte(1));
                nbt.insert("Invulnerable".into(), Tag::Byte(0));
                nbt.insert("PersistenceRequired".into(), Tag::Byte(1));
                nbt.insert("Silent".into(), Tag::Byte(1));
                let max_hp = max_health_for(stage);
                nbt.insert("Health".into(), Tag::Float(hp.to_bits()));
                let mut attr = Compound::new();
                attr.insert("id".into(), Tag::String("minecraft:max_health".into()));
                attr.insert("base".into(), Tag::Double((max_hp as f64).to_bits()));
                attr.insert("modifiers".into(), Tag::List(vec![]));
                nbt.insert("Attributes".into(), Tag::List(vec![Tag::Compound(attr)]));
                if let Some(nid) = host.summon(&dimension, "wither_storm:wither_storm", pos, nbt) {
                    if let Some(ne) = host.entity(nid) {
                        if let Some(l) = host.living(ne) {
                            let _ = l.set_attribute_base(host, "minecraft:max_health", max_hp as f64);
                            let _ = l.set_attribute_base(host, "minecraft:armor", armor_for(stage));
                            let _ = l.set_health(host, hp.min(max_hp));
                        }
                        if let Some(rot) = ent.rotation(host) {
                            let _ = ne.set_rotation(host, rot[0], rot[1]);
                        }
                        let _ = ent.discard(host);
                        id = nid;
                    }
                }
            }
        }
        if id != ent.id() {
            // 新实体已接替旧实体，下一轮 adopt_storms 会正常认领它。
            continue;
        }
        {
            // 原版风暴飞行期不受重力影响；认领旧存档实体时补写 NoGravity，避免升空后被拽回地面。
            let mut g = Compound::new();
            g.insert("NoGravity".into(), Tag::Byte(1));
            let _ = ent.merge_nbt(host, g);
        }
        let bar_id = format!("wither_storm:bar_{id}");
        let players = level.online_players(host).unwrap_or_default();
        let (hole_open,hole_timer,hole_need)=read_hole(&tags);
        let saved_chase=host.entity(id).map(|e|chase::read(host,e,STAGE_PHASE[stage as usize])).unwrap_or_else(||chase::Chase::new(STAGE_PHASE[stage as usize]));
        setup_boss_bar(host, &bar_id, stage, &players);
        lock(&STORMS).insert(id, ServerStorm {
            stage,
            age: if stage == 0 {
                logic::startup_age(hp, BASE_HEALTH, STARTUP_TICKS)
            } else {
                STARTUP_TICKS + (stage as u64) * EVOLVE_TICKS
            },
            bar_id,
            last_hp: hp,
            dimension: dimension.clone(),
            look_yaw: 0.0,
            look_pitch: 0.0,
            consumed: if stage == 12 { consumed.min(STAGE_REQ[13] - 1) } else { consumed },
            tagged_consumed: consumed,
            final_torn: stage >= 15 && consumed >= FINAL_REQ,
            dying: core_defeated,
            death_ticks,
            recovery_ticks,
            resummon_grace: if stage>=9&&!core_defeated&&recovery_ticks==0{logic::resummon_grace_from_tags(&tags)}else{0},
            lethal_pending: false,
            core_id: None,
            hurt: 0,
            core_hp: 0.0,
            head_roar: [0;3],
            next_roar: 120,
            head_bite: [0;3],
            eat_anim: 0,
            evolve_anim: 0,
            vx: 0.0,
            vy: 0.0,
            vz: 0.0,
            target_id: None,
            last_target_pos: None, head_rays: [None;3], beam_contacts:Vec::new(), head_ray_stage: 255,
            chase: saved_chase, hole_open, hole_timer, hole_need,
            shot_cd: 20,
            head_injury: [0; 3],
            head_hits: [0; 3],
            head_need: [0; 3],
            head_atk_cd: [0; 3],
            head_roar_cd: [260, 360, 440],
            pickup_cd: [0; 3],
            shake: 0,
        });
        if let Some(ent_ref) = host.entity(id) {
            let _ = ent_ref.set_render_bounding_box(host, Some(logic::storm_render_bounds()));
            if let Some(living) = host.living(ent_ref) {
                let _ = living.set_attribute_base(host, "minecraft:armor", armor_for(stage));
                let _ = living.set_attribute_base(host, "minecraft:attack_damage", 3.5);
                let _ = living.set_attribute_base(host, "minecraft:movement_speed", 0.0);
                let _ = living.set_attribute_base(host, "minecraft:follow_range", 120.0);
                let _ = living.set_attribute_base(host, "minecraft:knockback_resistance", 0.6);
            }
        }
        if core_defeated{
            let _=ent.add_tag(host,"ws_core_defeated");let _=save_collapse_checkpoint(host,ent,death_ticks);
            if let Some(owner)=ent.uuid(host){record_victory(host,owner,logic::VictoryStatus::CoreDestroyed);}
        }
        set_stage_tag(host, ent, stage, stage);
        if emergency_marked{emergency::adopted(host,ent,stage,consumed,emergency_repair);}
        sync_state(host, id, stage, 0.0, 0.0, level);
    }
}
}

#[cfg(test)]
mod head_slot_tests {
    use super::*;
    #[test]
    fn head_attack_option_never_opens_an_inactive_slot(){
        for stage in 0..=16{
            for slot in 0..5{
                assert!(!can_attack_head(false,stage,slot));
                assert_eq!(can_attack_head(true,stage,slot),STAGE_PHASE[stage as usize]>1&&slot<active_head_slots(stage));
            }
        }
    }
    #[test]
    fn fluid_jobs_cannot_cross_entity_reuse_or_dimensions(){
        assert!(fluid_job_matches(123,"minecraft:overworld",Some(123),"minecraft:overworld"));
        assert!(!fluid_job_matches(123,"minecraft:overworld",Some(124),"minecraft:overworld"));
        assert!(!fluid_job_matches(123,"minecraft:overworld",Some(123),"minecraft:the_nether"));
        assert!(!fluid_job_matches(123,"minecraft:overworld",None,"minecraft:overworld"));
    }
    #[test]
    fn injured_head_animates_without_shaking_other_heads() {
        let id=u32::MAX-21;
        let state=ClientStorm { stage:9, injured: 1<<1, ..Default::default() };
        let _=step_head_anim(id,&state,0.);
        let h=step_head_anim(id,&state,1.);
        assert!(h[1].shake>0. && h[1].roll().abs()>0.0001);
        assert_eq!(h[0].shake,0.); assert_eq!(h[2].shake,0.);
        lock(&STORM_ANIM).remove(&id);
    }
    #[test]
    fn head_flash_and_injury_are_independent() {
        let id=u32::MAX-24;
        let state=ClientStorm{stage:9,head_flash:[0,0,8],..Default::default()};
        let _=step_head_anim(id,&state,0.);
        let h=step_head_anim(id,&state,1.);
        assert_eq!(h[0].shake,0.); assert_eq!(h[1].shake,0.); assert!(h[2].shake>0.);
        assert_eq!(head_render_state(0,false),(0xFFFFFF,true));
        assert_eq!(head_render_state(8,false),(0xFF6767,true));
        assert_eq!(head_render_state(0,true),(0xFFFFFF,false));
        assert_eq!([head_hit_flash(12),head_hit_flash(8),head_hit_flash(4),head_hit_flash(0)],[8,4,0,0]);
        lock(&STORM_ANIM).remove(&id);
    }
    #[test]
    fn head_requirements_vary_and_early_threshold_is_invalid_after_growth() {
        let mut early=std::collections::BTreeSet::new(); let mut late=std::collections::BTreeSet::new();
        for seed in 0..12 {early.insert(head_hit_requirement(3,seed));late.insert(head_hit_requirement(4,seed));}
        assert_eq!(early.into_iter().collect::<Vec<_>>(),vec![1,2]); assert_eq!(late.into_iter().collect::<Vec<_>>(),vec![3,4,5]);
        assert!(!valid_head_requirement(4,2)); assert!(!valid_head_requirement(3,3)); assert!(!valid_head_requirement(4,0));
        assert!(!head_beam_active(13,1,0,false)); assert!(!head_beam_active(9,0,0,true)); assert!(head_beam_active(9,0,0,false));
    }
    #[test]
    fn h3_flash_payload_is_bounded_and_legacy_compatible() {
        let base="1,9,0,0,0,0,0,0,0,0,0,0,0";
        let slots="0,0,0,0,0,0,-1,0,0,0,0,0,0,-1,0,0,0,0,0,0,-1";
        let legacy=format!("{base},H2,{slots},2,4");
        let p=legacy.split(',').collect::<Vec<_>>(); assert_eq!(parse_head_flash(&p).unwrap(),[0;3]);
        let h3=format!("{base},H3,{slots},2,4,0,8,5");
        let p=h3.split(',').collect::<Vec<_>>(); assert_eq!(parse_head_flash(&p).unwrap(),[0,8,5]); assert_eq!(parse_mouth_masks(&p).unwrap(),Some((2,4))); assert!(parse_head_slots(&p).is_ok());
        let bad=format!("{base},H3,{slots},2,4,0,9,5"); assert!(parse_head_flash(&bad.split(',').collect::<Vec<_>>()).is_err());
    }
    #[test]
    fn mouth_actions_are_independent_of_beam_presence_and_legacy_fallback() {
        let id=u32::MAX-22;
        let state=ClientStorm {stage:9,flags:12,heads:Some([None;3]),mouth_masks:Some((2,4)),..Default::default()};
        let _=step_head_anim(id,&state,0.);
        let h=step_head_anim(id,&state,1.);
        assert_eq!(h[0].mouth,0.);
        assert!(h[1].mouth>0. && h[2].mouth>h[1].mouth);
        let clean=ClientStorm{mouth_masks:Some((0,0)),..state};
        let closed=step_head_anim(id,&clean,2.);
        assert!(closed[1].mouth<h[1].mouth && closed[2].mouth<h[2].mouth);
        lock(&STORM_ANIM).remove(&id);
        let legacy=ClientStorm{flags:8,..Default::default()};
        let _=step_head_anim(id,&legacy,0.);
        assert!(step_head_anim(id,&legacy,1.).iter().all(|h| h.mouth>0.));
        lock(&STORM_ANIM).remove(&id);
    }
    #[test]
    fn mouth_masks_exclude_absent_heads() {
        assert_eq!(head_mouth_masks(9,[1,0,4],[0,2,0]),(5,2));
        assert_eq!(head_mouth_masks(13,[1,2,3],[0,2,2]),(1,0));
        assert_eq!(head_mouth_masks(4,[0,3,3],[4,2,2]),(0,1));
    }
    #[test]
    fn late_model_and_beam_slots_match_at_multiple_yaws() {
        let p=[20.,70.,-30.];
        for yaw in [0.,90.,180.,270.] {
            let anchors=head_anchors(p,yaw,9);
            assert_eq!(anchors.len(),3);
            for slot in 0..3 {
                let d=head_model_pos(9,slot);
                let root=HEAD.parts[0].offset;
                // Independent renderer matrix expansion, including body offset.
                let q=[-2.*3.*(d[0]+root[0]) as f64/16., 3.002-2.*3.*(d[1]+root[1]) as f64/16., 2.*3.*(d[2]+root[2]) as f64/16.];
                let a=(180.0_f64-yaw).to_radians();
                let expected=[p[0]+q[0]*a.cos()+q[2]*a.sin(),p[1]+q[1],p[2]-q[0]*a.sin()+q[2]*a.cos()];
                for j in 0..3 { assert!((anchors[slot][j]-expected[j]).abs()<1e-8); }
            }
            assert!(!head_beam_active(9,1,100,false));
            assert!(head_beam_active(9,2,0,false));
        }
        let a=head_anchors(p,0.,9); assert!(a[1][0]>p[0] && a[2][0]<p[0]);
        assert_eq!(head_anchors(p,0.,13).len(),1);
        assert_eq!(head_anchors(p,0.,4).len(),1);
    }
}


#[test]
fn head_packet_preserves_independence_and_rejects_invalid(){
    let base="1,9,0,0,0,0,0,0,0,0,0,0,0";
    assert!(parse_head_slots(&base.split(',').collect::<Vec<_>>()).unwrap().is_none());
    let msg=format!("{base},H1,1,10,20,30,45,60,-1,0,0,0,0,0,0,-1,1,-10,20,31,-45,30,12.5");
    let h=parse_head_slots(&msg.split(',').collect::<Vec<_>>()).unwrap().unwrap();
    assert_eq!(h[0].unwrap().target,[10.,20.,30.]);
    assert!(h[1].is_none());
    assert_eq!(h[2].unwrap().cutoff,Some(12.5));
    assert!(parse_head_slots(&msg.replace("12.5","NaN").split(',').collect::<Vec<_>>()).is_err());
    assert_eq!(parse_head_slots(&msg.replace("12.5","220").split(',').collect::<Vec<_>>()).unwrap().unwrap()[2].unwrap().cutoff,Some(220.));
    assert!(parse_head_slots(&msg.replace("12.5","270.1").split(',').collect::<Vec<_>>()).is_err());
    assert!(parse_head_slots(&msg.replace("1,9,","1,8,").replace("12.5","64").split(',').collect::<Vec<_>>()).is_err());
    assert!(parse_head_slots(&msg.replace(",H1",",H2").split(',').collect::<Vec<_>>()).is_err());
    assert!(parse_head_slots(&msg[..msg.len()-4].split(',').collect::<Vec<_>>()).is_err());
}

#[test]
fn fragment_packet_preserves_full_beam_and_obstacle_cut(){
    let target=[0.,64.,63.];let origin=[0.,64.,0.];
    let mut beam=logic::Beam::toward(origin,target,FRAGMENT_BEAM_LEN).unwrap();
    beam.truncate([0.,64.,21.]);
    let ray=HeadRay{target,beam,solid:Some([0,64,21]),cutoff:Some(21.),yaw:0.,pitch:0.};
    let msg=fragment_sync_message(42,0.,Some(ray),true);
    let parts=msg.split(',').collect::<Vec<_>>();
    assert_eq!(parts.len(),35);
    assert_eq!(parts[10],"21.00"); // legacy endpoint stays clipped
    let slots=parse_head_slots(&parts).unwrap().unwrap();
    assert_eq!(slots[0].unwrap().target,[0.,64.,63.]);
    assert_eq!(slots[0].unwrap().cutoff,Some(21.));
    assert!(slots[1].is_none()&&slots[2].is_none());
    assert!(parse_head_slots(&msg.replace("21.000","63.1").split(',').collect::<Vec<_>>()).is_err());
    let absent=fragment_sync_message(42,0.,None,false);
    assert!(parse_head_slots(&absent.split(',').collect::<Vec<_>>()).unwrap().is_none());
}
#[test]
fn h2_mouth_packet_with_no_beam_and_legacy_h1(){
    let base="1,9,0,0,0,0,0,0,0,0,0,0,0";
    let slots="0,0,0,0,0,0,-1,0,0,0,0,0,0,-1,0,0,0,0,0,0,-1";
    let h2=format!("{base},H2,{slots},2,4");
    let parts=h2.split(',').collect::<Vec<_>>();
    assert_eq!(parse_mouth_masks(&parts).unwrap(),Some((2,4)));
    assert!(parse_head_slots(&parts).unwrap().unwrap().iter().all(Option::is_none));
    let h1=format!("{base},H1,{slots}");
    assert_eq!(parse_mouth_masks(&h1.split(',').collect::<Vec<_>>()).unwrap(),None);
    assert!(parse_head_slots(&h1.split(',').collect::<Vec<_>>()).is_ok());
    for bad in ["8,0","0,255","-1,0","a,2"]{
        let packet=format!("{base},H2,{slots},{bad}");
        assert!(parse_mouth_masks(&packet.split(',').collect::<Vec<_>>()).is_err());
    }
}

#[cfg(test)]
mod flaming_skull_speed_tests {
 use super::*;
 #[test]
 fn actual_native_motion_scales_without_changing_normal_skulls(){
  let mut r=server_config::current();
  r.flaming_skull_speed_modifier=2.0;
  for (blue,expected) in [(false,1.7),(true,1.6)] {
   let n=storm_skull_nbt(None,[0.,0.,0.],[3.,4.,0.],server_config::flaming_skull_speed(r,blue),blue,true);
   let Some(Tag::List(v))=n.get(&"Motion".into()) else{panic!("missing native Motion")};
   let get=|i:usize|match &v[i]{Tag::Double(bits)=>f64::from_bits(*bits),_=>panic!("non-double Motion")};
   let speed=(get(0).powi(2)+get(1).powi(2)+get(2).powi(2)).sqrt();
   assert!((speed-expected).abs()<1e-12);
   assert!((get(0)/get(1)-0.75).abs()<1e-12);
   assert_eq!(n.contains_key(&"dangerous".into()),blue);
  }
  let n=storm_skull_nbt(None,[0.,0.,0.],[0.,0.,1.],1.05,false,false);
  assert_eq!(n.get(&"Motion".into()),Some(&Tag::List(vec![Tag::Double(0),Tag::Double(0),Tag::Double(1.05f64.to_bits())])));
  assert!(!n.contains_key(&"Tags".into()));
 }
}

#[cfg(test)]
mod bowels_checkpoint_tests{
 use super::*;
 #[test]fn legacy_and_full_config_range_hole_checkpoints_recover(){
    for (open,elapsed,need) in [(false,0,0),(false,600,7200),(true,11999,11999),(false,40000,40799),(true,40799,40799),(true,0,0)]{
        let tag=format!("ws_hole_{}_{}_{}",open as u8,elapsed,need);
        assert_eq!(read_hole(&[tag]),(open,elapsed,need));
    }
    for bad in ["ws_hole_0_40800_40799","ws_hole_1_40799_40800","ws_hole_2_0_0","ws_hole_0_1_0","ws_hole_0_invalid_0"]{
        assert_eq!(read_hole(&[bad.into()]),(false,0,0));
    }
 }
}

#[cfg(test)]
mod bowels_entry_geometry_tests{
 use super::*;
 #[test]fn random_candidates_stay_on_real_plan_floor_and_avoid_future_geometry(){
  for arena in [[0,0],[256,512],[262144,262144]]{
   for layout in [1,2,3]{
    let plan=build_bowels_plan(arena,layout);
    assert_eq!(logic::bowels_entry_candidates(arena,0).len(),16);
    let blocks:std::collections::HashSet<_>=plan.blocks.iter().map(|(p,_)|*p).collect();
    for seed in 0..72{
     for p in logic::bowels_entry_candidates(arena,seed){
      let b=p.map(|v|v.floor()as i32);
      assert!(blocks.contains(&[b[0],127,b[2]]),"{arena:?} {layout} {p:?}");
      assert!(!blocks.contains(&b)&&!blocks.contains(&[b[0],129,b[2]]),"{arena:?} {layout} {p:?}");
     }
    }
   }
  }
 }
}
