#!/usr/bin/env bash
# 以 debug 模式启动应用，默认启用 panic 回溯。
set -euo pipefail
cd "$(dirname "$0")/.."

export RUST_BACKTRACE="${RUST_BACKTRACE:-1}"

exec cargo run "$@"
