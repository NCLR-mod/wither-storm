# CWSM symbiont friendly attacks (preview.82)

Author changelog CWSM 1.19.4 3.5 bug #2015, https://github.com/nonamecrackers2/crackers-wither-storm-mod/issues/2015, reproduced in 4.1 by two symbionts, one vulnerable, particularly arrow attacks. The exact Java patch is not publicly available; this restores the documented behavior with native NCLR hooks.

- Actual loaded source kind and native owner on arrow, small fireball, wither skull and shulker bullet entity impacts, same dimension and actual target kind. Honor current owner, including player deflection; no cancellation of player shots or world/block interactions. Enable the native expensive impact listener only when two tracked symbionts exist, outside previously active listeners.
- Persistent native holder marker for actual Symbiont UUID, set on join, spawn and adoption; incoming harm from the native read-only causing holder cancels before armor/health processing (including attributed spell splash or fangs). No ID-cache faction inference; admin kill/out_of_world not blocked. Where native cause is unavailable no speculative immunity; existing vulnerability stage remains. Actual native owner is verified/set on new physical projectile, refused owner causes only that new shot to be removed.
- Native 188 tests, including read-only cause attachment save/decode, recycled IDs, damage bypass, candidate impacts, and all old tests. No new resource or ID. Device test needed: two vulnerable symbionts and nearby player, player-deflected shot, regular player damage and command kill. No claim of actual iPad acceptance.

WASM 23.93s; ZIP 993 files / 964 unchanged resources; three shared-library links and native package/API/init/register passed.
