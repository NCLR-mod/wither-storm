# 凋零风暴（wither_storm）— NCLR 移植

当前版本：1.64.47-preview。最新已实现机制、实际构建与未实机验证范围见 [CHANGELOG.md](CHANGELOG.md)。下方为历史 v1.32 及之前的变更记录。

基于 Cracker's Wither Storm Mod 1.20.1-4.2.1 反编译源码与资源进行的 NCLR/Horizon（1.21+）移植。

## v1.32 新增

- **每次进世界都重盖一座小屋**：小屋改成按玩家持久化数据（`PlayerPersisted` 下的 `wither_storm_hut` 记录：小屋中心/原点/标记方块坐标、维度）记住。进世界时若同维度且标记方块（模板里的 `command_block`，各群系坐标不同，由建屋时从模板里自动定位）仍在，就认领回原小屋；标记被拆掉则封存（`HUT_SEALED`）不再重盖；用风暴核心破壳召唤后也会封存。只有“没有任何记录且未封存”才会建小屋，重试上限 60→30。
- **小屋泡在水里**：根因有两条。① 选址时 `surface_y` 会跳过水往下取海床高度、`watery` 又只查脚下方块本身，结果海床被当成平地；现在 `column_dry` 要求中心与四角自地面起 3 格内不能有液体/冰/气泡柱/海草/海带/树叶，且 `surface_y` 不再穿过水与植被，候选点由 8 个扩到 16 个、只在“干且够平”时建。② `place_table` / `place_platform_floor` 原来用 ordinal 0 状态的 `BlockStateRecord` 放方块，palette 里大量 stairs/slab/fence/wall/door/trapdoor/ladder/vine/glass_pane/button 等带 `waterlogged` 属性的方块 ordinal 0 正好是 `waterlogged=true`；现在统一改用引擎 `block_state_default()` 取默认状态。
- **召唤出的风暴没有模型**：v1.31 及以前用旧 SDK（sdkfinal）编的 wasm，`EntityRenderState` 只有 `id/partial/age/yaw/pitch/living`，而 26.3 游戏的渲染状态还多 `item`、`values` 字段 → guest 解码后剩字节 → 日志 `data left over after the value`，引擎把该渲染器一直禁用直到资源重载。现在改用与 26.3 游戏配套的 SDK c666da0 重新编译（`Cargo.toml` 指向 `.horizon/sdk/api/crates/horizon-mod-api`，`sdk = "c666da0…"`），`StormRenderer::submit` 签名不变、无需改代码。
- **新 SDK 兼容层**：新 SDK 会把很多宿主调用具名导入、并在 `CALLS` 里声明全部 1046 个导出方法，其中 5 个 stock entity layer 调用和大量导出是本游戏没有的，会被整包拒载。`tools/patch_sdk_compat.py` 在编译前把 5 个调用改回按 id 的 `host()` 通道，并让 `CALLS` 只声明本模组实际实现的方法（`tools/implemented_exports.txt`，共 13 个）。
- **打包**：在只含 `src/assets/data/icon.png/Cargo.toml/Cargo.lock/horizon-mod.toml/.horizon` 的干净目录里编译（`README.md` 等杂项不能进包——游戏加载器遇到多余包路径会整包拒载）。注意：vm 的 4GB 内存编不动 `horizon-mod-vocab`，实际编译在 Windows 本机完成。

## v1.31 新增

- **一次点击召唤出多只**：`use_item` 在同一帧被引擎重复派发（移动端长按/双触发）时会连续召唤。现在加了两道闸：全局节流 40 tick（同一次点击只认一只）+ 每个玩家 200 tick（10 秒）召唤冷却，冷却期间 action bar 显示剩余秒数；`STORMS` 上限仍然保留。
- **小屋会盖到风暴头上**：`place_storm_hut` 如果候选点 40 格内已有风暴就跳过该点，避免又把模型埋进墙里。
- **小屋选址变聪明**：以前只认出生点正东 26 格，落到海里/悬崖上也照盖（截图里那座小屋就泡在海岸浅水里）。现在按“东/西/南/北/东南…”8 个候选点依次试，要求落点不是水/岩浆/冰/树叶，且四角与中心高差 ≤4 格；都不满足才退回第一个非水候选点。

## v1.30 新增

