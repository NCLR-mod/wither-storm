#!/usr/bin/env python3
"""把数据包里 1.20.1 / 1.21.1 时代的写法归一成 26.3 引擎真正吃的形状。

已确认的引擎语义（来自 sdk-tree 源码）：

1) 配方配料（crates/horizon-mod-vocab/src/__private/ingredient_parser.rs）
   只认三种形态：
     - 裸字符串 "minecraft:diamond" / "#minecraft:planks"
     - 字符串数组
     - 带 "type"（或 "neoforge:ingredient_type"）的对象
   `{"item": ...}` / `{"tag": ...}` 没有 type 键，会被判 malformed 直接丢配方
   （日志：recipes: invalid ingredient (unresolved tag or malformed input)）。

2) 进度/战利品的谓词（advancements.rs & loot.rs & registry_graph/fields.rs）
   26.3 统一按 "type" 分发；旧写法 {"condition": X} 会让加载校验报
   `No key type in predicate`，整个数据包加载失败（就是建世界失败的直接原因）。
   实体谓词的子键按 full(id) 归一，惯用带命名空间写法。

3) 配方产物 recipe_result_id：字符串或 {"id": ...}，{"item": ...} 不认。

脚本幂等：已经是目标形状的文件原样跳过（不改写）。
"""
import json
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
DATA = ROOT / "data" / "wither_storm"

changed = []


def load(p):
    with p.open(encoding="utf-8") as f:
        return json.load(f)


def dump(p, obj):
    text = json.dumps(obj, ensure_ascii=False, indent=2, sort_keys=False) + "\n"
    with p.open("w", encoding="utf-8") as f:
        f.write(text)


def norm_ingredient(v, where):
    """把一个配料值归一成引擎认的形态。"""
    if isinstance(v, str):
        return v
    if isinstance(v, list):
        return [norm_ingredient(x, where) for x in v]
    if isinstance(v, dict):
        if "type" in v or "neoforge:ingredient_type" in v:
            return v  # 自带 kind 的复合配料，保持原样
        if set(v) == {"item"} and isinstance(v["item"], str):
            return v["item"]
        if set(v) == {"tag"} and isinstance(v["tag"], str):
            return "#" + v["tag"]
        raise SystemExit(f"{where}: 无法归一化的配料 {v!r}")
    raise SystemExit(f"{where}: 配料类型不支持 {v!r}")


def norm_result(v, where):
    if isinstance(v, str):
        return v
    if isinstance(v, dict):
        if "item" in v and "id" not in v and set(v) <= {"item", "count"}:
            out = {"id": v["item"]}
            if "count" in v:
                out["count"] = v["count"]
            return out
        if "id" in v:
            return v
    raise SystemExit(f"{where}: 无法归一化的产物 {v!r}")


def fix_recipes():
    for p in sorted((DATA / "recipe").glob("*.json")):
        obj = load(p)
        before = json.dumps(obj, sort_keys=True)
        if isinstance(obj.get("key"), dict):
            obj["key"] = {k: norm_ingredient(v, f"{p.name}.key[{k}]")
                          for k, v in obj["key"].items()}
        if "ingredient" in obj:
            obj["ingredient"] = norm_ingredient(obj["ingredient"], f"{p.name}.ingredient")
        if "ingredients" in obj:
            obj["ingredients"] = norm_ingredient(obj["ingredients"], f"{p.name}.ingredients")
        if "result" in obj:
            obj["result"] = norm_result(obj["result"], f"{p.name}.result")
        if json.dumps(obj, sort_keys=True) != before:
            dump(p, obj)
            changed.append(str(p.relative_to(ROOT)))


