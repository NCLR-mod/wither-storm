"""把 CWSM 结构 nbt 转成 src/structures.rs 的方块表。

用法：python3 tools/extract_structures.py
调色板条目是完整的原版方块状态串（`name[k=v,k=v]`），保留朝向/半砖类型/attach 等属性；
结构方块（structure_block）像原版模组一样跳过不放。
"""
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
from nbt_read import load

HERE = os.path.dirname(os.path.abspath(__file__))
SRC = os.path.join(HERE, '..', '..', 'cwsm-src', 'data', 'witherstormmod', 'structures')
OUT = os.path.join(HERE, '..', 'src', 'structures.rs')

# (常量前缀, nbt 文件, 标题)
STRUCTURES = [
    ('PLATFORM', 'storm_spawn_platform.nbt', '风暴召唤平台（默认）'),
    ('PLATFORM_DESERT', 'desert_storm_spawn_platform.nbt', '沙漠风暴召唤平台'),
    ('PLATFORM_SNOWY', 'snowy_storm_spawn_platform.nbt', '雪原风暴召唤平台'),
    ('PLATFORM_JUNGLE', 'jungle_storm_spawn_platform.nbt', '丛林风暴召唤平台'),
    ('PLATFORM_TAIGA', 'taiga_storm_spawn_platform.nbt', '针叶林风暴召唤平台'),
    ('PLATFORM_SAVANNA', 'savanna_storm_spawn_platform.nbt', '热带草原风暴召唤平台'),
    ('PLATFORM_FOREST', 'forest_storm_spawn_platform.nbt', '森林风暴召唤平台'),
    ('PODIUM', 'bowels_podium.nbt', '腹腔基座'),
    ('BEACON_NO', 'beacon/beacon_no_supports.nbt', '超级信标（无基座）'),
    ('BEACON_SUPPORTS', 'beacon/beacon_supports.nbt', '超级信标（一层基座）'),
    ('BEACON_MAX', 'beacon/beacon_maxed.nbt', '超级信标（满级金字塔）'),
]


RENAME = {
    'minecraft:grass': 'minecraft:short_grass',   # 1.20.3 起改名
    'minecraft:grass_path': 'minecraft:dirt_path',
    'minecraft:chain': 'minecraft:iron_chain',      # 26.x 铜时代改名
    'minecraft:sign': 'minecraft:oak_sign',
    'minecraft:wall_sign': 'minecraft:oak_wall_sign',
}


def normalize(name):
    if name.startswith('witherstormmod:'):
        return 'wither_storm:' + name.split(':', 1)[1]
    return RENAME.get(name, name)


def state_string(palette_entry):
    name = normalize(palette_entry.get('Name'))
    props = palette_entry.get('Properties') or {}
    if props:
        inner = ','.join('%s=%s' % (k, props[k]) for k in sorted(props))
        return '%s[%s]' % (name, inner)
    return name


def base_name(state):
    return state.split('[', 1)[0]


def read_structure(fname):
    data = load(os.path.join(SRC, fname))
    palette = [state_string(p) for p in data['palette']]
    blocks = []
    for b in data.get('blocks', []):
        state = palette[b['state']]
        base = base_name(state)
        if base.endswith('air') or base in ('minecraft:structure_void', 'minecraft:structure_block', 'minecraft:jigsaw'):
            continue
        x, y, z = b['pos']
        blocks.append((x, y, z, state))
    return data['size'], blocks


def main():
    out = ['//! 由 tools/extract_structures.py 从 CWSM 结构 nbt 生成，勿手改。',
           '//! 调色板条目带完整方块状态串（朝向/半砖类型等），按原版状态放置；structure_block 已跳过。', '']
    for prefix, fname, title in STRUCTURES:
        size, blocks = read_structure(fname)
        ids = sorted({n for _, _, _, n in blocks})
        idx = {n: i for i, n in enumerate(ids)}
        w, h, d = size
        out.append('/// %s（%d×%d×%d，%d 个非空气方块）' % (title, w, h, d, len(blocks)))
        out.append('pub const %s_SIZE: [i32; 3] = [%d, %d, %d];' % (prefix, w, h, d))
        out.append('pub static %s_PALETTE: [&str; %d] = [' % (prefix, len(ids)))
        out.extend('    "%s",' % n for n in ids)
        out.append('];')
        out.append('pub static %s_BLOCKS: [[i16; 4]; %d] = [' % (prefix, len(blocks)))
        row = []
        for x, y, z, n in blocks:
            row.append('[%d, %d, %d, %d]' % (x, y, z, idx[n]))
            if len(row) == 6:
                out.append('    ' + ', '.join(row) + ',')
                row = []
        if row:
            out.append('    ' + ', '.join(row) + ',')
        out.append('];')
        out.append('')
        print('%-18s %-40s %5d blocks  %3d palette' % (prefix, fname, len(blocks), len(ids)))
    open(OUT, 'w', encoding='utf-8').write('\n'.join(out))
    print('wrote', os.path.normpath(OUT))


if __name__ == '__main__':
    main()
