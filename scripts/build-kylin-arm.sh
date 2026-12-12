#!/usr/bin/env bash
# 在银河麒麟 V10 SP1 ARM（aarch64）上原生构建并打包 deb。
set -euo pipefail
cd "$(dirname "$0")/.."

if [ "$(uname -m)" != "aarch64" ]; then
    echo "此脚本用于 aarch64（ARM64）机器，当前架构：$(uname -m)" >&2
    exit 1
fi

if ! command -v cargo >/dev/null 2>&1; then
    cat >&2 <<'EOF'
未找到 cargo。请先安装 Rust（推荐 rustup）：
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
  source "$HOME/.cargo/env"
EOF
    exit 1
fi

cargo build --release
bash scripts/build-deb.sh
