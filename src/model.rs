//! 应用数据模型：连接配置、对象树、查询结果与标签页。

use std::collections::BTreeSet;

use cpui::{IconName, Sort};
use serde::{Deserialize, Serialize};

/// 实际使用的数据库驱动。多个数据库产品共用同一种协议时映射到这里。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DbDriver {
    Sqlite,
    DuckDb,
    Postgres,
    MySql,
    SqlServer,
    ClickHouse,
}

impl DbDriver {
    /// 文件型数据库不需要主机和端口。
    pub fn is_file(self) -> bool {
        matches!(self, DbDriver::Sqlite | DbDriver::DuckDb)
    }
}

/// 支持的数据库类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DbKind {
    Sqlite,
    DuckDb,
    MySql,
    MariaDb,
    TiDb,
    OceanBase,
    Postgres,
    Kingbase,
    OpenGauss,
    GaussDb,
    SqlServer,
    ClickHouse,
}

impl DbKind {
    pub const ALL: [DbKind; 12] = [
        DbKind::Sqlite,
        DbKind::DuckDb,
        DbKind::MySql,
        DbKind::MariaDb,
        DbKind::TiDb,
        DbKind::OceanBase,
        DbKind::Postgres,
        DbKind::Kingbase,
        DbKind::OpenGauss,
        DbKind::GaussDb,
        DbKind::SqlServer,
        DbKind::ClickHouse,
    ];

    pub fn label(self) -> &'static str {
        match self {
            DbKind::Sqlite => "SQLite",
            DbKind::DuckDb => "DuckDB",
            DbKind::MySql => "MySQL",
            DbKind::MariaDb => "MariaDB",
            DbKind::TiDb => "TiDB",
            DbKind::OceanBase => "OceanBase",
            DbKind::Postgres => "PostgreSQL",
            DbKind::Kingbase => "Kingbase",
            DbKind::OpenGauss => "openGauss",
            DbKind::GaussDb => "GaussDB",
            DbKind::SqlServer => "SQL Server",
            DbKind::ClickHouse => "ClickHouse",
        }
    }

    pub fn driver(self) -> DbDriver {
        match self {
            DbKind::Sqlite => DbDriver::Sqlite,
            DbKind::DuckDb => DbDriver::DuckDb,
            DbKind::MySql | DbKind::MariaDb | DbKind::TiDb | DbKind::OceanBase => DbDriver::MySql,
            DbKind::Postgres | DbKind::Kingbase | DbKind::OpenGauss | DbKind::GaussDb => {
                DbDriver::Postgres
            }
            DbKind::SqlServer => DbDriver::SqlServer,
            DbKind::ClickHouse => DbDriver::ClickHouse,
        }
    }

    /// 文件型数据库（SQLite / DuckDB）不需要主机和端口。
    pub fn is_file(self) -> bool {
        self.driver().is_file()
    }

    /// 对象树里每个产品用不同图标区分。
    pub fn icon(self) -> IconName {
        match self {
            DbKind::Sqlite => IconName::FileData,
            DbKind::DuckDb => IconName::Sigma,
            DbKind::MySql => IconName::Database,
            DbKind::MariaDb => IconName::Archive,
            DbKind::TiDb => IconName::Cpu,
            DbKind::OceanBase => IconName::Layers,
            DbKind::Postgres => IconName::Containers,
            DbKind::Kingbase => IconName::Shield,
            DbKind::OpenGauss => IconName::Modules,
            DbKind::GaussDb => IconName::Cloud,
            DbKind::SqlServer => IconName::Server,
            DbKind::ClickHouse => IconName::Zap,
        }
    }

    pub fn default_port(self) -> u16 {
        match self {
            DbKind::Sqlite | DbKind::DuckDb => 0,
            DbKind::MySql | DbKind::MariaDb => 3306,
            DbKind::TiDb => 4000,
            DbKind::OceanBase => 2881,
            DbKind::Postgres | DbKind::OpenGauss => 5432,
            DbKind::Kingbase => 54321,
            DbKind::GaussDb => 8000,
            DbKind::SqlServer => 1433,
            DbKind::ClickHouse => 8123,
        }
    }
}