PREDICATE_KEYS = {
    # EntityPredicate 的子谓词（advancements.rs entity() 的分支）
    "minecraft:entity_type",
    "minecraft:location",
    "minecraft:stepping_on",
    "minecraft:distance",
    "minecraft:movement",
    "minecraft:flags",
    "minecraft:equipment",
    "minecraft:vehicle",
    "minecraft:passenger",
    "minecraft:effects",
    "minecraft:nbt",
    "minecraft:type_specific/player",
    "minecraft:type_specific/fishing_hook",
    "minecraft:type_specific/lightning",
    "minecraft:components",
    "minecraft:team",
    "minecraft:predicates",
}


def wrap_entity_predicate(entity):
    """把旧的 {'type': 'minecraft:wither'} 形状包装成 26.3 的 entity_properties。"""
    if not isinstance(entity, dict):
        return entity
    if entity.get("type", "").startswith("minecraft:entity_properties"):
        return entity
    inner = {}
    for key, val in entity.items():
        if key == "type":
            inner["minecraft:entity_type"] = val
        elif key in PREDICATE_KEYS or key.startswith("minecraft:"):
            inner[key] = val
        else:
            raise SystemExit(f"未知实体谓词键 {key!r}")
    return {
        "type": "minecraft:entity_properties",
        "entity": "this",
        "predicate": inner,
    }


def walk_condition(node, where):
    """把所有谓词对象的 condition 键改成 type，并包装裸实体谓词。"""
    if isinstance(node, list):
        return [walk_condition(x, where) for x in node]
    if not isinstance(node, dict):
        return node
    out = {}
    for key, val in node.items():
        if key == "condition":
            out["type"] = val
        elif key in ("player", "entity") and isinstance(val, (dict, list)):
            single = val if isinstance(val, (dict, list)) else val
            if isinstance(single, list):
                out[key] = [walk_condition(x, where) for x in single]
            elif "condition" in single or "type" in single:
                out[key] = walk_condition(single, where)
            else:
                out[key] = wrap_entity_predicate(single)
        elif key == "predicate" and isinstance(val, dict):
            fixed = {}
            for pk, pv in val.items():
                fixed[pk if pk.startswith("minecraft:") or ":" in pk
                      else "minecraft:" + pk] = pv
            out[key] = fixed
        else:
            out[key] = walk_condition(val, where)
    return out


def fix_advancements():
    for p in sorted((DATA / "advancement").glob("*.json")):
        obj = load(p)
        before = json.dumps(obj, sort_keys=True)
        criteria = obj.get("criteria")
        if isinstance(criteria, dict):
            for name, crit in criteria.items():
                if isinstance(crit.get("conditions"), dict):
                    crit["conditions"] = walk_condition(crit["conditions"], f"{p.name}.{name}")
        if json.dumps(obj, sort_keys=True) != before:
            dump(p, obj)
            changed.append(str(p.relative_to(ROOT)))


def fix_loot():
    """战利品表：引擎只读 pool/entry 的单数 condition 与 modifier（type 分发），
    且不支持 survives_explosion / match_tool / block_state_property / table_bonus，
    这些条件一旦照搬会让池子判定 false → 方块挖掉什么都不掉。
    这里统一剥掉旧版的 conditions/functions，保证每个方块稳定掉 1 个本体。"""
    for p in sorted((DATA / "loot_table").rglob("*.json")):
        obj = load(p)
        before = json.dumps(obj, sort_keys=True)

        def strip(node):
            if isinstance(node, list):
                return [strip(x) for x in node]
            if isinstance(node, dict):
                return {k: strip(v) for k, v in node.items()
                        if k not in ("conditions", "functions", "random_sequence")}
            return node

        obj = strip(obj)
        if json.dumps(obj, sort_keys=True) != before:
            dump(p, obj)
            changed.append(str(p.relative_to(ROOT)))


def main():
    fix_recipes()
    fix_advancements()
    fix_loot()
    if not changed:
        print("数据形状已是 26.3 形态，无需改动")
        return 0
    print(f"已归一 {len(changed)} 个文件：")
    for c in changed:
        print("  " + c)
    return 0


if __name__ == "__main__":
    sys.exit(main())