- **风暴模型被小屋埋掉**：v1.29 召唤时把整栋 15×18×13 的 `storm_spawn_platform` 原地盖在风暴位置上（`cy = pos.y-1`，模板 y=0 是地板、往上 18 层实心墙），2.5 格宽的风暴整个被砖墙包住，所以“只见建筑不见模型”。现在召唤不再盖整栋屋子：站在小屋附近召唤时，风暴从**屋心破壳**（`carve_hut` 掏空屋身与屋顶、保留屋基和四角残墙，配 formidibomb 闷爆音效与粒子）；不在小屋附近时只在脚下铺**平台地面那一层**（模板 y≤2）。
- **进世界没有结构小屋**：wasm 模组不能注册 worldgen structure，所以改成运行时补：`server_tick` 每 40 tick 检查一次，在玩家出生点东侧 26 格按生物群系选变体把 `storm_spawn_platform` 建出来（先掏空占位空间，免得屋里有树干），并给一次 action bar 提示 + 音效。换世界/区块被重置时用模板 (6,1,6) 的 `structure_block` 做存活校验，消失就重建（最多重试 60 次）。
- **Boss 血条还原原版凋零**：名字不再带 `· 阶段 N` 后缀，就是 `凋零风暴`；`play_boss_music` 由 false 改 true；紫条 + Progress + 不压暗屏幕 + 不生成世界迷雾，与香草凋零的 Boss 条一致（阶段信息仍在 `/witherstorm status` 里）。

## v1.29 新增

- **修“无法创建世界”的致命错误**：26.3 引擎把数据包谓词改成**按 `type` 分发**（`registry_graph/fields.rs`：缺 `type` 就报 `No key type in predicate`，一条就让整个数据包加载 abort，服务器反复 shutdown）。`advancement/inside_bowels.json` 的 `criteria.visit.conditions.player[0]` 与 `defeat_storm.json` 的击杀条件已改成 `{"type":"minecraft:entity_properties", ...}`，实体子谓词键统一带命名空间（`minecraft:location` / `minecraft:entity_type`）——引擎 `entity()` 是按子谓词 id 匹配键的，旧的裸 `type` 键永远判 false。
- **配方配料改裸物品 id**：引擎只认 `"minecraft:diamond"`、`"#minecraft:planks"`、字符串数组，或带 `type` 的对象；`{"item": ...}` 会报 `invalid ingredient (unresolved tag or malformed input)` 并被整条丢弃（连 `minecraft:diamond` 也报）。62 份配方已全部归一。
- **战利品表剥掉引擎不支持的旧条件**：引擎只读 pool/entry 的单数 `condition` 与 `modifier`，且没有 `survives_explosion` / `match_tool` / `block_state_property` / `table_bonus`；照搬这些条件会让判定恒 false、方块挖掉什么都不掉。现已统一剥掉，保证每块稳定掉本体（双台阶因此只掉 1 个，属于已知偏差）。tainted_stone 改为默认掉圆石。
- **新增 `tools/normalize_data.py`**（幂等，已接入 `build.sh`）与 audit 第 13–15 项：旧 `condition` 键、配料形态、进度谓词 `type` 与实体子谓词白名单，防回归。

## v1.28 新增

- **`minecraft:chain` → `minecraft:iron_chain`**：铜时代版本把铁链改名了，结构调色板里 2 处旧 id 又让注册期 abort。改名表（`extract_structures.py`）与 audit 的已移除 id 黑名单同步加 `chain`。
- 用引擎 datafix 里的 258 条改名对反查全部 174 个结构 id：剩下的 `melon` / `light_gray_bed` / `wither_skeleton_skull` 命中都是 1.12 时代的老映射，现代 id 本身合法，不用动。

## v1.27 新增

- **结构调色板里的 `minecraft:grass`**：1.20.3 起植物“草”改名 `minecraft:short_grass`，旧 id 让注册期直接 abort（`mod wither_storm requested unknown block minecraft:grass`），整包数据加载失败。已全部改成 `short_grass`（5 处），`tools/extract_structures.py` 内置 RENAME 表，重新生成结构化时自动改名。
- `tools/audit.py` 增加已移除 id 扫描（grass / grass_path / zombie_pigman / scute / sign / wall_sign），扫 `src/*.rs` 与 `data/**/*.json`。

## v1.26 新增

按引擎 `BlockStateDefinition::bind` 的真实语义（一个 variant 键只绑定第一个匹配状态，未知属性键被静默跳过）重查全部 60 个方块的 blockstate：

