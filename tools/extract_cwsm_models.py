#!/usr/bin/env python3
"""Extract CWSM 4.2.1 PartDefinition/CubeListBuilder geometry into Rust static tables."""
import re, sys, os, math

SRC = sys.argv[1] if len(sys.argv) > 1 else '../cwsm-src/src-java/nonamecrackers2/witherstormmod/client/renderer/entity/model/witherstorm'
OUT = sys.argv[2] if len(sys.argv) > 2 else 'src/models.rs'

def strip_comments(s):
    s = re.sub(r'/\*.*?\*/', '', s, flags=re.S)
    s = re.sub(r'//.*', '', s)
    return s

def split_args(s):
    args, depth, cur = [], 0, []
    for ch in s:
        if ch in '([':
            depth += 1
        elif ch in ')]':
            depth -= 1
        if ch == ',' and depth == 0:
            args.append(''.join(cur)); cur = []
        else:
            cur.append(ch)
    if ''.join(cur).strip(): args.append(''.join(cur))
    return [a.strip() for a in args]

def parse_num(expr):
    e = expr.strip().replace('(float)', '').replace('f', '').replace(' ', '')
    # simple arithmetic evaluator for + - * / and Mth.cos/sin constants
    e = e.replace('Math.PI', str(math.pi))
    e = re.sub(r'Mth\.m_14089_\(([^()]*)\)', lambda m: str(math.cos(eval(parse_num(m.group(1))))), e)
    e = re.sub(r'Mth\.m_14031_\(([^()]*)\)', lambda m: str(math.sin(eval(parse_num(m.group(1))))), e)
    try:
        return float(eval(e, {'__builtins__': {}}, {}))
    except Exception:
        try: return float(e)
        except Exception: return 0.0

def fmt(v):
    if abs(v) < 1e-7: v = 0.0
    s = f"{v:.5f}".rstrip('0').rstrip('.')
    if s in ('-0', ''): s = '0'
    if '.' not in s and 'e' not in s: s += '.0'
    return s

def parse_pose(expr):
    expr = expr.strip()
    if 'm_171423_' in expr:
        inner = expr[expr.index('m_171423_') + len('m_171423_'):]
        args = split_args(extract_paren(inner))
        vals = [parse_num(a) for a in args[:6]]
        while len(vals) < 6: vals.append(0.0)
        return vals[:3], vals[3:6]
    if 'm_171419_' in expr:
        inner = expr[expr.index('m_171419_') + len('m_171419_'):]
        args = split_args(extract_paren(inner))
        vals = [parse_num(a) for a in args[:3]]
        while len(vals) < 3: vals.append(0.0)
        return vals, [0.0, 0.0, 0.0]
    return [0.0]*3, [0.0]*3

def extract_paren(s):
    """s starts with optional spaces then '('; return inner content."""
    i = s.index('(')
    depth = 0
    for j in range(i, len(s)):
        if s[j] == '(': depth += 1
        elif s[j] == ')':
            depth -= 1
            if depth == 0: return s[i+1:j]
    raise ValueError('unbalanced paren: ' + s[:80])

def parse_builder(builder, tex_scale=None):
    if tex_scale is not None:
        builder = re.sub(r'\btexScale\b', fmt(tex_scale), builder)
    boxes = []
    tex = [0.0, 0.0]
    mirror = False
    i = 0
    while True:
        m = re.search(r'\.(m_\d+_)\(', builder[i:])
        if not m: break
        name = m.group(1)
        start = i + m.start()
        call = builder[i + m.end() - 1:]
        inner = extract_paren(call)
        args = split_args(inner)
        if name == 'm_171514_':  # texOffs
            if len(args) >= 2:
                tex = [parse_num(args[0]), parse_num(args[1])]
            elif len(args) == 1:
                tex = [parse_num(args[0]), 0.0]
        elif name == 'm_171480_':  # mirror()
            mirror = True
        elif name == 'm_171555_':  # mirror(boolean)
            mirror = args[0].strip() == 'true' if args else False
        elif name in ('m_171488_', 'm_171506_', 'm_171496_'):
            vals = []
            for a in args[:6]: vals.append(parse_num(a))
            while len(vals) < 6: vals.append(0.0)
            scale = [1.0, 1.0]
            if name == 'm_171496_' and len(args) >= 9:
                scale = [parse_num(args[-2]), parse_num(args[-1])]
            boxes.append((tex[:], vals[:3], vals[3:6], scale, mirror))
        i = i + m.end() - 1 + len(inner) + 2
    return boxes

