"""静态自检：音效引用、方块/物品 id、配方引用、lang 键、进度引用。

用法：python3 tools/audit.py    # 有问题时打印并以非零状态退出
"""
import json
import os
import re
import sys

ROOT = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..'))
LIB = open(os.path.join(ROOT, 'src', 'lib.rs'), encoding='utf-8').read()
NS = 'wither_storm:'

errors = []
warnings = []


def rel(*p):
    return os.path.join(ROOT, *p)


# 1) 音效引用 vs sounds.json
sounds = json.load(open(rel('assets', 'wither_storm', 'sounds.json'), encoding='utf-8'))
used = set(re.findall(r'"(wither_storm:[a-z0-9_/]+)"', LIB))
texture_refs = {u for u in used if os.path.exists(rel('assets', 'wither_storm', 'textures', 'block',
                                                      u.split(':', 1)[1].split('/')[-1] + '.png'))}
# 只检查真正传给 play_sound / play_music / play_block_sound 的事件名
sound_calls = set()
for pat in (r'play_sound\([^;]*?"(wither_storm:[a-z0-9_/]+)"',
            r'play_block_sound\([^;]*?"(wither_storm:[a-z0-9_/]+)"',
            r'play_music\([^;]*?"(wither_storm:[a-z0-9_/]+)"'):
    sound_calls |= set(re.findall(pat, LIB, re.S))
for s in sorted(sound_calls):
    if s.split(':', 1)[1] not in sounds:
        errors.append('音效事件不存在: ' + s)

# 2) 引用的方块/物品 id vs 数据包与 assets
block_ids = {NS + os.path.splitext(f)[0] for f in os.listdir(rel('assets', 'wither_storm', 'blockstates'))}
item_defs = set()
p = rel('data', 'wither_storm', 'horizon', 'item')
if os.path.isdir(p):
    item_defs = {NS + os.path.splitext(f)[0] for f in os.listdir(p) if f.endswith('.json')}
block_defs = set()
p = rel('data', 'wither_storm', 'horizon', 'block')
if os.path.isdir(p):
    for f in os.listdir(p):
        if not f.endswith('.json'):
            continue
        block_defs.add(NS + os.path.splitext(f)[0])
        obj = json.load(open(os.path.join(p, f), encoding='utf-8'))
        if obj.get('item'):
            item_defs.add(NS + os.path.splitext(f)[0])
known = block_ids | block_defs | item_defs

# lib.rs 里作为 litteral 出现的 wither_storm:xxx，排除音效/通道/贴图/维度/标签前缀
skip_prefixes = ('wither_storm:block/', 'wither_storm:sync', 'wither_storm:bowels')
for u in sorted(used):
    if u in texture_refs or u.startswith(skip_prefixes):
        continue
    if u.split(':', 1)[1] in sounds:
        continue
    if u not in known:
        warnings.append('lib.rs 引用了未登记的 id（可能是方块/物品拼写或标签）: ' + u)

# 3) 配方引用的物品是否都存在（只查本命名空间）
recipe_dir = rel('data', 'wither_storm', 'recipe')
recipe_refs = set()
recipe_files = 0
if os.path.isdir(recipe_dir):
    for f in sorted(os.listdir(recipe_dir)):
        if not f.endswith('.json'):
            continue
        recipe_files += 1
        txt = open(os.path.join(recipe_dir, f), encoding='utf-8').read()
        for m in re.findall(r'"(wither_storm:[a-z0-9_]+)"', txt):
            recipe_refs.add(m)
for r in sorted(recipe_refs):
    if r not in known and r != 'wither_storm:tainted_dust':
        errors.append('配方引用了不存在的物品/方块: ' + r)

