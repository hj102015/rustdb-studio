//! 应用数据模型：连接配置、对象树、查询结果与标签页。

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

/// 界面里触发、稍后统一执行的动作，避免绘制过程中重复借用状态。
#[derive(Clone, Debug)]
pub enum Action {
    NewConnection,
    EditConnection(u64),
    Connect(u64),
    Disconnect(u64),
    DeleteConnection(u64),
    AskDelete(u64),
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
    ToggleHistory,
    OpenHistory(usize),
    ClearHistory,
    ShowAbout,
    SaveConnection { connect: bool },
}