fn default_port() -> u16 {
    5432
}

fn default_true() -> bool {
    true
}

/// 连接使用的 SSL 模式。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SslMode {
    /// 沿用各驱动的默认行为。
    #[default]
    Default,
    /// 不加密，沿用明文协议。
    Disable,
    /// 服务端支持时加密，不支持则退回明文。
    Prefer,
    /// 必须加密，握手失败就报错。
    Require,
}

impl SslMode {
    pub const ALL: [SslMode; 4] = [
        SslMode::Default,
        SslMode::Disable,
        SslMode::Prefer,
        SslMode::Require,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SslMode::Default => "默认",
            SslMode::Disable => "关闭",
            SslMode::Prefer => "优先",
            SslMode::Require => "必须",
        }
    }
}

/// 一条连接的全部信息。SQLite 使用 `database` 保存文件路径。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConnectionConfig {
    pub id: u64,
    pub name: String,
    pub kind: DbKind,
    #[serde(default = "default_host")]
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default)]
    pub user: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub database: String,
    #[serde(default = "default_true")]
    pub save_password: bool,
    /// 所属目录，`None` 表示放在根目录。
    #[serde(default)]
    pub group: Option<u64>,
    /// 只读连接：只允许查询，禁止任何写操作。
    #[serde(default)]
    pub read_only: bool,
    /// 单条语句的超时秒数，0 表示不限；超时后自动取消。
    #[serde(default)]
    pub timeout_secs: u32,
    /// SSL 模式，文件型数据库忽略。
    #[serde(default)]
    pub ssl_mode: SslMode,
    /// 建立连接的超时秒数，0 表示使用驱动默认值。
    #[serde(default)]
    pub connect_timeout_secs: u32,
    /// MySQL / PostgreSQL 的 Unix Socket 路径。
    #[serde(default)]
    pub socket: String,
    /// 密码保存在系统密钥环里，而不是明文写进配置文件。
    #[serde(default)]
    pub keyring: bool,
}

fn default_host() -> String {
    String::from("127.0.0.1")
}

impl ConnectionConfig {
    pub fn new(id: u64) -> ConnectionConfig {
        ConnectionConfig {
            id,
            name: String::from("新建连接"),
            kind: DbKind::Sqlite,
            host: default_host(),
            port: DbKind::Sqlite.default_port(),
            user: String::new(),
            password: String::new(),
            database: String::new(),
            save_password: true,
            group: None,
            read_only: false,
            timeout_secs: 0,
            ssl_mode: SslMode::Default,
            connect_timeout_secs: 0,
            socket: String::new(),
            keyring: false,
        }
    }

    /// 侧栏与状态栏中的简短描述。
    pub fn summary(&self) -> String {
        if self.kind.is_file() {
            if self.database.is_empty() {
                String::from("未选择数据库文件")
            } else {
                self.database.clone()
            }
        } else {
            let user = if self.user.is_empty() {
                String::new()
            } else {
                format!("{}@", self.user)
            };
            let db = if self.database.is_empty() {
                String::new()
            } else {
                format!("/{}", self.database)
            };
            format!("{user}{}:{}{db}", self.host, self.port)
        }
    }
}

/// 连接目录，支持多层嵌套。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConnGroup {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub parent: Option<u64>,
}

/// 新建 / 重命名目录的草稿。
#[derive(Clone, Debug)]
pub struct GroupDraft {
    /// `Some` 表示重命名已有目录。
    pub id: Option<u64>,
    pub parent: Option<u64>,
    pub name: String,
    pub error: Option<String>,
}