# 4) lang 键：方块/物品名应存在
for lang in ('zh_cn', 'en_us'):
    table = json.load(open(rel('assets', 'wither_storm', 'lang', lang + '.json'), encoding='utf-8'))
    def key(kind, ident):
        return kind + '.' + ident.replace(':', '.')

    for b in sorted(block_ids | block_defs):
        if key('block', b) not in table:
            warnings.append('%s 缺少方块名: %s' % (lang, key('block', b)))
    for i in sorted(item_defs):
        if key('item', i) not in table and key('block', i) not in table:
            warnings.append('%s 缺少物品名: %s' % (lang, key('item', i)))
    for adv in ('root', 'defeat', 'tainted', 'bowels'):
        key = 'advancements.wither_storm.%s.title' % adv
        if key not in table:
            errors.append('%s 缺少进度标题: %s' % (lang, key))

# 6) 1.21.4+ 物品模型定义：每个物品（含方块物品）都要有 assets/<ns>/items/<name>.json
items_dir = rel('assets', 'wither_storm', 'items')
have_models = set()
if os.path.isdir(items_dir):
    for f in os.listdir(items_dir):
        if f.endswith('.json'):
            have_models.add(os.path.splitext(f)[0])
for i in sorted(v.split(':',1)[1] for v in item_defs):
    if i not in have_models:
        errors.append('缺少物品模型定义: assets/wither_storm/items/%s.json' % i)

# 7) 配方结果：1.21 起用 "id" 而不是 "item"
rec_dir = rel('data', 'wither_storm', 'recipe')
if os.path.isdir(rec_dir):
    for f in os.listdir(rec_dir):
        if not f.endswith('.json'):
            continue
        obj = json.load(open(os.path.join(rec_dir, f), encoding='utf-8'))
        res = obj.get('result')
        for r in (res if isinstance(res, list) else [res]):
            if isinstance(r, dict) and 'item' in r:
                errors.append('配方 %s 的 result 仍是旧字段 "item"' % f)

# 5) 进度文件：parent 必须存在
adv_dir = rel('data', 'wither_storm', 'advancement')
adv_ids = set()
if os.path.isdir(adv_dir):
    for f in os.listdir(adv_dir):
        adv_ids.add(NS + os.path.splitext(f)[0])
    for f in os.listdir(adv_dir):
        obj = json.load(open(os.path.join(adv_dir, f), encoding='utf-8'))
        parent = obj.get('parent')
        if parent and parent not in adv_ids:
            errors.append('进度 %s 的 parent 不存在: %s' % (f, parent))

# 8) 创造模式物品栏：条目必须与物品定义一一对应（漏掉的物品玩家拿不到）
tab_dir = rel('data', 'wither_storm', 'horizon', 'creative_tab')
if os.path.isdir(tab_dir):
    listed = set()
    for f in os.listdir(tab_dir):
        if not f.endswith('.json'):
            continue
        obj = json.load(open(os.path.join(tab_dir, f), encoding='utf-8'))
        listed |= {x for x in obj.get('items', [])}
    for i in sorted(item_defs - listed):
        errors.append('物品未进创造模式物品栏: ' + i)
    for i in sorted(listed - item_defs):
        errors.append('物品栏条目没有对应物品: ' + i)

