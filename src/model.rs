//! 应用数据模型：连接配置、对象树、查询结果与标签页。

use std::collections::BTreeSet;

use cpui::Sort;
use serde::{Deserialize, Serialize};

/// 支持的数据库类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DbKind {
    Sqlite,
    Postgres,
    MySql,
}

impl DbKind {
    pub fn label(self) -> &'static str {
        match self {
            DbKind::Sqlite => "SQLite",
            DbKind::Postgres => "PostgreSQL",
            DbKind::MySql => "MySQL",
        }
    }

    pub fn default_port(self) -> u16 {
        match self {
            DbKind::Sqlite => 0,
            DbKind::Postgres => 5432,
            DbKind::MySql => 3306,
        }
    }
}

fn default_port() -> u16 {
    5432
}

fn default_true() -> bool {
    true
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
        }
    }

    /// 侧栏与状态栏中的简短描述。
    pub fn summary(&self) -> String {
        match self.kind {
            DbKind::Sqlite => {
                if self.database.is_empty() {
                    String::from("未选择数据库文件")
                } else {
                    self.database.clone()
                }
            }
            _ => {
                let db = if self.database.is_empty() {
                    String::new()
                } else {
                    format!("/{}", self.database)
                };
                format!("{}@{}:{}{}", self.user, self.host, self.port, db)
            }
        }
    }
}

/// 对象树中的一个节点。
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NodeKey {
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
    pub fn connection(&self) -> u64 {
        match self {
            NodeKey::Connection(id) => *id,
            NodeKey::Schema(id, _) => *id,
            NodeKey::Table { conn, .. } => *conn,
            NodeKey::Column { conn, .. } => *conn,
        }
    }
}

/// 表或视图。
#[derive(Clone, Debug)]
pub struct TableEntry {
    pub name: String,
    pub is_view: bool,
}

/// 一列的元数据。
#[derive(Clone, Debug)]
pub struct ColumnInfo {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub default: Option<String>,
    pub primary_key: bool,
}

/// 结果集的列。
#[derive(Clone, Debug)]
pub struct ResultColumn {
    pub name: String,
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabKind {
    Query,
    Table,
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
    pub request: Option<u64>,
    pub last_sql: String,
    pub sort: Option<Sort>,
    pub page: usize,
    pub page_size: usize,
    pub limit: usize,
    /// 表数据标签页的 WHERE 条件。
    pub filter: String,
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
            request: None,
            last_sql: String::new(),
            sort: None,
            page: 0,
            page_size: 100,
            limit: 1000,
            filter: String::new(),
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
            request: None,
            last_sql: String::new(),
            sort: None,
            page: 0,
            page_size: 100,
            limit: 1000,
            filter: String::new(),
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

/// SQL 历史中的一条。
#[derive(Clone, Debug)]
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

/// 新建表 / 添加列时的一列草稿。
#[derive(Clone, Debug)]
pub struct ColumnDraft {
    pub name: String,
    pub data_type: String,
    pub primary_key: bool,
    pub not_null: bool,
    pub default: String,
}

impl ColumnDraft {
    pub fn new(index: usize) -> ColumnDraft {
        ColumnDraft {
            name: format!("column_{}", index + 1),
            data_type: String::from("INTEGER"),
            primary_key: index == 0,
            not_null: false,
            default: String::new(),
        }
    }
}

/// 新建表的表设计器。
#[derive(Clone, Debug)]
pub struct TableDesigner {
    pub conn: u64,
    pub schema: String,
    pub name: String,
    pub columns: Vec<ColumnDraft>,
    pub error: Option<String>,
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

/// 需要用户确认的破坏性操作。
#[derive(Clone, Debug)]
pub enum Confirm {
    DeleteConnection(u64),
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
    DeleteRows(u64),
}

/// 界面里触发、稍后统一执行的动作，避免绘制过程中重复借用状态。
#[derive(Clone, Debug)]
pub enum Action {
    NewConnection,
    EditConnection(u64),
    Connect(u64),
    Disconnect(u64),
    AskDeleteConnection(u64),
    RefreshConnection(u64),
    RefreshSchema(u64, String),
    RefreshTable(u64, String, String),
    OpenTable(u64, String, String),
    NewQueryTab(Option<u64>),
    CloseTab(u64),
    RunTab(u64),
    RefreshTab(u64),
    ExportTab(u64),
    GenerateSelect(u64, String, String),
    CopyText(String),
    ToggleInspector,
    SetAppearance(Option<bool>),
    OpenHistory(usize),
    ToggleHistory,
    ClearHistory,
    ShowAbout,
    SaveConnection {
        connect: bool,
    },
    /// 打开行编辑器；`row` 为结果集里的行号。
    EditRow(u64, usize),
    InsertRow(u64),
    DuplicateRow(u64, usize),
    /// 删除表格中选中的行。
    AskDeleteRows(u64),
    SubmitRow,
    /// 表结构操作。
    NewTable(u64, String),
    SaveNewTable,
    AskDropTable(u64, String, String),
    AskTruncateTable(u64, String, String),
    AskDropColumn(u64, String, String, String),
    OpenAddColumn(u64, String, String),
    SaveAddColumn,
    OpenRenameTable(u64, String, String),
    SaveRenameTable,
    ShowDdl(u64, String, String),
    /// 用户确认后的破坏性操作。
    Confirmed(Confirm),
}