def parse_part_file(path, want_name=None, tex_scale=None):
    s = strip_comments(open(path, encoding='utf-8').read())
    parts = []  # (name, parent_idx, off, rot, boxes)
    var2idx = {}
    pos = 0
    # 全分辨率质量体模型把 CubeListBuilder 存在局部变量 body 中，并可能追加 helper 方法里的语句。
    body_stmts = re.findall(r'\bbody\s*(\.\s*m_\d+_\([^;]*\));', s)
    body_builder = ''.join(stmts[0] if isinstance(stmts, tuple) else stmts for stmts in body_stmts)
    body_builder = ''.join('.' + x.lstrip('.') if not x.startswith('.') else x for x in body_stmts)
    body_boxes = parse_builder(body_builder, tex_scale) if body_builder else []
    # matches [PartDefinition var = ] recv.m_171599_("name", builder, pose...)
    pat = re.compile(r'(?:PartDefinition\s+(\w+)\s*=\s*)?(\w+)\s*\.\s*m_171599_\s*\(')
    for m in pat.finditer(s):
        assigned, recv = m.group(1), m.group(2)
        call = s[m.end()-1:]
        inner = extract_paren(call)
        args = split_args(inner)
        if len(args) < 2: continue
        name = args[0].strip().strip('"')
        if want_name is not None and name != want_name and not want_name == '*': pass
        if name.startswith('"') or not re.match(r'^[A-Za-z0-9_]+$', name):
            # maybe arg0 is concatenated? strip non-name
            name = re.sub(r'[^A-Za-z0-9_]', '', name)
        parent = -1 if recv == 'root' else var2idx.get(recv, -1)
        off, rot = parse_pose(args[2]) if len(args) >= 3 else ([0.0]*3, [0.0]*3)
        if args[1].strip() == 'body' and body_boxes:
            boxes = body_boxes
        else:
            boxes = parse_builder(args[1], tex_scale)
        idx = len(parts)
        parts.append((name, parent, off, rot, boxes))
        if assigned: var2idx[assigned] = idx
        var2idx.setdefault(name, idx)
    return parts

MODELS = [
    ('STAGE1', 'HunchbackBodyModel.java', None),
    ('STAGE1_1', 'WSHunchback1_1.java', None),
    ('STAGE1_2', 'WSHunchback1_2.java', None),
    ('STAGE2', 'GrowingHunchbackMassModel.java', None),
    ('STAGE2_1', 'WSHunchback2_1.java', None),
    ('STAGE3', 'PregnantHunchbackBodyModel.java', None),
    ('STAGE3_1', 'WSHunchback3_1.java', None),
    ('STAGE3_2', 'WSHunchback3_2.java', None),
    ('STAGE4', 'DestroyerBodyModel.java', 0.2),
    ('STAGE4_5', 'IntermediateEvolvedDestroyerBodyModel.java', 0.2),
    ('STAGE5', 'EvolvedDestroyerBodyModel.java', 0.2),
    ('STAGE5_5', 'IntermediateDevourerBodyModel.java', 0.2),
    ('STAGE6', 'DevourerBodyModel.java', 0.2),
    ('STAGE6_5', 'IntermediateEvolvedDevourerBodyModel.java', 0.2),
    ('STAGE7', 'EvolvedDevourerBodyModel.java', 0.2),
    ('DISMANTLED', 'DismantledBodyModel.java', 0.2),
    ('TORN', 'TornEvolvedDevourerBodyModel.java', 0.2),
]

out = []
out.append('// @generated by tools/extract_cwsm_models.py from CWSM 4.2.1 decompiled model sources.\n')
out.append('pub struct Box { pub tex: [f32; 2], pub from: [f32; 3], pub size: [f32; 3], pub scale: [f32; 2], pub mirror: bool }\n')
out.append('pub struct Part { pub parent: i16, pub offset: [f32; 3], pub rot: [f32; 3], pub boxes: &\'static [Box] }\n')
out.append('pub struct Model { pub parts: &\'static [Part] }\n')

def emit_model(static_name, parts):
    out.append(f'static {static_name}_BOXES: &[&[Box]] = &[\n')
    for (_, _, _, _, boxes) in parts:
        out.append('    &[')
        for (tex, frm, size, scale, mirror) in boxes:
            out.append(f'Box {{ tex: [{fmt(tex[0])}, {fmt(tex[1])}], from: [{fmt(frm[0])}, {fmt(frm[1])}, {fmt(frm[2])}], size: [{fmt(size[0])}, {fmt(size[1])}, {fmt(size[2])}], scale: [{fmt(scale[0])}, {fmt(scale[1])}], mirror: {str(mirror).lower()} }},')
        out.append('],\n')
    out.append('];\n')
    out.append(f'pub static {static_name}: Model = Model {{ parts: &[\n')
    for i, (name, parent, off, rot, _) in enumerate(parts):
        out.append(f'    Part {{ parent: {parent}, offset: [{fmt(off[0])}, {fmt(off[1])}, {fmt(off[2])}], rot: [{fmt(rot[0])}, {fmt(rot[1])}, {fmt(rot[2])}], boxes: {static_name}_BOXES[{i}] }},\n')
    out.append('] };\n\n')

total_boxes = 0
for static_name, fn, tex_scale in MODELS:
    p = os.path.join(SRC, 'mass', fn)
    parts = parse_part_file(p, tex_scale=tex_scale)
    if not parts:
        print('WARN no parts', fn); continue
    total_boxes += sum(len(b) for *_, b in parts)
    emit_model(static_name, parts)
    print(static_name, fn, 'parts', len(parts), 'boxes', sum(len(b) for *_, b in parts))

# Head model
hp = os.path.join(SRC, 'HeadModel.java')
head_parts = parse_part_file(hp)
emit_model('HEAD', head_parts)
print('HEAD parts', len(head_parts), 'boxes', sum(len(b) for *_, b in head_parts))
total_boxes += sum(len(b) for *_, b in head_parts)

open(OUT, 'w', encoding='utf-8').write(''.join(out))
print('wrote', OUT, 'total boxes', total_boxes)