/// 对象树中的一个节点。
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum NodeKey {
    /// 连接目录。
    Group(u64),
    Connection(u64),
    Schema(u64, String),
    Table {
        conn: u64,
        schema: String,
        table: String,
        view: bool,
    },
    Column {
        conn: u64,
        schema: String,
        table: String,
        column: String,
    },
}

impl NodeKey {
    pub fn connection(&self) -> Option<u64> {
        match self {
            NodeKey::Group(_) => None,
            NodeKey::Connection(id) => Some(*id),
            NodeKey::Schema(id, _) => Some(*id),
            NodeKey::Table { conn, .. } => Some(*conn),
            NodeKey::Column { conn, .. } => Some(*conn),
        }
    }
}

/// 表或视图。
#[derive(Clone, Debug)]
pub struct TableEntry {
    pub name: String,
    pub is_view: bool,
    pub comment: String,
}

/// 一列的元数据。
#[derive(Clone, Debug)]
pub struct ColumnInfo {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub default: Option<String>,
    pub primary_key: bool,
    pub comment: String,
    /// MySQL 的 EXTRA 与排序规则，用于 MODIFY 时保留原列属性。
    pub extra: String,
    pub collation: String,
}

/// 结果集的列。
#[derive(Clone, Debug)]
pub struct ResultColumn {
    pub name: String,
}

/// 表上的一个索引。
#[derive(Clone, Debug)]
pub struct IndexInfo {
    pub name: String,
    pub columns: Vec<String>,
    pub unique: bool,
    pub primary: bool,
}

/// 表上的一个外键。
#[derive(Clone, Debug)]
pub struct ForeignKeyInfo {
    pub name: String,
    pub columns: Vec<String>,
    pub ref_table: String,
    pub ref_columns: Vec<String>,
}

/// 事务控制操作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TxAction {
    Begin,
    Commit,
    Rollback,
}

/// 索引与外键对话框。
#[derive(Clone, Debug)]
pub struct IndexDialog {
    pub conn: u64,
    pub schema: String,
    pub table: String,
    pub loading: bool,
    pub indexes: Vec<IndexInfo>,
    pub foreign_keys: Vec<ForeignKeyInfo>,
    /// 新建索引的名称。
    pub name: String,
    /// 新建索引的列，逗号分隔。
    pub columns: String,
    pub unique: bool,
    /// 新建外键的名称、本表列、引用表与引用列。
    pub fk_name: String,
    pub fk_columns: String,
    pub fk_ref_table: String,
    pub fk_ref_columns: String,
    pub error: Option<String>,
}

/// 结果集某一行的完整内容。
#[derive(Clone, Debug)]
pub struct RowDetail {
    /// 结果集里的真实行号。
    pub row: usize,
    pub columns: Vec<String>,
    pub values: Vec<Option<String>>,
    /// 复制整行时用的 TSV 文本。
    pub tsv: String,
}

/// 一次查询的结果。所有值都以文本保存，NULL 记作 `None`。
#[derive(Clone, Debug, Default)]
pub struct QueryResult {
    pub columns: Vec<ResultColumn>,
    pub rows: Vec<Vec<Option<String>>>,
    pub affected_rows: Option<u64>,
    pub elapsed_ms: u128,
    pub truncated: bool,
    pub notice: Option<String>,
}

/// 标签页类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TabKind {
    Query,
    Table,
}

/// 左侧栏的两页：对象树与 SQL 库 / 历史。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidebarTab {
    #[default]
    Objects,
    Sql,
}

