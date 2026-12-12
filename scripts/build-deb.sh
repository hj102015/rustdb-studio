#!/usr/bin/env bash
# 生成 deb 安装包。产物：dist/rustdb-studio_<版本>_<架构>.deb
set -euo pipefail
cd "$(dirname "$0")/.."

APP=rustdb-studio
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
ARCH=${DEB_ARCH:-$(dpkg --print-architecture)}
BIN=${BIN:-target/release/$APP}
GLIBC_MIN=${MIN_GLIBC:-2.31}

if [ ! -x "$BIN" ]; then
    echo "未找到 $BIN，请先运行 cargo build --release" >&2
    exit 1
fi

STAGE=$(mktemp -d)
trap 'rm -rf "$STAGE"' EXIT

install -Dm755 "$BIN" "$STAGE/usr/bin/$APP"
install -Dm644 packaging/rustdb-studio.desktop \
    "$STAGE/usr/share/applications/$APP.desktop"
for size in 128 256 512; do
    install -Dm644 "assets/icons/${size}x${size}.png" \
        "$STAGE/usr/share/icons/hicolor/${size}x${size}/apps/$APP.png"
done

mkdir -p "$STAGE/DEBIAN"
cat > "$STAGE/DEBIAN/control" <<EOF
Package: $APP
Version: $VERSION
Architecture: $ARCH
Maintainer: RustDB Studio <rustdb@example.com>
Section: utils
Priority: optional
Depends: libc6 (>= $GLIBC_MIN), libx11-6, libxkbcommon0, libfontconfig1
Description: 轻量跨平台数据库 GUI
 基于 CPUI 的 CPU 渲染界面，支持 SQLite、MySQL 与 PostgreSQL。
 提供对象树、SQL 编辑器、结果网格、表数据分页浏览与 CSV 导出。
EOF

mkdir -p dist
if dpkg-deb --help 2>/dev/null | grep -q -- '--root-owner-group'; then
    dpkg-deb --build --root-owner-group "$STAGE" "dist/${APP}_${VERSION}_${ARCH}.deb"
else
    dpkg-deb --build "$STAGE" "dist/${APP}_${VERSION}_${ARCH}.deb"
fi
echo "已生成 dist/${APP}_${VERSION}_${ARCH}.deb"
