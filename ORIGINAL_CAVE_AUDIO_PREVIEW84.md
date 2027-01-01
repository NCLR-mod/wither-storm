# CWSM 3.3 underground storm audio

Primary source: https://github.com/nonamecrackers2/cwsm-update-info/blob/main/1.19.4-3.3-changelog.md (Git blob d9a957f9f2a5802d545ad63b9833b9d5124e1a19; Exploring Tweaks: the Wither Storm can no longer be heard underground).

The source changelog does not publish its numeric cave threshold. NCLR uses an explicit adaptation: actual native local player eye block, stored Sky light 0–3, solid OceanFloor first-free height at least 8 blocks above the eye, Overworld only, refreshed once per five client ticks. Missing/unloaded light or height restores ordinary audio. No absolute height threshold, camera tracking, world scan, server packets, changes to other players, or permanent mute. Water itself does not count as solid cover. Very tall buildings can still count as cover. Cave rumble, terrain effects and smart bossbar are separate work.

The native PlaySoundEvent changes only gain for an exact whitelist of existing Wither Storm environmental/attack effects on hostile/blocks channels; music, UI, ordinary mobs, command block and Symbiont sounds are unchanged. Gain is applied before playback and during native refreshes, preserving pitch/position/loop and any preexisting edits. Non-ticking sounds already playing are not guaranteed to refresh instantly. Disconnect and dimension unload reset the local cache. Actual device acceptance remains pending.
