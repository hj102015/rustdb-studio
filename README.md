# RustDB Studio

基于 [CPUI](https://github.com/DEEIX-AI/cpui) 的跨平台数据库 GUI。界面完全在 CPU 上渲染，不依赖 GPU，
单个可执行文件即可运行；布局参考 DBX：左侧对象树、中间 SQL 编辑器与结果网格、右侧属性面板。

![浅色主题](docs/screenshots/light.png)

## 功能

- 连接管理：SQLite（文件）、MySQL、PostgreSQL，配置持久化到本地。
- 对象树：连接 → 库 / Schema → 表 / 视图 → 列，按需懒加载，支持筛选、右键菜单。
- SQL 编辑器：多行输入、等宽字体、Ctrl+Enter 执行、结果上限可选（100 / 1000 / 5000 行）。
- 结果网格：点击表头排序、列宽拖拽、NULL 高亮、行号、耗时与截断提示。
- 表数据浏览：双击表打开，服务端分页（50 / 100 / 200 / 500 行每页），表头排序，支持 WHERE 条件筛选。
- 数据编辑：双击行或右键「编辑该行」修改字段、勾选 NULL；插入新行（可选择写入哪些列）、复制行、批量删除选中行。
- 表结构维护：新建表向导、添加列、删除列、重命名表、清空表、删除表，以及查看建表 SQL。
- 属性面板：表结构、列类型、主键、可空、默认值；表级结构操作按钮；连接状态与服务端版本。
- CSV 导出：UTF-8 BOM，Excel 可直接打开。
- SQL 历史：最近 100 条，点击可在新查询标签页中打开。
- 浅色 / 深色 / 跟随系统三种外观。
- 自绘标题栏：窗口按钮与常用操作合并到标题栏，省掉系统标题栏。

![深色主题](docs/screenshots/dark.png)

## 平台

| 平台 | 说明 |
|---|---|
| Linux x86_64 | 已在 Ubuntu 上构建验证 |
| 银河麒麟 V10 SP1 ARM | 提供原生构建与 deb 打包脚本 |
| Windows 10/11 x64 | 提供 PowerShell 构建脚本与 CI 产物 |
| macOS | 代码可编译，未提供打包配置 |

## 快速开始

```bash
cargo run --release
```

首次启动点击「新建连接」，选择 SQLite 文件或填写 MySQL / PostgreSQL 连接信息即可。

## 构建与打包

### Linux x86_64

```bash
bash scripts/build-linux.sh
# 产物：target/release/rustdb-studio、dist/rustdb-studio_<版本>_amd64.deb
```

安装 deb：

```bash
sudo apt install ./dist/rustdb-studio_*.deb
```

### 银河麒麟 V10 SP1 ARM

在 ARM 机器上原生构建（跨架构构建容易受 glibc 版本限制，推荐原生）：

```bash
# 首次构建如缺少依赖
sudo apt install build-essential pkg-config libxkbcommon-dev libwayland-dev \
    libx11-dev libxcursor-dev libxi-dev libxrandr-dev libfontconfig1-dev

# 安装 Rust（若尚未安装）
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"

bash scripts/build-kylin-arm.sh
# 产物：dist/rustdb-studio_<版本>_arm64.deb
```

`build-deb.sh` 通过 `dpkg --print-architecture` 自动识别架构，因此同一个脚本在 x86 和 ARM 上都能打出对应 deb。

### Windows

在 PowerShell 中：

```powershell
.\scripts\build-windows.ps1
# 产物：dist/rustdb-studio-windows-x64.zip
```

需要 Rust stable 与 Visual Studio Build Tools（MSVC 工具链）。SQLite 采用 bundled 方式编译，无需单独安装。

### GitHub Actions

推送到 GitHub 后，[.github/workflows/build.yml](.github/workflows/build.yml) 会构建并上传：

- Windows x64 zip
- Linux x64 可执行文件与 deb
- Linux arm64 可执行文件与 deb（在 `ubuntu-24.04-arm` 上构建）

## 快捷键

| 快捷键 | 功能 |
|---|---|
| Ctrl+Enter | 执行当前 SQL |
| Ctrl+T | 新建查询 |
| Ctrl+N | 新建连接 |
| Ctrl+W | 关闭当前标签页 |
| Ctrl+Shift+E | 导出当前结果为 CSV |
| F5 | 刷新结果 / 表数据 |

## 配置与安全

- Linux：`~/.config/rustdb-studio/connections.json`（或 `$XDG_CONFIG_HOME/rustdb-studio/`）
- Windows：`%APPDATA%\RustDB Studio\connections.json`
- 勾选「保存密码到本地」时密码以明文写入配置文件（Unix 下权限为 0600）；不需要保存时取消勾选。
- MySQL / PostgreSQL 默认使用无 TLS 连接，适合内网与本机使用。

## 已知限制

- 未内置达梦等专用信创数据库驱动；人大金仓可使用 PostgreSQL 驱动接入。
- 单次只执行一条 SQL 语句，查询结果有行数上限（可调整）。
- 数据编辑与删除行依赖表的主键定位原始行；没有主键的表只能浏览，不能改数据。
- 修改列类型、外键 / 索引管理、ER 图尚未提供。

## 许可

MIT OR Apache-2.0
