#!/usr/bin/env bash
# 构建流程：源码 -> cargo-horizon-mod -> realign_std -> verify_mod -> 同步源 manifest 的 sha512。
set -euo pipefail
SRC="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MOD_ID="wither_storm"
OUT="$SRC/$MOD_ID.hmod"

# 1) 找到 SDKROOT：优先环境变量，其次本机常见位置。
if [[ -z "${SDKROOT:-}" ]]; then
  for cand in "$HOME/Doubao/chats/38457306144666114" "$(dirname "$SRC")" "$PWD"; do
    if [[ -d "$cand/sdkfinal/sdk-tree" ]]; then SDKROOT="$cand"; break; fi
  done
fi
if [[ -z "${SDKROOT:-}" || ! -d "$SDKROOT/sdkfinal/sdk-tree" ]]; then
  echo "error: 找不到 SDKROOT（包含 sdkfinal/sdk-tree 的目录）。请设置 SDKROOT=/path/to/sdk-root" >&2
  exit 1
fi

S="$SDKROOT/sdkfinal/sdk-tree/target/mod-build/standalone/$MOD_ID"
CARGO_HORIZON="$SDKROOT/sdkfinal/sdk-tree/target/fast/cargo-horizon-mod"
STD_WASM="$SDKROOT/sdkfinal/std/horizon-wasm-std-1.99.1.wasm"

mkdir -p "$S/src" "$SRC/target/horizon-mod"
rm -f "$S/src"/*.rs
cp "$SRC/src/"*.rs "$S/src/"
cp "$SRC/horizon-mod.toml" "$S/"
cp "$SRC/Cargo.toml" "$S/Cargo.toml"
# 模板 Cargo.toml 的依赖路径要改写成 SDK 里的 horizon-mod-api。
sed -i 's#path = ".*"#path = "../../../../crates/horizon-mod-api"#' "$S/Cargo.toml"
if [[ -f "$SRC/icon.png" ]]; then cp "$SRC/icon.png" "$S/icon.png"; fi
rm -rf "$S/assets" "$S/data"
# 数据形状归一（26.3 谓词用 type 分发、配方配料只收裸 id/带 type 的对象）；
# 幂等，已经是对的形状就不动文件。
python3 "$SRC/tools/normalize_data.py" >/dev/null
for d in assets data; do
  if [[ -d "$SRC/$d" ]]; then cp -r "$SRC/$d" "$S/"; fi
done

export RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-1.99.1-x86_64-unknown-linux-gnu}"
export PATH="$HOME/.rustup/toolchains/1.99.1-x86_64-unknown-linux-gnu/bin:$HOME/.cargo/bin:$PATH"
cd "$S"
"$CARGO_HORIZON" build --wasm

# realign_std.py 会重写 mod.wasm 的 std 符号哈希，并重算 hmod 内 manifest 的 sha512。
python3 "$SRC/tools/realign_std.py" "$S/target/horizon-mod/$MOD_ID.hmod" "$OUT" --std "$STD_WASM"

# verify_mod.py 用 SDK lock 和 std 做最终加载兼容性校验。
cd "$SDKROOT/sdkfinal"
python3 tools/verify_mod.py "$OUT" --lock sdk-lock.json --std-dir std

# 把最终 wasm 的 sha512 同步回源 horizon-mod.toml，保证仓库里的 manifest 与产物一致。
python3 - "$SRC/horizon-mod.toml" "$OUT" <<'PY'
import hashlib, re, sys, zipfile
manifest_path, hmod_path = sys.argv[1], sys.argv[2]
wasm = zipfile.ZipFile(hmod_path).read("mod.wasm")
sha = hashlib.sha512(wasm).hexdigest()
s = open(manifest_path, encoding="utf-8-sig").read()
s = re.sub(r'sha512\s*=\s*"[0-9a-fA-F]{128}"', 'sha512 = "%s"' % sha, s)
open(manifest_path, "w", encoding="utf-8-sig").write(s)
print("synced horizon-mod.toml sha512:", sha)
PY

cp "$OUT" "$SRC/target/horizon-mod/$MOD_ID.hmod"

# 资源自检：音效事件、方块/物品 id、配方引用、lang 键、进度 parent。
python3 "$SRC/tools/audit.py"

echo "ok: $OUT"