/// 标签页。
#[derive(Clone, Debug)]
pub struct Tab {
    pub id: u64,
    pub title: String,
    pub kind: TabKind,
    pub conn: Option<u64>,
    /// 查询标签页的 SQL。
    pub sql: String,
    /// 表数据标签页的对象。
    pub object: Option<(String, String)>,
    pub result: Option<QueryResult>,
    pub error: Option<String>,
    pub running: bool,
    /// 已请求停止，等待后台线程返回。
    pub cancelling: bool,
    /// 取消的原因，用于结果提示；普通取消与超时文案不同。
    pub cancel_reason: Option<String>,
    /// 本次执行的开始时间，用于判断超时。
    pub started: Option<std::time::Instant>,
    pub request: Option<u64>,
    pub last_sql: String,
    pub sort: Option<Sort>,
    pub page: usize,
    pub page_size: usize,
    pub limit: usize,
    /// 表数据标签页的 WHERE 条件。
    pub filter: String,
    /// 结果内的查找关键字，只影响显示，不改数据库。
    pub find: String,
    /// 编辑器内查找替换。
    pub find_sql: String,
    pub replace_sql: String,
    pub find_sql_open: bool,
    /// 满足筛选条件的总行数，未知时为 `None`。
    pub total: Option<usize>,
    /// 表格中选中的行。
    pub selected_rows: BTreeSet<usize>,
    /// 正在执行的语句是增删改，完成后自动刷新数据。
    pub mutation: bool,
}

impl Tab {
    pub fn new_query(id: u64, title: String, conn: Option<u64>) -> Tab {
        Tab {
            id,
            title,
            kind: TabKind::Query,
            conn,
            sql: String::new(),
            object: None,
            result: None,
            error: None,
            running: false,
            cancelling: false,
            cancel_reason: None,
            started: None,
            request: None,
            last_sql: String::new(),
            sort: None,
            page: 0,
            page_size: 100,
            limit: 1000,
            filter: String::new(),
            find: String::new(),
            find_sql: String::new(),
            replace_sql: String::new(),
            find_sql_open: false,
            total: None,
            selected_rows: BTreeSet::new(),
            mutation: false,
        }
    }

    pub fn new_table(id: u64, conn: u64, schema: String, table: String) -> Tab {
        Tab {
            id,
            title: table.clone(),
            kind: TabKind::Table,
            conn: Some(conn),
            sql: String::new(),
            object: Some((schema, table)),
            result: None,
            error: None,
            running: false,
            cancelling: false,
            cancel_reason: None,
            started: None,
            request: None,
            last_sql: String::new(),
            sort: None,
            page: 0,
            page_size: 100,
            limit: 1000,
            filter: String::new(),
            find: String::new(),
            find_sql: String::new(),
            replace_sql: String::new(),
            find_sql_open: false,
            total: None,
            selected_rows: BTreeSet::new(),
            mutation: false,
        }
    }
}

/// 连接状态。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnStatus {
    Disconnected,
    Connecting,
    Ready,
    Error(String),
}

impl ConnStatus {
    pub fn is_ready(&self) -> bool {
        matches!(self, ConnStatus::Ready)
    }
}

/// SQL 编辑器的补全弹层状态。
#[derive(Clone, Debug)]
pub struct Completion {
    /// 所属标签页。
    pub tab: u64,
    /// 被替换的词在 SQL 中的起止字节。
    pub start: usize,
    pub end: usize,
    /// 光标前的整个词，用来判断是否还是同一个词。
    pub word: String,
    /// 当前选中的候选。
    pub pick: usize,
    /// 候选：插入的文本与右侧说明。
    pub items: Vec<(String, String)>,
    /// 按过 Esc，同一个词不再弹出。
    pub suppressed: bool,
}

/// SQL 历史中的一条。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub sql: String,
    pub conn: Option<u64>,
    pub conn_name: String,
    pub elapsed_ms: u128,
    pub ok: bool,
}

/// 新建表时可选的列类型，各数据库会做必要的等价替换。
pub const COLUMN_TYPES: [&str; 11] = [
    "INTEGER",
    "BIGINT",
    "VARCHAR(255)",
    "TEXT",
    "REAL",
    "DOUBLE",
    "DECIMAL(10,2)",
    "BOOLEAN",
    "DATE",
    "TIMESTAMP",
    "BLOB",
];