- **formidibomb / super_tnt**：原版 TNT 只有 `unstable` 一个属性，没有 `facing`。formidibomb 的 8 个键全被跳过 → 两个状态全无模型；super_tnt 只绑到 `unstable=false`。改成 `unstable=false|true` 两个键。
- **tainted_leaves**：模板 oak_leaves 有 `distance/persistent/waterlogged` 共 28 个状态，原来只有一个空键，只绑到 1 个。补齐 28 个。
- **6 个带朝向的装饰方块**（bone_pile / skeleton_wall / skull_ceiling / zombie_lying / zombie_sitting / zombie_wall）：模板是 stone（无属性），但 blockstate 写了 `facing`，键全部失效 → 无模型。模板改挂 `carved_pumpkin`（同为满块、有 facing），朝向保留。
- **腹腔生物群系 carvers 写成 `{}`**，1.21 要求列表 → 改 `[]`（否则维度生物群系解码失败）。
- **5 条字幕仍是旧命名空间** `witherstormmod.subtitle.*` → 改 `wither_storm.subtitle.*`；补 15 条中文字幕。
- **hardened_flesh_block 缺战利品表** → 挖掉不掉落，已补。
- `tools/audit.py` 第 9 项升级为严格状态空间校验：变体键必须是模板真实属性值，且每个状态都必须被绑定；另加战利品表覆盖、字幕键、生物群系字段形状检查（共 13 类）。

## v1.25 新增

- **修复启动即失败**：`tainted_smooth_sandstone_wall` 原本挂 `minecraft:smooth_sandstone_wall`，原版没有这个方块（只有平滑砂岩的台阶和楼梯），导致整个数据包加载中断、所有方块物品都不出现。改挂 `minecraft:sandstone_wall`。
- `tools/audit.py` 增模板存在性校验：对照 `tools/vanilla_ids.txt`（从引擎协议 id 表导出的 1821 条原版 id），`horizon/block`、`horizon/item` 里任何 `minecraft:` 模板写错直接构建失败。

## v1.24 新增

- **blockstate 状态覆盖修补**：5 组楼梯原 40 个变体缺 `waterlogged`（进水后变紫黑块），补到 80；`tainted_door` 32→64 补 `powered`；`tainted_trapdoor` 16→64 补 `powered`/`waterlogged`；`tainted_fence_gate` 16→32 补 `powered`。
- `tools/audit.py` 增状态覆盖检查：按方块模板的属性清单核对 blockstate 变体是否给全（multipart 型跳过），漏属性直接构建失败。

## v1.23 新增

- **数据包升到 1.21 格式**：62 份配方 `result` 由 `{"item"}` 改 `{"id"}` 并去掉 `show_notification`；4 条进度 `display.icon` 改 `"id"`；腹腔维度 flat 生成器改 `structure_overrides: []`；腹腔生物群系按 1.21 codec 重写（`has_precipitation`、八类 `spawners`、`ambient_sound`/`mood_sound` 提到顶层）。
- **补齐 58 个物品模型定义** `assets/wither_storm/items/*.json`（1.21.4 起物品模型定义独立于 `models/item`，缺失物品会显示紫黑块）。
- `tools/audit.py` 增两项：物品模型定义齐全性、创造物品栏与物品定义一一对应。

## v1.22 新增

- **静态资源自检** `tools/audit.py`：校验 `play_sound` / `play_block_sound` / `play_music` 里引用的每个音效事件都在 `sounds.json`；`lib.rs` 与配方引用的方块/物品 id 都已登记；中英 lang 有对应方块与物品名；进度文件的 `parent` 存在。已接入 `build.sh`，有问题会先报错再产出。
- **`/witherstorm help`**：0 权限命令，列出全部 9 条子命令及用途。
- 当前计数：60 种方块、96 个物品定义（含方块物品）、65 组音效、62 份配方、4 条进度。

## v1.21 新增

- **吞掉生物**：阶段 ≥9 时，被拖到本体 4 格内的非玩家生物直接被吞（`out_of_world`），吞噬量按目标最大生命 /4 结算（下限 6），播 `wither_storm_bite` 并出粒子；凋零共生体免疫（不会被自己人吃掉）。
- **牵引光束**：24 格内玩家获得朝本体的水平牵引（0.22 强度，不改竖直速度）；12 格内生物继续被吸过去。
- **崩解抖动**：阶段 14–17 的模型在渲染时叠加正弦位移与 ±2.2° 偏航抖动，近似原版分块掉落动画。

## v1.20 新增

- **核心战护卫**：阶段 ≥14 命令方块核心暴露期间，每 100 tick（5 秒）在核心周围 3.5 格刷出「凋零共生体」（`minecraft:wither_skeleton` + `ws_minion` / `ws_parent_<id>` 标签，常显名字），场上最多 6 只，避免单刷核心太轻松。
- **生命周期**：核心被摧毁时同维度所有 `ws_minion` 一起清除；护卫不会被凋零感染（`infect_nearby` 跳过该标签），也不会被风暴当成吞噬目标。