# 9) blockstate 状态空间：键必须是模板真实属性，且每个状态都被绑定（bind 只认第一个匹配）
TPL_SCHEMA = {
    'minecraft:stone': {}, 'minecraft:netherrack': {}, 'minecraft:sand': {}, 'minecraft:dirt': {},
    'minecraft:cobblestone': {}, 'minecraft:oak_planks': {}, 'minecraft:glass': {}, 'minecraft:sandstone': {},
    'minecraft:chiseled_sandstone': {}, 'minecraft:cut_sandstone': {}, 'minecraft:smooth_sandstone': {},
    'minecraft:pumpkin': {}, 'minecraft:red_mushroom': {}, 'minecraft:slime_block': {}, 'minecraft:beacon': {},
    'minecraft:potted_oak_sapling': {}, 'minecraft:torch': {},
    'minecraft:oak_log': {'axis': ['x', 'y', 'z']},
    'minecraft:oak_wood': {'axis': ['x', 'y', 'z']},
    'minecraft:tnt': {'unstable': ['false', 'true']},
    'minecraft:carved_pumpkin': {'facing': ['north', 'east', 'south', 'west']},
    'minecraft:jack_o_lantern': {'facing': ['north', 'east', 'south', 'west']},
    'minecraft:oak_leaves': {'distance': [str(i) for i in range(1, 8)],
                             'persistent': ['false', 'true'], 'waterlogged': ['false', 'true']},
    'minecraft:stone_slab': {'type': ['bottom', 'top', 'double']},
    'minecraft:cobblestone_slab': {'type': ['bottom', 'top', 'double']},
    'minecraft:cut_sandstone_slab': {'type': ['bottom', 'top', 'double']},
    'minecraft:sandstone_slab': {'type': ['bottom', 'top', 'double']},
    'minecraft:smooth_sandstone_slab': {'type': ['bottom', 'top', 'double']},
    'minecraft:stone_stairs': {'facing': ['north', 'east', 'south', 'west'], 'half': ['bottom', 'top'],
                               'shape': ['straight', 'inner_left', 'inner_right', 'outer_left', 'outer_right'],
                               'waterlogged': ['false', 'true']},
    'minecraft:oak_fence_gate': {'facing': ['north', 'east', 'south', 'west'], 'in_wall': ['false', 'true'],
                                 'open': ['false', 'true'], 'powered': ['false', 'true']},
    'minecraft:oak_door': {'facing': ['north', 'east', 'south', 'west'], 'half': ['upper', 'lower'],
                           'hinge': ['left', 'right'], 'open': ['false', 'true'], 'powered': ['false', 'true']},
    'minecraft:oak_trapdoor': {'facing': ['north', 'east', 'south', 'west'], 'half': ['top', 'bottom'],
                               'open': ['false', 'true'], 'powered': ['false', 'true'],
                               'waterlogged': ['false', 'true']},
    'minecraft:oak_button': {'face': ['floor', 'wall', 'ceiling'],
                             'facing': ['north', 'east', 'south', 'west'], 'powered': ['false', 'true']},
    'minecraft:stone_button': {'face': ['floor', 'wall', 'ceiling'],
                               'facing': ['north', 'east', 'south', 'west'], 'powered': ['false', 'true']},
    'minecraft:oak_pressure_plate': {'powered': ['false', 'true']},
    'minecraft:stone_pressure_plate': {'powered': ['false', 'true']},
    'minecraft:wall_torch': {'facing': ['north', 'east', 'south', 'west']},
}
TPL_SCHEMA['minecraft:cobblestone_stairs'] = TPL_SCHEMA['minecraft:stone_stairs']
TPL_SCHEMA['minecraft:sandstone_stairs'] = TPL_SCHEMA['minecraft:stone_stairs']
TPL_SCHEMA['minecraft:smooth_sandstone_stairs'] = TPL_SCHEMA['minecraft:stone_stairs']

for f in sorted(os.listdir(rel('data', 'wither_storm', 'horizon', 'block'))):
    if not f.endswith('.json'):
        continue
    name = f[:-5]
    tpl = json.load(open(rel('data', 'wither_storm', 'horizon', 'block', f), encoding='utf-8')).get('template', '')
    schema = TPL_SCHEMA.get(tpl)
    if schema is None:
        continue
    names = sorted(schema)
    all_states = set()
    for combo in __import__('itertools').product(*[schema[n] for n in names]):
        all_states.add(tuple(combo))
    bs_path = rel('assets', 'wither_storm', 'blockstates', name + '.json')
    if not os.path.exists(bs_path):
        continue
    obj = json.load(open(bs_path, encoding='utf-8'))
    if 'multipart' in obj:
        continue
    bound = set()
    for key in obj.get('variants', {}):
        pred, bad_key = {}, False
        for clause in key.split(','):
            if not clause:
                continue
            k, _, val = clause.partition('=')
            if k not in schema or val not in schema[k]:
                errors.append('blockstate 键不属于模板 %s: %s (%s)' % (tpl, key, name))
                bad_key = True
                break
            pred[k] = val
        if bad_key:
            continue
        for st in sorted(all_states):
            values = dict(zip(names, st))
            if all(values.get(k) == v for k, v in pred.items()):
                bound.add(st)
                break
    lost = all_states - bound
    if lost:
        errors.append('blockstate 有 %d/%d 个状态没有模型: %s (%s)'
                      % (len(lost), len(all_states), name, tpl))