/// 导出格式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    Csv,
    Json,
    Sql,
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            ExportFormat::Csv => "csv",
            ExportFormat::Json => "json",
            ExportFormat::Sql => "sql",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ExportFormat::Csv => "CSV",
            ExportFormat::Json => "JSON",
            ExportFormat::Sql => "SQL",
        }
    }
}

/// 一次批量执行（导入数据 / 跨连接复制）的进度。
#[derive(Clone, Debug)]
pub struct Transfer {
    pub id: u64,
    pub title: String,
    pub total: usize,
    pub done: usize,
    pub errors: Vec<String>,
    pub finished: bool,
}

/// 跨连接复制表的对话框。
#[derive(Clone, Debug)]
pub struct CopyDialog {
    pub conn: u64,
    pub schema: String,
    pub table: String,
    pub target: u64,
    pub target_name: String,
    pub create_table: bool,
    pub error: Option<String>,
}

/// 新建表 / 添加列时的一列草稿。
#[derive(Clone, Debug)]
pub struct ColumnDraft {
    pub name: String,
    pub data_type: String,
    /// 类型不在常用列表里时为真，界面改用文本框直接填写。
    pub custom_type: bool,
    pub primary_key: bool,
    pub not_null: bool,
    pub default: String,
    pub comment: String,
    /// 编辑已有表时这一列原来的名字，新增列为 `None`。
    pub original_name: Option<String>,
}

impl ColumnDraft {
    pub fn new(index: usize) -> ColumnDraft {
        ColumnDraft {
            name: if index == 0 {
                String::from("id")
            } else {
                format!("column_{}", index + 1)
            },
            data_type: String::from("INTEGER"),
            custom_type: false,
            primary_key: index == 0,
            not_null: false,
            default: String::new(),
            comment: String::new(),
            original_name: None,
        }
    }

    pub fn from_column(column: &ColumnInfo) -> ColumnDraft {
        let known = COLUMN_TYPES
            .iter()
            .any(|item| item.eq_ignore_ascii_case(column.data_type.trim()));
        ColumnDraft {
            name: column.name.clone(),
            data_type: column.data_type.clone(),
            custom_type: !known,
            primary_key: column.primary_key,
            not_null: !column.nullable,
            default: column.default.clone().unwrap_or_default(),
            comment: column.comment.clone(),
            original_name: Some(column.name.clone()),
        }
    }
}

/// 表设计器：新建表，或修改已有表的列。
#[derive(Clone, Debug)]
pub struct TableDesigner {
    pub conn: u64,
    pub schema: String,
    pub name: String,
    /// 编辑已有表时为原表名。
    pub table: Option<String>,
    pub comment: String,
    pub original_comment: String,
    pub columns: Vec<ColumnDraft>,
    /// 编辑已有表时的原始列信息。
    pub original: Vec<ColumnInfo>,
    pub error: Option<String>,
    pub notice: Option<String>,
}

/// 添加列对话框。
#[derive(Clone, Debug)]
pub struct ColumnEditor {
    pub conn: u64,
    pub schema: String,
    pub table: String,
    pub draft: ColumnDraft,
    pub error: Option<String>,
}

/// 重命名表对话框。
#[derive(Clone, Debug)]
pub struct RenameTable {
    pub conn: u64,
    pub schema: String,
    pub table: String,
    pub name: String,
    pub error: Option<String>,
}

/// 建表语句查看对话框。
#[derive(Clone, Debug)]
pub struct DdlView {
    pub title: String,
    pub sql: String,
}

/// 新建 / 编辑视图的草稿。
#[derive(Clone, Debug)]
pub struct ViewDraft {
    pub conn: u64,
    pub schema: String,
    /// 编辑已有视图时为原视图名。
    pub original: Option<String>,
    pub name: String,
    /// 视图的 SELECT 定义。
    pub sql: String,
    pub error: Option<String>,
}

/// 整个架构的结构脚本预览。
#[derive(Clone, Debug)]
pub struct SchemaScriptView {
    pub schema: String,
    pub sql: String,
}