## v1.19 新增

- **成就树**：`data/wither_storm/advancement/` 四条——凋零风暴（根，进入世界即解锁）、陨落的暴君（击杀凋灵类）、腐化之地（获得腐化粉尘）、腹中之物（进入腹腔维度）。全部用原版触发器（tick / player_killed_entity / inventory_changed / location），中文标题描述已进 lang。
- **性能**：腐化采样前先检查 96 格内是否有玩家，无观察者直接跳过；风暴走远后不再持续刷方块写入。
- **TESTING.md**：按模块排的实机验证清单（召唤/阶段、战斗反馈、腐化、凋零病与患病生物、腹腔维度、方块物品配方、音效、稳定性），并列出已知限制。

## v1.18 新增

- **患病生物（sickened 近似）**：被风暴感染的生物立刻改名为「患病的<原名>」（名称常显）、最大生命降到 70%、获得缓慢 I 与虚弱 I（原来给的速度 I 去掉），仍保留发光以便辨认；原始最大生命写进 `ws_mx_<值>` 标签。
- **净化联动**：金苹果煲治愈玩家时，同时治愈 16 格内所有被感染生物——移除标签、去掉「患病的」前缀、清除凋零/缓慢/虚弱、按标签恢复原最大生命，并在动作栏报告治愈数量。
- 说明：原版是独立实体类型 `witherstormmod:sickened_*`，wasm 模组无法注册实体类型，因此用「改名 + 属性削弱 + 标签」近似，视觉模型仍是原版生物。

## v1.17 新增

- **7 种召唤平台变体**：默认/沙漠/雪原/丛林/针叶林/草原/森林，全部由 `tools/extract_structures.py` 从原版 nbt 生成；召唤时用 `LevelRef::biome_at` 读召唤点生物群系自动选型（沙漠系、雪原系、丛林系、针叶林系、草原系、森林系各有多群系匹配）。
- **三档超级信标金字塔**：`beacon_no_supports` / `beacon_supports` / `beacon_maxed` 三张表各自成常量，`/witherstorm beacon <no|supports|max>` 在脚下铺出。
- **统一结构放置器**：`place_table` 只按方块默认状态写入并只发客户端更新；所有结构的方块 key 在注册期一次缓存进 `STRUCT_KEYS`。

## v1.16 新增

- **召唤平台**：用 `tools/extract_structures.py` 直接解析原版 `storm_spawn_platform.nbt`（15×18×13，3488 方块，剔除空气后 934 块），生成 `src/structures.rs` 的方块表；召唤风暴时连同清空一起铺到落脚点，材质照原版（黑石、抛光黑石、书架、深色橡木、砖、玻璃板等）。
- **腹腔基座**：同样解析 `bowels_podium.nbt`（11×13×11，496 块），玩家首次进入腹腔维度时在 (8,128,8) 铺出，落点在基座南侧 18 格处。
- **调试命令**：`/witherstorm platform` 在脚下直接铺平台，方便检查结构效果。
- 限制：nbt 里的方块属性（朝向、半砖类型）被丢弃，统一按方块默认状态放置， staircase 与 slab 朝向统一朝北。

## v1.15 新增

- **腹腔成为独立维度**：模组自带 data pack 注册 `wither_storm:bowels`——维度类型照原版（无天空光、有天花板、固定 18000 时间、环境效果借用下界），flat 生成器铺 128 层 `hardened_flesh_block`，生物群系沿用原版腹腔雾色与环境音。
- **真实吞噬**：阶段 ≥14 时走进本体内侧（半径 6.5，阶段 ≥15 为 9，纵向 −8~+30）会被 `teleport_to_level` 送进腹腔维度，落点 (8.5, 129, 8.5)；进入时播 `bowels_transport`。
- **腹腔内体验**：持续压黑 + 反胃，每 3 秒 `bowels_loop`、每 6 秒 `bowels_tremble`、每 2 秒 `bowels_mood` 并受 1.5 凋零伤害。
- **脱出**：风暴被击败、或滞留超过 60 秒，自动送回进入前的坐标与维度；`/witherstorm exit` 可手动救援腹腔内的玩家。

## v1.14 新增

