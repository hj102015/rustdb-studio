#!/usr/bin/env bash
# 在本机构建 release 版本，并在可用时生成 deb 安装包。
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --release

if command -v dpkg-deb >/dev/null 2>&1; then
    bash scripts/build-deb.sh
else
    echo "未找到 dpkg-deb，跳过 deb 打包。可执行文件：target/release/rustdb-studio"
fi