/// 行编辑器：编辑已有行或插入新行。
#[derive(Clone, Debug)]
pub struct RowEditor {
    pub tab: u64,
    /// 为真时插入新行，否则更新 `row` 指向的行。
    pub insert: bool,
    pub columns: Vec<ColumnInfo>,
    /// 每个字段的值，`None` 表示 NULL。
    pub values: Vec<Option<String>>,
    /// 插入时是否写入该字段，未勾选的字段交给数据库默认值。
    pub include: Vec<bool>,
    /// 更新时用于定位原行的主键值。
    pub identity: Vec<(String, Option<String>)>,
    pub error: Option<String>,
}

/// 行内编辑：直接在结果表格的当前行里改数据。
///
/// 每一列都带一份编辑缓冲，改动通过 Enter、失焦或 Ctrl+S 立刻写库。
#[derive(Clone, Debug)]
pub struct RowEdit {
    pub tab: u64,
    /// 结果集中的行号。
    pub row: usize,
    /// 与结果集列一一对应的表结构信息。
    pub columns: Vec<ColumnInfo>,
    /// 编辑缓冲。
    pub values: Vec<String>,
    /// 该列当前是否为 NULL。
    pub nulls: Vec<bool>,
    /// 进入编辑时的原值，用来判断是否真的改动。
    pub original: Vec<Option<String>>,
    /// 主键列、类型与原值，用于定位这一行。
    pub identity: Vec<(String, String, Option<String>)>,
    /// 刚进入编辑，首帧把焦点放到第一个可编辑单元格。
    pub fresh: bool,
}

/// 需要用户确认的破坏性操作。
#[derive(Clone, Debug)]
pub enum Confirm {
    DeleteConnection(u64),
    DeleteGroup(u64),
    DropTable {
        conn: u64,
        schema: String,
        table: String,
    },
    TruncateTable {
        conn: u64,
        schema: String,
        table: String,
    },
    DropColumn {
        conn: u64,
        schema: String,
        table: String,
        column: String,
    },
    /// 删除索引。
    DropIndex {
        conn: u64,
        schema: String,
        table: String,
        name: String,
    },
    /// 删除外键。
    DropForeignKey {
        conn: u64,
        schema: String,
        table: String,
        name: String,
    },
    /// 删除视图。
    DropView {
        conn: u64,
        schema: String,
        view: String,
    },
    DeleteRows(u64),
    /// 删除数据库（库名按驱动取自连接配置或对象树里的库/schema）。
    DropDatabase {
        conn: u64,
        database: String,
    },
}

/// 「数据库状态与详情」对话框。
#[derive(Clone, Debug)]
pub struct ServerInfoView {
    pub conn: u64,
    pub loading: bool,
    /// 名称与取值，按顺序显示。
    pub fields: Vec<(String, String)>,
    pub error: Option<String>,
}

/// 导出连接时勾选哪些连接。
#[derive(Clone, Debug)]
pub struct ConnExportDraft {
    /// 连接 id 与是否勾选。
    pub selected: Vec<(u64, bool)>,
    /// 是否把密码写进导出文件。
    pub include_password: bool,
    pub error: Option<String>,
}

/// 「新建数据库」对话框的草稿。
#[derive(Clone, Debug)]
pub struct CreateDbDraft {
    /// 在哪条连接上新建；文件型数据库会新建一条指向新文件的连接。
    pub conn: u64,
    pub name: String,
    /// 文件型数据库的新文件路径。
    pub file: String,
    pub error: Option<String>,
}

/// 连接导入 / 导出的文件格式。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConnectionBundle {
    #[serde(default)]
    pub app: String,
    #[serde(default)]
    pub connections: Vec<ConnectionConfig>,
    /// 连接用到的目录，导入时保持原来的层级。
    #[serde(default)]
    pub groups: Vec<ConnGroup>,
}