- **腐化系统（原版 tainting）**：阶段 ≥2 起，风暴每 10 tick 在自身周围采样一批柱状位置（半径 14 + 阶段×4，上限 64），从顶部往下找到第一块固体，按原版 52 条 tainting 规则替换为腐化方块，并向下连带腐化 1–3 格形成厚度。
- **映射覆盖**：石类→腐化石头、土类→腐化泥土、沙/红沙→腐化沙子、圆石系→腐化圆石、各类木板→腐化木板、原木/菌柄→腐化原木、树叶→腐化树叶、玻璃/玻璃板→腐化玻璃、南瓜/雕刻南瓜/南瓜灯、蘑菇类→腐化蘑菇、砂岩系→腐化砂岩、火把→腐化火把；水/岩浆/基岩/屏障与模组自身方块不参与。
- **调试命令**：`/witherstorm taint <半径>` 以玩家为中心强制腐化一片区域，报告实际替换方块数。

## v1.13 新增

- **腹腔空间**：阶段 ≥14 走进风暴本体内侧（半径 6.5 格，阶段 ≥15 为 9 格，纵向 −8~+30）会被吞下——获得压黑与反胃效果、播放原版腹腔循环音（bowels_loop / bowels_tremble / bowels_mood）并每 2 秒受 1.5 点凋零伤害；离开后动作栏提示“爬了出来”。
- **腹腔音效**：追加移植 5 组 bowels 音效（30 个 ogg，1.6MB），音效事件总数 65。
- **核心受击反馈**：腹腔命令方块核心掉血时播原版 `command_block_damage`，血量低于 40% 改播 `command_block_cracks`，并带碎屑粒子。
- **着陆清场**：召唤时清出半径 5 的球形空腔（保留基岩/屏障），避免巨型模型埋在方块里。

## v1.12 新增

- **本体状态染色**：渲染时按服务端同步的状态给整套模型染色——受击红白闪烁、成形保护期（出生 100 tick）偏紫冷光、拆解/撕裂死亡过场橙红灼闪（原版用 hurt_overlay / invulnerable / exploding 贴图实现，这里用 0xRRGGBB 染色近似）。
- **触手鞭打**：阶段 ≥6 每 40 tick 横扫身周玩家，12 格（阶段 ≥9 为 22 格）内最多命中 4 人，造成 3 + 0.35×阶段 的魔法伤害并把玩家推开，播放原版触手尖刺音效与粒子。
- **状态同步扩展**：`wither_storm:sync` 载荷由 `id,stage,yaw,pitch` 扩为 `id,stage,yaw,pitch,hurt,flags`，受击当 tick 立即推送。

## v1.11 新增

- **超级信标 / 辅助信标可用**：空手右键点亮，超级信标给 24 格内玩家再生 II + 抗性 I + 力量 II（30 秒冷却），辅助信标给 16 格内伤害吸收 II + 速度 I（20 秒冷却）；冷却中右键显示剩余秒数，并播放原版信标充能/熄灭音效。
- **凋零病**：阶段 ≥3 起，风暴半径（20+阶段×2，上限 56 格）内的玩家逐级感染 I→III；I/II/III 级分别对应凋零 I/II/III，III 级额外缓慢 I 与每 3 秒 2 点凋零伤害；离开风暴 10 秒后每 10 秒降一级。
- **金苹果煲联动**：使用后一次性清空凋零病等级，动作栏显示净化了几级。

## v1.10 新增

- **原版音效移植**：从 CWSM 4.2.1 资源包移植 60 组音效事件、115 个 ogg（8.4MB），命名空间改写为 `wither_storm`，并同步 55 条中文字幕键（`wither_storm.subtitle.*`）。
- **全链路换用原版音源**：召唤咆哮、阶段成长（evolves/thump）、受击、死亡、牵引光束、吞噬撕咬、命令方块激活/召唤/摧毁、最终炸弹爆炸、最终之刃释放、护身符绑定、金苹果煲治愈，均由原版音效替代原版占位音。
- **原版最终 BOSS 主题曲**：风暴进入完全体（阶段 14）时以 Music 声道切入 `wither_storm:wither_storm_final_boss_theme`。
- **凋零感染**：阶段 ≥6 每 3 秒把 24 格内最多 2 只（阶段 ≥14 为 4 只）生物改造成共生体——带发光、加速 I、抗性 I 与 `ws_infected` 标签，播放原版感染音效与粒子；被感染的生物死亡掉落污浊粉。

## v1.8 新增

- **巨型阶段齐射**：阶段 ≥9 每 60 tick 向 64 格内最近玩家从头部齐射 3 枚凋灵头颅（`minecraft:wither_skull`，按方向设置 Motion 直线飞行并带轻微横向散布），伴随射击音效和粒子。

## v1.7 新增

