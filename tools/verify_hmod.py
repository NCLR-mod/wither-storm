#!/usr/bin/env python3
"""Conservative package regression check (not a gameplay or host-runtime test)."""
import argparse
import hashlib
import sys
import tomllib
import zipfile
from pathlib import Path

def resources(z):
    return {n: hashlib.sha256(z.read(n)).hexdigest() for n in z.namelist()
            if not n.endswith("/") and (n.startswith(("assets/", "data/")) or n == "icon.png")}

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("previous", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--version", required=True)
    parser.add_argument("--wasm-out", type=Path)
    parser.add_argument("--allow-added-resource", action="append", default=[])
    parser.add_argument("--allow-modified-resource", action="append", default=[])
    args = parser.parse_args()
    with zipfile.ZipFile(args.previous) as old, zipfile.ZipFile(args.candidate) as new:
        assert new.testzip() is None, "corrupt ZIP entry"
        assert len(new.namelist()) == len(set(new.namelist())), "duplicate ZIP entry"
        a = tomllib.loads(old.read("horizon-mod.toml").decode("utf-8-sig"))
        b = tomllib.loads(new.read("horizon-mod.toml").decode("utf-8-sig"))
        for key in ("id", "api", "side", "capabilities", "wasm_memory_mib"):
            assert a[key] == b[key], f"manifest changed: {key}"
        assert b["version"] == args.version, "unexpected version"
        prior, current = resources(old), resources(new)
        assert set(prior) <= set(current), "missing existing resource"
        changed={k for k,v in prior.items() if current[k]!=v}
        assert changed==set(args.allow_modified_resource), f"unexpected resource changes: {changed}"
        added=set(current)-set(prior)
        assert added==set(args.allow_added_resource), f"unexpected resource additions: {added}"
        wasm = new.read("mod.wasm")
        assert wasm[:8] == b"\x00asm\x01\x00\x00\x00", "invalid WASM header"
        assert wasm != old.read("mod.wasm"), "WASM did not change"
        sha512 = hashlib.sha512(wasm).hexdigest()
        assert b["wasm"]["sha512"] == sha512, "manifest WASM hash mismatch"
        print("ZIP CRC: PASS; entries:", len(new.namelist()), "; resources:", len(prior)-len(changed), "identical; modified:", len(changed), "; added:", len(added))
        print("Manifest ID/API/side/capabilities/memory: PASS; version:", b["version"])
        print("WASM SHA-512: PASS", sha512)
        print("WASM bytes:", len(wasm))
        print("WASM toolchain:", b["wasm"]["toolchain"])
        print("HMOD SHA-256:", hashlib.sha256(args.candidate.read_bytes()).hexdigest())
        if args.wasm_out:
            args.wasm_out.write_bytes(wasm)

if __name__ == "__main__":
    try:
        main()
    except (AssertionError, KeyError, OSError, zipfile.BadZipFile) as exc:
        print(f"FAIL: {exc}", file=sys.stderr)
        sys.exit(1)