/// 界面里触发、稍后统一执行的动作，避免绘制过程中重复借用状态。
#[derive(Clone, Debug)]
pub enum Action {
    NewConnection,
    /// 在指定目录下新建连接。
    NewConnectionInGroup(Option<u64>),
    EditConnection(u64),
    /// 用对话框里的配置试连一次，不保存、不加入连接列表。
    TestConnection,
    /// 新建目录，参数为父目录。
    NewGroup(Option<u64>),
    RenameGroup(u64),
    SaveGroup,
    AskDeleteGroup(u64),
    Connect(u64),
    Disconnect(u64),
    AskDeleteConnection(u64),
    RefreshConnection(u64),
    RefreshSchema(u64, String),
    RefreshTable(u64, String, String),
    OpenTable(u64, String, String),
    NewQueryTab(Option<u64>),
    CloseTab(u64),
    /// 关掉除这条以外的标签页。
    CloseOtherTabs(u64),
    /// 关掉这条标签页右边的全部。
    CloseTabsAfter(u64),
    CloseAllTabs,
    RunTab(u64),
    /// 只执行编辑器里选中的 SQL。
    RunSql(u64, String),
    /// 中断标签页正在执行的语句。
    CancelTab(u64),
    /// 格式化查询标签页里的 SQL。
    FormatSql(u64),
    /// 生成并执行执行计划。
    ExplainTab(u64),
    /// 查看结果集某一行的完整内容。
    ShowRowDetail(u64, usize),
    RefreshTab(u64),
    ExportTab(u64),
    GenerateSelect(u64, String, String),
    CopyText(String),
    ToggleInspector,
    SetAppearance(Option<bool>),
    /// 打开 / 关闭调试日志。
    ToggleDebugLog,
    /// 在文件管理器里打开日志所在目录。
    OpenDebugLogDir,
    OpenHistory(usize),
    ToggleHistory,
    ClearHistory,
    ShowAbout,
    SaveConnection {
        connect: bool,
    },
    /// 打开行编辑器；`row` 为结果集里的行号。
    EditRow(u64, usize),
    /// 双击进入行内编辑。
    BeginRowEdit(u64, usize),
    /// 行内编辑的某个单元格结束输入，写回数据库。
    CommitCell {
        tab: u64,
        row: usize,
        column: usize,
    },
    /// 提交并退出行内编辑，然后刷新数据。
    SaveTab(u64),
    /// 放弃行内编辑。
    CancelRowEdit,
    InsertRow(u64),
    DuplicateRow(u64, usize),
    /// 删除表格中选中的行。
    AskDeleteRows(u64),
    SubmitRow,
    /// 表结构操作。
    NewTable(u64, String),
    /// 打开已有表的表设计器。
    OpenTableDesigner(u64, String, String),
    SaveNewTable,
    SaveTableDesigner,
    AskDropTable(u64, String, String),
    AskTruncateTable(u64, String, String),
    AskDropColumn(u64, String, String, String),
    OpenAddColumn(u64, String, String),
    SaveAddColumn,
    OpenRenameTable(u64, String, String),
    SaveRenameTable,
    ShowDdl(u64, String, String),
    /// 打开索引与外键对话框。
    ShowIndexes(u64, String, String),
    /// 重新读取索引与外键。
    ReloadIndexes,
    /// 按对话框里的名称与列创建索引。
    CreateIndex,
    /// 删除索引前确认。
    AskDropIndex(u64, String, String, String),
    /// 按对话框里的信息创建外键。
    CreateForeignKey,
    /// 删除外键前确认。
    AskDropForeignKey(u64, String, String, String),
    /// 事务控制。
    BeginTransaction(u64),
    CommitTransaction(u64),
    RollbackTransaction(u64),
    /// 视图管理。
    NewView(u64, String),
    OpenViewEditor(u64, String, String),
    SaveView,
    AskDropView(u64, String, String),
    /// 生成并预览整个架构的结构脚本。
    ExportSchemaScript(u64, String),
    /// 从 CSV / JSON 文件导入数据到当前表。
    ImportTab(u64),
    /// 按指定格式导出当前结果。
    ExportTabAs(u64, ExportFormat),
    /// 只导出结果集里选中的行。
    ExportRowsAs(u64, Vec<usize>, ExportFormat),
    /// 打开 / 关闭任务面板。
    ToggleTransfers,
    /// 保存会话后退出。
    Quit,
    /// SQL 库：新建文件夹 / 片段，打开已有片段。
    NewSqlFolder,    NewSqlSnippet,
    SaveCurrentSql(u64),
    OpenSnippet(u64),
    DeleteSnippet(u64),
    SaveSqlDraft,
    /// 打开跨连接复制表的对话框。
    CopyTable(u64, String, String),
    StartCopy,
    /// 把连接拖到某个目录（`None` 为根目录）。
    MoveConnection(u64, Option<u64>),
    /// 拖到另一条连接的前面 / 后面，用于同目录排序或跨目录移动。
    MoveConnectionBeside(u64, u64, bool),
    /// 在同目录内上移 / 下移一位。
    MoveConnectionUp(u64),
    MoveConnectionDown(u64),
    /// 复制一条连接。
    DuplicateConnection(u64),
    /// 打开「新建数据库」对话框。
    NewDatabase(u64),
    CreateDatabase,
    /// 删除数据库前确认。
    AskDropDatabase(u64, String),
    /// 打开连接导出对话框 / 选择导出与导入的文件。
    OpenConnExport,
    ExportConnections,
    ImportConnections,
    /// 切换左侧栏的页签。
    SetSidebarTab(SidebarTab),
    /// 在浏览器里打开项目主页。
    OpenGithub,
    /// 打开连接的状态与详情。
    ShowServerInfo(u64),
    /// 重新读取运行状态。
    RefreshServerInfo(u64),
    /// 用户确认后的破坏性操作。
    Confirmed(Confirm),
}

