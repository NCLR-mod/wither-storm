#!/usr/bin/env python3
"""Apply the iOS compatibility profile only AFTER the upstream SDK's build script.

No host contract, wire codec, shared std, reserved IDs or SDK guard is changed.
The CLI adapter invokes this before rustc consumes generated guest/vocab files.
It is deliberately fail-closed if the generated API differs from the audited one.
"""
import json
import re
import sys
from pathlib import Path

PROFILE = json.loads(Path(__file__).with_name("nclr_ios_guest_profile.json").read_text())


def apply(crate, out_dir):
    if crate == "mod_api":
        path = out_dir / "wire_guest_generated.rs"
        source = path.read_text()
        for item in PROFILE["imports"]:
            symbol = item["symbol"]
            old = f'host_import!("{symbol}", {item["id"]}u32, w)'
            new = (
                '(|_w: crate::wire::Writer| -> crate::wire::guest::Reply '
                '{ panic!("unsupported iOS compatibility-profile API: '
                + symbol + '") })(w)'
            )
            count = source.count(old)
            if count == 1 and new not in source:
                source = source.replace(old, new)
            elif count != 0 or source.count(new) != 1:
                raise RuntimeError(f"unexpected guest signature/count: {symbol}")
        path.write_text(source)
    elif crate == "mod_vocab":
        path = out_dir / "wire_generated.rs"
        source = path.read_text()
        denied = {
            item["owner"] + "::" + item["method"]: (kind == "exports")
            for kind in ("imports", "exports") for item in PROFILE[kind]
        }
        seen = set()
        declared = set()
        def filter_call(match):
            name, is_export = match[1], match[2] == "true"
            if name in denied:
                if denied[name] != is_export or name in seen:
                    raise RuntimeError(f"unexpected CALLS entry: {name}")
                seen.add(name)
                return "// guest profile omitted " + name
            if is_export:
                declared.add(name)
            return match[0]
        source = re.sub(r'^\("([^"]+)",[^\n]*,(true|false)\),$', filter_call, source, flags=re.M)
        existing = set(re.findall(r"^// guest profile omitted (.+)$", source, flags=re.M))
        if existing != set(denied) or declared != set(PROFILE["declared_exports"]):
            raise RuntimeError("generated CALLS table differs from audited profile")
        path.write_text(source)
    else:
        raise RuntimeError(f"unexpected target crate: {crate}")
    print(f"NCLR checked guest profile applied: {crate}", file=sys.stderr)


if __name__ == "__main__":
    apply(sys.argv[1], Path(sys.argv[2]))
