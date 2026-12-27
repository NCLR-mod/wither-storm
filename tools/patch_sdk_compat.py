"""让固定的 SDK c666da0 在 26.3 游戏（build 1.0.x）里被接受的两处收尾补丁（幂等，每次在 Windows 上
cargo-horizon-mod build 前跑一次；需要 .horizon/sdk 已由工具拉取）：

1. 生成文件里 5 个“stock entity layer”宿主调用（EntityLayers::stock_layers/hide/add_with_stock、
   StockLayerDraw::draw_stock_layer、held-StockEntityRenderLayer::submit）游戏里没有，改为按数字 id 走
   老的 host() 通道（这些调用本模组从不使用，只是链接 API crate 时被具名导入，游戏会因为找不到而拒载整包）。
2. CALLS 应答里只声明本模组真正实现的导出方法（SDK 表里的 export=true 有 1046 条，全声明会被游戏
   因“声明了游戏没有的导出”整包拒载；真正的实现清单见 tools/implemented_exports.txt）。

原始未改的 wire_guest_generated.rs / wire_guest.rs 备份在 .horizon/sdk-original/。
"""
import os
import re

ROOT = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..'))
API = os.path.join(ROOT, '.horizon', 'sdk', 'api', 'crates', 'horizon-mod-api')
GEN = os.path.join(API, 'generated', 'wire_guest_generated.rs')
WG = os.path.join(API, 'src', 'wire', 'wire_guest.rs')
BAK = os.path.join(ROOT, '.horizon', 'sdk-original')
os.makedirs(BAK, exist_ok=True)

# 确保备份是原始文件：只有在还没备份时才从当前文件复制
for cur, bname in ((GEN, 'wire_guest_generated.rs'), (WG, 'wire_guest.rs')):
    b = os.path.join(BAK, bname)
    if not os.path.exists(b):
        s = open(cur, encoding='utf-8').read()
        if 'MY_EXPORTS' in s or 'crate::wire::guest::host(2016' in s:
            raise SystemExit('no pristine backup and current SDK already patched: ' + bname)
        open(b, 'w', encoding='utf-8', newline='').write(s)

mine = [l.strip() for l in open(os.path.join(ROOT, 'tools', 'implemented_exports.txt'), encoding='utf-8-sig') if l.strip()]

t = open(os.path.join(BAK, 'wire_guest_generated.rs'), encoding='utf-8').read()
pat = re.compile(r'host_import!\("(?:EntityLayers::(?:stock_layers|hide|add_with_stock)|StockLayerDraw::draw_stock_layer|held-StockEntityRenderLayer::submit)#[0-9a-f]+", (\d+)u32, w\)')
t, n = pat.subn(lambda m: 'crate::wire::guest::host(%su32, w)' % m.group(1), t)
assert n == 5, n
open(GEN, 'w', encoding='utf-8', newline='').write(t)

s = open(os.path.join(BAK, 'wire_guest.rs'), encoding='utf-8').read()
const = 'static MY_EXPORTS: &[&str] = &[%s];\n' % ', '.join('"%s"' % x for x in mine)
s, k = re.subn(r'(?m)^use std::sync::atomic::AtomicUsize;\r?$', lambda m: m.group(0) + '\n\n' + const, s)
assert k == 1
anchor = '.into_iter()\n                .map(|(name, layout, export)|'
assert anchor in s
s = s.replace(anchor, '.into_iter()\n                .filter(|c| !c.2 || MY_EXPORTS.contains(&c.0))\n                .map(|(name, layout, export)|', 1)
open(WG, 'w', encoding='utf-8', newline='').write(s)
print('patched: stock rewrites=%d, exports claimed=%d' % (n, len(mine)))