# 9b) 生物群系/维度字段形状（1.21：carvers 是列表，features 是平铺列表）
biome_dir = rel('data', 'wither_storm', 'worldgen', 'biome')
if os.path.isdir(biome_dir):
    for f in sorted(os.listdir(biome_dir)):
        if not f.endswith('.json'):
            continue
        obj = json.load(open(os.path.join(biome_dir, f), encoding='utf-8'))
        if not isinstance(obj.get('carvers'), list):
            errors.append('生物群系 %s 的 carvers 必须是列表' % f)
        if not isinstance(obj.get('features'), list):
            errors.append('生物群系 %s 的 features 必须是列表' % f)

# 9c) 字幕：sounds.json 的 subtitle 键必须在中英 lang 里
for f in ('zh_cn.json', 'en_us.json'):
    table = json.load(open(rel('assets', 'wither_storm', 'lang', f), encoding='utf-8'))
    for ev, spec in sounds.items():
        sub = spec.get('subtitle')
        if sub and sub not in table:
            errors.append('%s 缺少字幕键: %s' % (f, sub))

# 11) 每个方块都要有 blocks 战利品表（缺了挖掉不掉落）
loot_dir = rel('data', 'wither_storm', 'loot_table', 'blocks')
if os.path.isdir(loot_dir):
    loot_ids = {os.path.splitext(f)[0] for f in os.listdir(loot_dir) if f.endswith('.json')}
    for i in sorted(v.split(':', 1)[1] for v in block_ids):
        if i not in loot_ids:
            errors.append('方块缺少战利品表: loot_table/blocks/%s.json' % i)

# 12) 已从原版移除/改名的 id 不能出现（1.20.3 起 grass→short_grass 等）
LEGACY = {
    'minecraft:grass': 'minecraft:short_grass',
    'minecraft:grass_path': 'minecraft:dirt_path',
    'minecraft:zombie_pigman': 'minecraft:zombified_piglin',
    'minecraft:scute': 'minecraft:turtle_scute',
    'minecraft:chain': 'minecraft:iron_chain',
    'minecraft:sign': 'minecraft:oak_sign',
    'minecraft:wall_sign': 'minecraft:oak_wall_sign',
}
scan_files = [rel('src', f) for f in os.listdir(rel('src')) if f.endswith('.rs')]
for root, _dirs, files in os.walk(rel('data')):
    scan_files += [os.path.join(root, f) for f in files if f.endswith('.json')]
for path in scan_files:
    text = open(path, encoding='utf-8').read()
    for old, new in LEGACY.items():
        if '"%s"' % old in text:
            errors.append('%s 用了已移除的 id %s（应为 %s）' % (os.path.relpath(path, ROOT), old, new))

# 13) 26.3 谓词一律按 type 分发：数据包里不能出现 condition 键
#     （引擎 registry_graph/fields.rs: "No key type in predicate"，一条就让数据包加载 abort）
def walk_json_keys(node, path, hits):
    if isinstance(node, dict):
        for k, v in node.items():
            if k == 'condition':
                hits.append(path)
            walk_json_keys(v, path + '.' + k, hits)
    elif isinstance(node, list):
        for i, v in enumerate(node):
            walk_json_keys(v, path + '[%d]' % i, hits)


data_files = []
for root, _dirs, files in os.walk(rel('data')):
    data_files += [os.path.join(root, f) for f in files if f.endswith('.json')]
