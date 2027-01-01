# CWSM 3.3 Symbiont arena terrain exclusion (preview.83)

Original author changelog: https://github.com/nonamecrackers2/cwsm-update-info/blob/main/1.19.4-3.3-changelog.md (Block Cluster Revamps). It documents that storm block clusters no longer originate near the Withered Symbiont. The exact source radius is not available; the 24-block sphere here is a conservative NCLR adaptation, not claimed to be upstream-exact.

- Actual native Symbiont ID+UUID observed on join, spawn and adoption, revalidated by current kind, UUID, alive state, dimension and position. Dead/unloaded/recycled IDs never create persistent exclusion regions. Periodic prune and server stop reset, no added dimension scans or chunk loading.
- Check immediate terrain pickups, full extents of queued large/beam clusters, and each queued cell again as the boss moves. Also check fragment terrain pickup and opt-in conversion of physical falling blocks. Already-removed material remains counted, rather than duplicating or restoring it.
- No change to player suction, Symbiont's own spells, bomb behavior, fluid-removal configuration or original asset IDs. Existing random scan, mass accounting and performance budgets retained. Native code/loader verification is not real iPad gameplay acceptance.

Device test: summon a Symbiont in the surface fight close to a storm and to a fragment; terrain near the live boss should remain intact while normal storm terrain pickup continues beyond the arena. Move it, kill it or unload it and confirm terrain pickup resumes. Repeat with the optional falling-block conversion enabled, and in a different dimension.
