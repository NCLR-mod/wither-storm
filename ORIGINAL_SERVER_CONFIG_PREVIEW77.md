# Original gameplay options: 1.64.77-preview

Reference: author 1.19.4 3.5 changelog https://github.com/nonamecrackers2/cwsm-update-info/blob/main/1.19.4-3.5-changelog.md introduces an option for health restored when the storm eats a mob. Author 1.18.2 2.1 release https://www.curseforge.com/minecraft/mc-mods/crackers-wither-storm-mod/files/4007694 specifies configurable sickness persistence after death, enabled by default. The official 1.19.4 public issue/translation branch d3f145d73b7f00de9312697e1f06d023500a6c19 contains no Java source; do not claim original server config syntax or unavailable engine source was copied.

NCLR native ConfigKind::Server, not a client-only setting. The host reads an existing world serverconfig/wither_storm-server.toml first, otherwise creates/uses config/wither_storm-server.toml. The original gameplay defaults remain enabled, and this port accepts two flat boolean assignments:

    healFromChomp = true
    keepWitherSicknessOnDeath = true

Change either to false to turn it off. /witherstorm config is an operator-only readback of the currently active values; it is not a write command. The host polls registered files once per second and supplies the fresh text, no per-entity file I/O. A new world starts from its own file/defaults; unloading resets the mod rules, invalid edits retain the last known valid rules, unrelated config events have no effect. The parser intentionally accepts only these two keys with true/false, whitespace and comments; duplicate/unknown/invalid input is refused atomically. Existing game save/entity IDs and all assets untouched.

With healing disabled, killing a mob still counts the same mass; only actual successful lethal swallowing can heal, with 50% of the victim's max HP and a hard cap at storm max HP; normal unrelated damage/healing unaffected. This applies to the central storm and fragment paths using swallow_living. Disabling sickness preservation clears the persistent infection/exposure on death and restores lost max health when necessary, without granting a new immunity period. The default keeps the existing infection and resets its health loss and pulse like previous versions.

174 native mod tests; independently executed 7 existing native-engine config tests (1 ignored daily), covering creation, reload deduplication, world override, scope and polling. The mod's parser/lifecycle transition tests cover invalid reload and no cross-world/cross-mod leakage; not a substitute for actual iOS config verification. No new gameplay input, no new dependencies, no claim of native GUI for server settings. Potion immunity/other original gaps remain unchanged.