for path in data_files:
    try:
        obj = json.load(open(path, encoding='utf-8'))
    except ValueError as exc:
        errors.append('%s 不是合法 JSON: %s' % (os.path.relpath(path, ROOT), exc))
        continue
    hits = []
    walk_json_keys(obj, '', hits)
    if hits:
        errors.append('%s 用了旧谓词键 condition（26.3 要 type）: %s'
                      % (os.path.relpath(path, ROOT), ', '.join(hits[:3])))

# 14) 配方配料形态：裸字符串、"#tag"、字符串数组，或带 type 的对象
def bad_ingredient(v):
    if isinstance(v, str):
        return False
    if isinstance(v, list):
        return any(bad_ingredient(x) for x in v)
    if isinstance(v, dict):
        return not ('type' in v or 'neoforge:ingredient_type' in v)
    return True


recipe_dir = rel('data', 'wither_storm', 'recipe')
if os.path.isdir(recipe_dir):
    for f in sorted(os.listdir(recipe_dir)):
        if not f.endswith('.json'):
            continue
        obj = json.load(open(os.path.join(recipe_dir, f), encoding='utf-8'))
        if isinstance(obj.get('key'), dict):
            for k, v in obj['key'].items():
                if bad_ingredient(v):
                    errors.append('配方 %s 的 key[%s] 形态不被引擎接受: %r' % (f, k, v))
        for field in ('ingredient', 'ingredients'):
            if field in obj and bad_ingredient(obj[field]):
                errors.append('配方 %s 的 %s 形态不被引擎接受: %r' % (f, field, obj[field]))
        res = obj.get('result')
        if isinstance(res, dict) and 'id' not in res:
            errors.append('配方 %s 的 result 缺 id（引擎只认 {"id": ...}）' % f)

# 15) 进度谓词：criteria.*.conditions 里的 player/entity 必须是带 type 的谓词对象，
#     实体谓词子键要带命名空间（advancements.rs entity() 按 full(id) 匹配子谓词）
ENTITY_SUBKEYS = {
    'minecraft:entity_type', 'minecraft:location', 'minecraft:stepping_on',
    'minecraft:distance', 'minecraft:movement', 'minecraft:flags', 'minecraft:equipment',
    'minecraft:vehicle', 'minecraft:passenger', 'minecraft:effects', 'minecraft:nbt',
    'minecraft:type_specific/player', 'minecraft:type_specific/fishing_hook',
    'minecraft:type_specific/lightning', 'minecraft:components', 'minecraft:team',
    'minecraft:predicates',
}
adv_dir = rel('data', 'wither_storm', 'advancement')
if os.path.isdir(adv_dir):
    for f in sorted(os.listdir(adv_dir)):
        if not f.endswith('.json'):
            continue
        obj = json.load(open(os.path.join(adv_dir, f), encoding='utf-8'))
        criteria = obj.get('criteria') or {}
        for name, crit in criteria.items():
            cond = crit.get('conditions') or {}
            for field in ('player', 'entity'):
                val = cond.get(field)
                if val is None:
                    continue
                for item in (val if isinstance(val, list) else [val]):
                    if not isinstance(item, dict) or 'type' not in item:
                        errors.append('进度 %s 的 %s.%s 缺 type（26.3 谓词要 type 分发）'
                                      % (f, name, field))
                        continue
                    pred = item.get('predicate') or {}
                    if isinstance(pred, dict):
                        for pk in pred:
                            if pk not in ENTITY_SUBKEYS:
                                errors.append('进度 %s 的 %s 实体谓词子键 %s 不是已知子谓词'
                                              % (f, name, pk))

print('方块 %d · 物品定义 %d · 音效事件 %d · 配方文件 %d · 进度 %d'
      % (len(block_ids), len(item_defs), len(sounds), recipe_files, len(adv_ids)))
for w in warnings:
    print('WARN ', w)
for e in errors:
    print('ERROR', e)
print('audit', 'FAILED' if errors else 'ok')
sys.exit(1 if errors else 0)