- **护身符与相位仪功能**：右键使用会扫描全部凋零风暴，读取标签解析阶段，播报最近风暴的距离、阶段与当前/最大生命值（无风暴时给出提示），并播放紫水晶音效。相位仪与护身符复用同一追踪逻辑。

## v1.6 新增

- **方块扩展至 60 种**：新增超级信标、辅助信标（模板为原版信标，具备信标功能与原版自定义模型）、超级 TNT、最终炸弹（模板为原版 TNT，外观与爆炸行为继承模板）、6 种腐化雕像（骨堆/骷髅墙/骷髅吊顶/腐化僵尸坐像/壁像/卧像，模板为石质装饰方块）、凋零痰块（模板为粘液块）。全部带原版方块状态、模型、贴图、物品模型、中文名与可用的战利品表。

## v1.5 新增

- **腐化木方块补全**：新增腐化木门、腐化按钮、腐化压力板、腐化墙火把、盆栽腐化蘑菇，共 49 种原版方块（含对应战利品表）。
- **出生成形保护**：风暴召唤后的前 100 tick 处于成形状态，免疫一切伤害，并周期性播放导路激活音效与成形粒子（对应原版出生无敌阶段）。

## v1.4 新增

- **完整战利品掉落**：击败凋零风暴掉落风暴核心 ×1、凋零碎肉 ×3、凋零骸骨 ×2、污浊粉 ×4；阶段 ≥14 的完全体额外掉落风暴之星 ×1 与凋零蜘蛛眼 ×2（环绕风暴落点散开）。

## v1.3 新增

- **最终之刃右键技能**：右键以自身为中心 6 格范围引爆，对目标造成 18 点爆炸伤害并击退、播放爆炸音效与粒子（原版为蓄力释放，此处为简化主动释放）。
- **新增物品**：相位仪（Phasometer）、末影珍珠弩（Crossbow Ender Pearl），补齐原版贴图与中英文名。
- **生存可合成补充配方**：新增 5 份简化合成配方（风暴之眼、金苹果煲、护身符、命令方块剑、命令方块镐），均使用已移植物品与普通原版材料，方便生存流程体验（非原版超级信标配方）。

## v1.2 新增

- **风暴之眼右键技能**：手持「风暴之眼」右键向前方扇形区域（8 格、约 ±75° 锥形）释放冲击爆发，对命中目标造成 14 点魔法伤害并击退、播放凋灵射击音效与粒子，并提示命中数量（原版为攻击触发的触手尖刺，此处改为右键主动释放的近似实现）。

## v1.1 新增

- **命令方块工具全档位**：补全木/石/铁/金/命令方块五档的命令方块剑、镐、斧、锄、锹共 23 件新工具（原版贴图与中文名，对应原版材质模板与耐久：59/131/250/32/2031）。
- **腐化方块扩展至 44 种**：新增去皮腐化原木/木、腐化砂岩变种（雕纹/切制/平滑/台阶/楼梯/墙）、腐化石台阶/楼梯/按钮/压力板、腐化雕刻南瓜、腐化蘑菇、腐化活板门等 19 种，均带原版方块状态/模型/贴图/战利品表。
- **原版配方扩展至 47 份**：在已移植物品/方块范围内自动纳入全部纯原版类型配方。

## v1.0 新增

- **原版战利品表与配方**：为 24 种已移植腐化方块补齐原版战利品表（精准采集/爆炸存活/掉落替换规则，如腐化石精准采集掉自身、否则掉圆石），并移植 21 份纯原版类型（有序/无序合成、熔炼、切石）原版配方（物品/方块引用已过滤为已移植内容）。
- 版本号升至 `1.0.0-preview`，汇总 0.1–0.9 全部能力。

## v0.9 新增

- **原版腐化方块移植（25 种）**：腐化石/土/沙/圆石/木板/原木/木/树叶/玻璃/玻璃板/栅栏/栅栏门/腐化砂岩/台阶/楼梯/墙/腐化尘块/腐化肉块/感染肉块/硬化肉块/腐化火把/腐化南瓜/腐化南瓜灯等，直接复用原版 jar 的方块状态、模型与贴图（命名空间改写为 `wither_storm`），方块行为使用对应原版模板（建筑、破坏、掉落等基础行为），并加入创造标签页与中英文名称。
- **驼背阶段吞噬生物/掉落物**：阶段 1–8 每 20 tick 吞噬周围半径随阶段增长的生物与掉落物（魔法伤害 + 计入吞噬量 + 粒子）。

## v0.8 新增

