# Amulet conversion (1.64.70-preview)

Original author 3.2 changelog: https://github.com/nonamecrackers2/crackers-wither-storm-mod/wiki/3.2-Changelog. The author confirmed the locked-to-locked crafting bug would be fixed in 3.2.1/2.2.1: https://github.com/nonamecrackers2/crackers-wither-storm-mod/issues/995 (closed). The issue explicitly describes trying to unlock the locked amulet in the crafting table, so implement a reversible single-amulet lock/unlock toggle, not a permanent lock.

Use actual registered CraftingRecipeKind grid snapshots. The existing chorus fruit + eye of ender + amulet recipe upgrades to type tracking without losing its four bindings, selected color, lock flag or unrelated components. Refuse repeated type upgrades, duplicate or extra ingredients, and quarantined stacks. One output per craft, no remainders or inventory writes by guest; native crafting consumes the input cells. Tooltip tells players the lock toggle. Persistent item IDs, assets and prior tracking behavior remain unchanged.

Native tests exercise real ItemStack component patches, arbitrary grid placement, toggle round trip, repeated type upgrade rejection and preservation. Real iOS crafting menu acceptance remains unverified.
