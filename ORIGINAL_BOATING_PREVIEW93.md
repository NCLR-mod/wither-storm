# Prolonged boating distraction, 1.64.93-preview

Original 1.19.4 language blob 2d4121db473fc68035445980d6311869a9cd1d2f documents boatingForTooLongDistractions and boatingForTooLongSeconds (30–300 seconds). Three generated server configuration files independently confirm the default true and 60 seconds:
- https://github.com/pinkygrocket/pinkys-peculiar-pack/blob/897f29116dd6ba4ddb3adbbb939db9e9ff9c468b/defaultconfigs/witherstormmod-server.toml (blob 58f362aa90205865300650cfc8b17fe57a02351a)
- https://github.com/Casey-Bird/Malice/blob/33b4bfeb6f953bc328d8271fd0a41996039daa2b/defaultconfigs/witherstormmod-server.toml (blob 4780bcfb56fa529422447846f31580c31d3b54d9)
- https://github.com/RnChan408/Escalation-The-Minecraft-Modpack/blob/e1f60a4d070083158c56d8582b0271286af15001/defaultconfigs/witherstormmod-server.toml (blob f696c007ab6204f9baa703f5c12fa7b6a6cb6fb8)

This is an independent port of documented behavior, not the unavailable original Java implementation. The actual ultimate target must ride a recognized native boat or raft that is moving horizontally on loaded water; dry-land travel, missing observations, target/vehicle changes, phase changes, tick gaps and configuration lifecycle boundaries reset observation. The observed speed threshold (0.015–5 blocks/tick) and hull sampling are conservative port choices. The elapsed travel observation is transient; the established protection is persisted using the unchanged chase attachment schema. Trigger uses the existing near-target waiting or distant distraction and never restarts active protection. Existing beam scanning and other target logic are untouched. No forced chunk loads.

Native regression tests cover thresholds, defaults, invalid settings, switch/phase/gap resets, save compatibility and motion/boat classification. iPad actual gameplay still needs confirmation.