- **原版物品扩展**：从原版 jar 移植 12 件物品的原始贴图、模型与中英文名称并加入创造标签页：`风暴之眼`（Eye of the Storm）、`命令方块剑`、`命令方块镐`、`最终之刃`（Formidi Blade）、`护符`、`命令方块之书`、`金苹果炖菜`、`腐化之尘`、`凋零之骨`、`凋零之肉`、`凋零蜘蛛眼`、`凋零下界之星`。武器/工具使用原版剑镐模板与 `max_damage` 组件，其余使用对应原版物品模板（吃/堆叠行为继承模板）。
- 说明：本版物品为外观与基础属性移植，尚未实现原版专用右键技能（如风暴之眼蓄力、最终之刃强化、护符复活等）。

## v0.7 新增

- **腹腔命令方块核心（弱点机制）**：风暴进入阶段 14（内核完全暴露）后，在风暴腹腔位置生成一只发光、名牌「风暴命令方块」的静止核心（`ws_core` + `ws_parent_<风暴id>`，100 生命，免疫阳光/无声/无 AI）；核心存活期间风暴本体免疫一切伤害（包含 `/kill` 等普通伤害），必须摧毁核心才能让风暴进入拆解→崩解→撕裂死亡过场。核心生成时会向全服玩家提示；`/witherstorm status` 显示核心 ID 与存活状态。

## v0.6 新增

- **原版式死亡过场**：阶段 ≥9 的巨型风暴受到致命伤害时锁血 1 点并进入 140 tick 死亡演出：前 60 tick 切到拆解（Dismantled）、60–100 tick 切到进化吞噬者崩解、100–140 tick 切到撕裂（Torn），期间持续受击/雷声音效、粒子爆发、Boss 血条清空，结束后才真正死亡并走掉落结算。阶段 <9 的驼背体仍可直接击杀。
- **巨型阶段追击**：阶段 ≥9 时每 20 tick 向 64 格内最近玩家缓慢平移 0.45 格并转身面向目标（原版 phase 4+ 追踪飞行行为的近似），距离 ≤3 格时停止移动。

## v0.5 新增

- **吞噬驱动成长（对齐原版阈值）**：不再按固定时间自动进化，改为风暴每 20 tick 吞噬周围方块、巨型阶段吸附并吞噬附近生物，累积吞噬量达到阈值才进化下一子阶段。阶段阈值按原版 8 相位阈值（100 / 400 / 1200 / 18800 / 195000 / 351400 / 580800 / 2125000）在 18 个视觉子阶段间按子阶段中点规则展开；吞噬半径、数量和单位随阶段提升（早期半径 3 → 后期半径 12、每轮 24 块、96 单位/块）。
- **最终撕碎事件**：吞噬量达到原版最终阈值 2,125,000 时，播放雷暴/凋灵死亡音效、粒子爆发并全服提示“风暴内核完全暴露”。
- **持久化与指令**：实体标签 `ws_c_<吞噬量>` 每 5 秒同步并在进化时更新，重载后恢复吞噬进度；新增 `/witherstorm consume <数量>` 为当前风暴增加吞噬量（测试/调试用），`/witherstorm status` 显示 `吞噬量/下一阈值`，`/witherstorm stage` 会同步设置对应吞噬阈值。

## v0.4 新增

- **原版参数触手系统**：从原版 `TentacleModel.populateDefinition` / 各阶段 `configureTentacles` 离线提取 12 组共 81 根触手（Pregnant 3、Hunchback3_1/3_2 各 3、Destroyer 5、EvolvedDestroyer 7、IntermediateEvolvedDestroyer / IntermediateDevourer / Devourer / Dismantled / IntermediateEvolvedDevourer / EvolvedDevourer / Torn 各 9）；每根触手按原版 6 节盒链（12→10→8→6→4→2 宽）逐节旋转摆动，含独立 scale/速度/双轴基础角/偏移与 reach；阶段 6–8 额外绕 X 轴前倾 20°。
- **阶段模型映射修正**：按原版 `WitherStormRenderer.fetchModel` 修正 14–17 阶段：14 拆解（Dismantled）、15 中间进化吞噬者（IntermediateEvolvedDevourer）、16 进化吞噬者（EvolvedDevourer）、17 撕裂（Torn）；阶段名与血条/指令同步更新。
- **头部追踪**：服务端每 20 tick 计算最近玩家相对风暴身体的偏航/俯仰角（钳制 ±75°/±40°），随状态同步到客户端，主头与三巨头实时朝向玩家。
- 新增可复现提取脚本 `tools/extract_tentacles.py`（支持嵌套花括号参数的 Java 调用解析）。

## v0.3 新增