/// SQL 库中的文件夹。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SqlFolder {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub parent: Option<u64>,
}

/// SQL 库里保存的一段 SQL。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SqlSnippet {
    pub id: u64,
    pub name: String,
    pub sql: String,
    #[serde(default)]
    pub folder: Option<u64>,
}

/// 新建 / 重命名 SQL 片段或文件夹的草稿。
#[derive(Clone, Debug)]
pub struct SqlDraft {
    /// `Some` 表示编辑已有片段。
    pub id: Option<u64>,
    pub folder: Option<u64>,
    pub name: String,
    pub sql: String,
    /// 只新建文件夹，不保存 SQL。
    pub folder_only: bool,
    pub error: Option<String>,
}

/// 持久化到本地的标签页，重启后恢复。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionTab {
    #[serde(default)]
    pub id: u64,
    pub title: String,
    pub kind: TabKind,
    #[serde(default)]
    pub conn: Option<u64>,
    #[serde(default)]
    pub sql: String,
    #[serde(default)]
    pub object: Option<(String, String)>,
    #[serde(default)]
    pub filter: String,
}

#[cfg(test)]
mod config_tests {
    use super::{ConnectionConfig, SslMode};

    #[test]
    fn old_config_without_new_fields_still_loads() {
        let json = r#"{
            "id": 1,
            "name": "旧连接",
            "kind": "Sqlite",
            "host": "127.0.0.1",
            "port": 0,
            "user": "",
            "password": "",
            "database": "/tmp/old.db",
            "save_password": true,
            "group": null,
            "read_only": false,
            "timeout_secs": 0
        }"#;
        let cfg: ConnectionConfig = serde_json::from_str(json).unwrap();
        assert_eq!(cfg.ssl_mode, SslMode::Default);
        assert_eq!(cfg.connect_timeout_secs, 0);
        assert!(cfg.socket.is_empty());
        assert!(!cfg.keyring);
    }
}
