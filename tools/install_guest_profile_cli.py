#!/usr/bin/env python3
"""Install the narrowly scoped build adapter in a local SDK checkout, not its ABI sources."""
import sys
from pathlib import Path

path = Path(sys.argv[1]) / "crates/cargo-horizon-mod/src/wasm/group.rs"
old = "    let mut command = Command::new(compiler);\n"
new = """    // NCLR mod-specific compatibility: postprocess verified generated guest output.
    if let Some(adapter) = std::env::var_os("NCLR_GUEST_PROFILE_ADAPTER") {
        let crate_name = args.windows(2).find(|a| a[0] == "--crate-name")
            .map(|a| a[1].as_str()).unwrap_or("");
        if args.windows(2).any(|a| a[0] == "--target" && a[1] == "wasm32-unknown-unknown")
            && matches!(crate_name, "mod_api" | "mod_vocab")
        {
            let out_dir = std::env::var_os("OUT_DIR").ok_or("guest profile requires OUT_DIR")?;
            let status = Command::new("python3").arg(adapter)
                .arg(crate_name).arg(out_dir).status().map_err(|e| e.to_string())?;
            if !status.success() {
                return Err("NCLR guest profile refused generated source".into());
            }
        }
    }
""" + old
source = path.read_text()
if new not in source:
    if source.count(old) != 1:
        raise RuntimeError("unexpected CLI wrapper source")
    path.write_text(source.replace(old, new))