- **真实 Boss 生命与阶段护甲（对齐原版数值）**：
  - 初始 400 生命（`minecraft:max_health`，NBT `Attributes` 按 NCLR 1.21 的 `{id, base}` 格式），进入阶段 9（原版 phase 4）后上限提升到 1024（原版 400 + 624）。
  - `living_damage_pre` 中按原版护甲公式减伤：phase 0–3 护甲 8，phase 4+ 为 `8 + (phase+1)*2`；受击无敌帧 8 tick。
  - Boss 血条实时显示当前生命百分比，名称随阶段/子阶段变化。
- **成长与吞噬**：每 80 tick 推进一个子阶段（共 18 个视觉子阶段）；阶段 ≥6 每 20 tick 清除周围半径 5→11 的方块；阶段标签 `ws_stage_N` 与 `wither_storm` 写入实体 NBT，重载后每 5 秒自动认领并恢复阶段/血条。
- **牵引光束与攻击**：阶段 ≥6 每 2 秒播放射击音效、粒子并从风暴核心范围对玩家造成魔法伤害（2 + 0.35×stage）；阶段 ≥9 将 12 格内非玩家生物吸向风暴并持续伤害。
- **音效与粒子**：使用原版凋灵生成/环境/受击/射击/死亡与雷声音效；注册并使用 `minecraft:portal`、`smoke`、`large_smoke` 粒子。
- **死亡结算**：`living_death` 移除血条、播放死亡音效与粒子爆发、掉落 `wither_storm:storm_core`（1.21 物品 NBT `{id, count}`），并全服提示。
- **数据内容**：新增创造模式标签页、`storm_core` 有序合成配方（黑曜石/灵魂沙/下界之星/凋灵骷髅头）、中英文语言条目；清理了脚手架残留的 `rod` 配方与标签。
- **测试指令（OP 2 级）**：
  - `/witherstorm stage <0-17>`：直接跳转任意子阶段；
  - `/witherstorm status`：查看当前风暴阶段与生命；
  - `/witherstorm kill`：击杀当前风暴并触发正常掉落结算。

## 使用方式

1. 安装 `wither_storm.hmod`。
2. 生存合成或创造标签页获取 `凋零风暴召唤核心`，右键召唤（最多同时 2 个）。
3. 约 68 秒走完全部 18 个子阶段；可随时用指令检查/跳转阶段。
4. 清理：`/witherstorm kill` 或 `/kill @e[tag=wither_storm]`。

## 当前限制（后续版本）

- 阶段 4–17 仍使用原版 **LowRes mass**（高模重型 mass 未离线烘焙）；触手为逐盒绘制，低配设备在阶段 13–17 可能出现帧率下降；牵引光束为简化盒体。
- 宿主仍是 `minecraft:wither` + 自定义渲染器，普通凋灵会回退显示阶段 0 外观；实体本身仍受原版凋灵行为约束（NoAI 固定，不能飞行追人，真实碰撞箱只在脚下）。
- 命令方块核心以发光「尸壳」实体近似（非真实方块/腹腔空间传送）；阶段 0–13 仍可直接击杀。自定义音乐/字幕与专用音效资源未打包；追击为平滑传送而非真实飞行实体。
- 阶段恢复依赖实体存活与区域加载；多风暴同时存在时基于年龄选目标。

## 构建

```bash
python3 tools/extract_cwsm_models.py ../cwsm-src/src-java/nonamecrackers2/witherstormmod/client/renderer/entity/model/witherstorm src/models.rs
python3 tools/extract_tentacles.py ../cwsm-src/src-java/nonamecrackers2/witherstormmod/client/renderer/entity/model/witherstorm/impl src/tentacles.rs
bash build.sh
```

## 授权提示

原模组 `mods.toml` 标注 `All rights reserved`（作者 nonamecrackers2 / Nazaru）。本工程仅作本地个人研究验证，公开分发模型/贴图/音效等原资源前需获得原作者许可。

## 1.64.40-preview — repeated tractor pickup infection

CWSM documents infection after six distinct tractor-beam pickups in a brief period (https://crackerswitherstormmod.wiki.gg/wiki/Wither_Sickness). NCLR counts successful root-storm native pulls only, deduplicates continuous contact and overlapping heads/roots by victim UUID, and starts the existing persistent latent sickness after six episodes. The 60-second rolling window and 12-tick separation are port adaptations; exact upstream values are not documented here. Fragment beams and failed velocity writes do not count. Dimension changes, death, cures and server shutdown clear recent history; existing proximity infection and full visual assets are unchanged. Device playtest remains required.
