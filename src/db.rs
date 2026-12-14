//! 数据库连接、元数据读取与查询执行。
//!
//! 每个连接在后台线程中持有一个 `Engine`，界面通过通道发送请求，
//! 结果准备好后由 `Waker` 唤醒界面重绘。

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpui::Waker;

use crate::model::{
    ColumnInfo, ConnectionConfig, DbDriver, DbKind, ForeignKeyInfo, IndexInfo, QueryResult,
    ResultColumn, SslMode, TableEntry, TxAction,
};

/// 后台线程收到的请求。
pub enum Request {
    LoadSchemas,
    LoadTables {
        schema: String,
    },
    LoadColumns {
        schema: String,
        table: String,
    },
    /// 读取表的索引与外键。
    LoadIndexes {
        schema: String,
        table: String,
    },
    Query {
        id: u64,
        sql: String,
        max_rows: usize,
    },
    /// 执行不需要结果集的语句，例如建表、删表。
    Exec {
        sql: String,
        schema: Option<String>,
        table: Option<String>,
    },
    /// 行内编辑写入单个单元格，结果不影响标签页正在执行的查询。
    Edit {
        tab: u64,
        sql: String,
    },
    /// 读取对象的建表语句。
    Ddl {
        schema: String,
        table: String,
        /// 对象是视图时按视图定义生成语句。
        view: bool,
    },
    /// 统计表数据行数，结果回到对应标签页。
    Count {
        tab: u64,
        sql: String,
    },
    /// 批量执行语句，逐条回报进度。
    Batch {
        id: u64,
        sqls: Vec<String>,
    },
    /// 读取整张表的数据，用于跨连接复制。
    FetchRows {
        id: u64,
        sql: String,
    },
    /// 读取数据库运行状态。
    ServerInfo,
    /// 开始、提交或回滚事务。
    Transaction {
        action: TxAction,
    },
    /// 读取视图的 SELECT 定义。
    ViewSql {
        schema: String,
        view: String,
    },
    /// 生成整个架构的结构脚本。
    SchemaScript {
        schema: String,
    },
}

/// 后台线程返回的事件。
pub enum Event {
    Connected {
        info: String,
    },
    Failed {
        request: Option<u64>,
        message: String,
    },
    Schemas(Vec<String>),
    /// 读取库 / Schema 列表失败，单独回传以便界面显示错误并停下重试。
    SchemasFailed {
        message: String,
    },
    Tables {
        schema: String,
        tables: Vec<TableEntry>,
    },
    Columns {
        schema: String,
        table: String,
        columns: Vec<ColumnInfo>,
    },
    /// 表的索引与外键。
    Indexes {
        schema: String,
        table: String,
        indexes: Vec<IndexInfo>,
        foreign_keys: Vec<ForeignKeyInfo>,
    },
    QueryDone {
        request: u64,
        result: QueryResult,
    },
    Executed {
        schema: Option<String>,
        table: Option<String>,
        message: String,
    },
    /// 行内编辑的写入结果。
    Edited {
        tab: u64,
        ok: bool,
        message: String,
    },
    Ddl {
        schema: String,
        table: String,
        sql: String,
    },
    Count {
        tab: u64,
        total: usize,
    },
    /// 数据库运行状态。
    ServerInfo {
        fields: Vec<(String, String)>,
        error: Option<String>,
    },
    /// 批量执行的进度，`error` 有值时表示这条语句失败。
    BatchProgress {
        id: u64,
        done: usize,
        total: usize,
        error: Option<String>,
    },
    /// 跨连接复制时读取到的源表数据。
    Rows {
        id: u64,
        result: QueryResult,
    },
    /// 事务操作的结果。
    Transaction {
        action: TxAction,
        ok: bool,
        message: String,
    },
    /// 视图的 SELECT 定义。
    ViewSql {
        schema: String,
        view: String,
        sql: String,
    },
    /// 整个架构的结构脚本。
    SchemaScript {
        schema: String,
        sql: String,
    },
    Notice {
        message: String,
    },
}

/// 正在执行的语句的取消入口。不同数据库支持程度不同。
pub enum CancelHandle {
    Sqlite(Arc<rusqlite::InterruptHandle>),
    DuckDb(Arc<duckdb::InterruptHandle>),
    Postgres(postgres::CancelToken),
    /// 驱动没有提供取消能力（MySQL / SQL Server / ClickHouse）。
    None,
}

impl CancelHandle {
    pub fn supported(&self) -> bool {
        !matches!(self, CancelHandle::None)
    }

    pub fn cancel(&self) {
        match self {
            CancelHandle::Sqlite(handle) => handle.interrupt(),
            CancelHandle::DuckDb(handle) => handle.interrupt(),
            CancelHandle::Postgres(token) => {
                let _ = token.cancel_query(postgres::NoTls);
            }
            CancelHandle::None => {}
        }
    }
}

/// 一条连接的后台工作线程。
pub struct Worker {
    pub tx: Sender<Request>,
    pub rx: Receiver<Event>,
    cancel: Arc<Mutex<CancelHandle>>,
}

impl Worker {
    /// 请求中断当前语句；返回是否有可用的取消通道。
    pub fn cancel(&self) -> bool {
        match self.cancel.lock() {
            Ok(handle) => {
                if !handle.supported() {
                    return false;
                }
                handle.cancel();
                true
            }
            Err(_) => false,
        }
    }

    pub fn can_cancel(&self) -> bool {
        self.cancel
            .lock()
            .map(|handle| handle.supported())
            .unwrap_or(false)
    }
}

impl Worker {
    pub fn spawn(cfg: ConnectionConfig, waker: Waker) -> Worker {
        let (tx, requests) = channel();
        let (events, rx) = channel();
        let cancel = Arc::new(Mutex::new(CancelHandle::None));
        let shared = Arc::clone(&cancel);
        std::thread::spawn(move || {
            let target = if cfg.socket.trim().is_empty() {
                format!("{}:{}", cfg.host, cfg.port)
            } else {
                cfg.socket.clone()
            };
            crate::logging::log(format!(
                "开始连接 #{}：{} {} 库={} 用户={} SSL={:?} 只读={}",
                cfg.id,
                cfg.kind.label(),
                target,
                if cfg.database.is_empty() { "-" } else { &cfg.database },
                if cfg.user.is_empty() { "-" } else { &cfg.user },
                cfg.ssl_mode,
                cfg.read_only
            ));
            let mut engine = match Engine::connect(&cfg) {
                Ok(engine) => engine,
                Err(message) => {
                    crate::logging::log(format!("连接 #{} 失败：{message}", cfg.id));
                    let _ = events.send(Event::Failed {
                        request: None,
                        message,
                    });
                    waker.wake();
                    return;
                }
            };
            if let Ok(mut handle) = shared.lock() {
                *handle = engine.cancel_handle();
            }
            let info = match engine.info() {
                Ok(info) => info,
                Err(message) => {
                    crate::logging::log(format!("连接 #{} 读取版本失败：{message}", cfg.id));
                    String::new()
                }
            };
            crate::logging::log(format!("连接 #{} 成功，服务端版本：{info}", cfg.id));
            let _ = events.send(Event::Connected { info });
            waker.wake();
            while let Ok(request) = requests.recv() {
                let event = match request {
                    Request::LoadSchemas => match engine.schemas() {
                        Ok(schemas) => Some(Event::Schemas(schemas)),
                        Err(message) => Some(Event::SchemasFailed { message }),
                    },
                    Request::LoadTables { schema } => match engine.tables(&schema) {
                        Ok(tables) => Some(Event::Tables { schema, tables }),
                        Err(message) => Some(Event::Notice { message }),
                    },
                    Request::LoadColumns { schema, table } => {
                        match engine.columns(&schema, &table) {
                            Ok(columns) => Some(Event::Columns {
                                schema,
                                table,
                                columns,
                            }),
                            Err(message) => Some(Event::Notice { message }),
                        }
                    }
                    Request::LoadIndexes { schema, table } => {
                        match engine.indexes(&schema, &table) {
                            Ok((indexes, foreign_keys)) => Some(Event::Indexes {
                                schema,
                                table,
                                indexes,
                                foreign_keys,
                            }),
                            Err(message) => Some(Event::Notice { message }),
                        }
                    }
                    Request::Query { id, sql, max_rows } => {
                        let started = Instant::now();
                        match engine.query(&sql, max_rows) {
                            Ok(mut result) => {
                                result.elapsed_ms = started.elapsed().as_millis();
                                Some(Event::QueryDone {
                                    request: id,
                                    result,
                                })
                            }
                            Err(message) => Some(Event::Failed {
                                request: Some(id),
                                message,
                            }),
                        }
                    }
                    Request::Exec { sql, schema, table } => match engine.query(&sql, 1) {
                        Ok(result) => {
                            let message = match result.affected_rows {
                                Some(affected) => format!("执行成功，影响 {affected} 行"),
                                None => String::from("执行成功"),
                            };
                            Some(Event::Executed {
                                schema,
                                table,
                                message,
                            })
                        }
                        Err(message) => Some(Event::Notice { message }),
                    },
                    Request::Edit { tab, sql } => match engine.query(&sql, 1) {
                        Ok(result) => {
                            let message = match result.affected_rows {
                                Some(affected) => format!("已保存修改（影响 {affected} 行）"),
                                None => String::from("已保存修改"),
                            };
                            Some(Event::Edited {
                                tab,
                                ok: true,
                                message,
                            })
                        }
                        Err(message) => Some(Event::Edited {
                            tab,
                            ok: false,
                            message,
                        }),
                    },
                    Request::Ddl {
                        schema,
                        table,
                        view,
                    } => match engine.ddl(&schema, &table, view) {
                        Ok(sql) => Some(Event::Ddl { schema, table, sql }),
                        Err(message) => Some(Event::Notice { message }),
                    },
                    Request::Count { tab, sql } => match engine.query(&sql, 1) {
                        Ok(result) => {
                            let total = result
                                .rows
                                .first()
                                .and_then(|row| row.first())
                                .and_then(|cell| cell.as_deref())
                                .and_then(|text| text.trim().parse::<usize>().ok())
                                .unwrap_or(0);
                            Some(Event::Count { tab, total })
                        }
                        Err(_) => None,
                    },
                    Request::ServerInfo => Some(match engine.server_info() {
                        Ok(fields) => Event::ServerInfo {
                            fields,
                            error: None,
                        },
                        Err(message) => Event::ServerInfo {
                            fields: Vec::new(),
                            error: Some(message),
                        },
                    }),
                    Request::Batch { id, sqls } => {
                        let total = sqls.len();
                        for (index, sql) in sqls.iter().enumerate() {
                            let error = match engine.query(sql, 1) {
                                Ok(_) => None,
                                Err(message) => Some(message),
                            };
                            let failed = error.is_some();
                            if events
                                .send(Event::BatchProgress {
                                    id,
                                    done: index + 1,
                                    total,
                                    error,
                                })
                                .is_err()
                            {
                                return;
                            }
                            waker.wake();
                            if failed {
                                break;
                            }
                        }
                        None
                    }
                    Request::FetchRows { id, sql } => match engine.query(&sql, 500_000) {
                        Ok(result) => Some(Event::Rows { id, result }),
                        Err(message) => Some(Event::Notice { message }),
                    },
                    Request::Transaction { action } => match engine.transaction(action) {
                        Ok(()) => Some(Event::Transaction {
                            action,
                            ok: true,
                            message: transaction_message(action).to_string(),
                        }),
                        Err(message) => Some(Event::Transaction {
                            action,
                            ok: false,
                            message,
                        }),
                    },
                    Request::ViewSql { schema, view } => {
                        match engine.view_sql(&schema, &view) {
                            Ok(sql) => Some(Event::ViewSql { schema, view, sql }),
                            Err(message) => Some(Event::Notice { message }),
                        }
                    }
                    Request::SchemaScript { schema } => match engine.schema_script(&schema) {
                        Ok(sql) => Some(Event::SchemaScript { schema, sql }),
                        Err(message) => Some(Event::Notice { message }),
                    },
                };
                if let Some(event) = event {
                    if events.send(event).is_err() {
                        break;
                    }
                    waker.wake();
                }
            }
            crate::logging::log(format!("连接 #{} 线程结束", cfg.id));
        });
        Worker { tx, rx, cancel }
    }
}

/// 具体数据库实现。
enum Engine {
    Sqlite(rusqlite::Connection),
    DuckDb(duckdb::Connection),
    Postgres(postgres::Client),
    MySql(mysql::Conn),
    SqlServer(SqlServerEngine),
    ClickHouse(ClickHouseEngine),
}

/// SQL Server：tiberius 是异步的，在后台线程里自带一个小型运行时。
struct SqlServerEngine {
    client: tiberius::Client<tokio_util::compat::Compat<tokio::net::TcpStream>>,
    runtime: tokio::runtime::Runtime,
}

/// ClickHouse：通过 HTTP 接口访问。
struct ClickHouseEngine {
    url: String,
    user: String,
    password: String,
    database: String,
    readonly: bool,
    agent: ureq::Agent,
}

impl Engine {
    fn connect(cfg: &ConnectionConfig) -> Result<Engine, String> {
        match cfg.kind.driver() {
            DbDriver::Sqlite => {
                if cfg.database.trim().is_empty() {
                    return Err(String::from("请先选择 SQLite 数据库文件"));
                }
                let conn = if cfg.read_only {
                    rusqlite::Connection::open_with_flags(
                        &cfg.database,
                        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
                    )
                    .map_err(|e| e.to_string())?
                } else {
                    rusqlite::Connection::open(&cfg.database).map_err(|e| e.to_string())?
                };
                let _ = conn.execute_batch("PRAGMA foreign_keys = ON;");
                Ok(Engine::Sqlite(conn))
            }
            DbDriver::DuckDb => {
                if cfg.database.trim().is_empty() {
                    return Err(String::from("请先选择 DuckDB 数据库文件"));
                }
                let mut config = duckdb::Config::default();
                if cfg.read_only {
                    config = config
                        .access_mode(duckdb::AccessMode::ReadOnly)
                        .map_err(|e| e.to_string())?;
                }
                let conn = duckdb::Connection::open_with_flags(&cfg.database, config)
                    .map_err(|e| e.to_string())?;
                Ok(Engine::DuckDb(conn))
            }
            DbDriver::Postgres => {
                let mut config = postgres::Config::new();
                let host = if cfg.socket.trim().is_empty() {
                    cfg.host.as_str()
                } else {
                    cfg.socket.trim()
                };
                config
                    .host(host)
                    .port(cfg.port)
                    .user(&cfg.user)
                    .application_name("rustdb-studio");
                if !cfg.password.is_empty() {
                    config.password(&cfg.password);
                }
                if !cfg.database.is_empty() {
                    config.dbname(&cfg.database);
                }
                if cfg.read_only {
                    config.options("-c default_transaction_read_only=on");
                }
                if cfg.connect_timeout_secs > 0 {
                    config.connect_timeout(Duration::from_secs(
                        cfg.connect_timeout_secs as u64,
                    ));
                }
                match cfg.ssl_mode {
                    SslMode::Default | SslMode::Disable => config
                        .connect(postgres::NoTls)
                        .map(Engine::Postgres)
                        .map_err(|e| e.to_string()),
                    mode => {
                        config.ssl_mode(match mode {
                            SslMode::Prefer => postgres::config::SslMode::Prefer,
                            _ => postgres::config::SslMode::Require,
                        });
                        let tls = pg_tls_connector()?;
                        config
                            .connect(tls)
                            .map(Engine::Postgres)
                            .map_err(|e| e.to_string())
                    }
                }
            }
            DbDriver::MySql => {
                let mut conn = match mysql_conn(
                    cfg,
                    matches!(cfg.ssl_mode, SslMode::Prefer | SslMode::Require),
                ) {
                    Ok(conn) => conn,
                    Err(error)
                        if cfg.ssl_mode == SslMode::Prefer
                            && matches!(
                                error,
                                mysql::Error::DriverError(mysql::DriverError::TlsNotSupported)
                            ) =>
                    {
                        mysql_conn(cfg, false).map_err(|error| error.to_string())?
                    }
                    Err(error) => return Err(error.to_string()),
                };
                if cfg.read_only {
                    use mysql::prelude::Queryable;
                    let _ = conn.query_drop("SET SESSION TRANSACTION READ ONLY");
                }
                Ok(Engine::MySql(conn))
            }
            DbDriver::SqlServer => Ok(Engine::SqlServer(SqlServerEngine::connect(cfg)?)),
            DbDriver::ClickHouse => Ok(Engine::ClickHouse(ClickHouseEngine::connect(cfg)?)),
        }
    }

    fn driver(&self) -> DbDriver {
        match self {
            Engine::Sqlite(_) => DbDriver::Sqlite,
            Engine::DuckDb(_) => DbDriver::DuckDb,
            Engine::Postgres(_) => DbDriver::Postgres,
            Engine::MySql(_) => DbDriver::MySql,
            Engine::SqlServer(_) => DbDriver::SqlServer,
            Engine::ClickHouse(_) => DbDriver::ClickHouse,
        }
    }

    /// 具体数据库类型的代表值，只用于生成 SQL 时的标识符引用。
    fn db_kind(&self) -> DbKind {
        match self.driver() {
            DbDriver::Sqlite => DbKind::Sqlite,
            DbDriver::DuckDb => DbKind::DuckDb,
            DbDriver::Postgres => DbKind::Postgres,
            DbDriver::MySql => DbKind::MySql,
            DbDriver::SqlServer => DbKind::SqlServer,
            DbDriver::ClickHouse => DbKind::ClickHouse,
        }
    }

    /// 拿到当前连接的中断入口，供界面线程取消长查询。
    fn cancel_handle(&self) -> CancelHandle {
        match self {
            Engine::Sqlite(conn) => {
                CancelHandle::Sqlite(Arc::new(conn.get_interrupt_handle()))
            }
            Engine::DuckDb(conn) => CancelHandle::DuckDb(conn.interrupt_handle()),
            Engine::Postgres(client) => CancelHandle::Postgres(client.cancel_token()),
            Engine::MySql(_) | Engine::SqlServer(_) | Engine::ClickHouse(_) => {
                CancelHandle::None
            }
        }
    }

    fn info(&mut self) -> Result<String, String> {
        let sql = match self {
            Engine::Sqlite(_) => "SELECT sqlite_version()",
            Engine::DuckDb(_) => "SELECT version()",
            Engine::Postgres(_) => "SHOW server_version",
            Engine::MySql(_) => "SELECT VERSION()",
            Engine::SqlServer(_) => "SELECT CAST(SERVERPROPERTY('ProductVersion') AS varchar(64))",
            Engine::ClickHouse(_) => "SELECT version()",
        };
        let result = self.query(sql, 1)?;
        Ok(result
            .rows
            .first()
            .and_then(|row| row.first())
            .and_then(|cell| cell.clone())
            .unwrap_or_default())
    }

    /// 数据库运行状态，按名称与取值返回，供详情对话框展示。
    fn server_info(&mut self) -> Result<Vec<(String, String)>, String> {
        let sql = match self {
            Engine::Sqlite(_) => {
                "SELECT sqlite_version() AS version, (SELECT page_count FROM pragma_page_count) AS pages, (SELECT page_size FROM pragma_page_size) AS page_size, (SELECT freelist_count FROM pragma_freelist_count) AS free_pages"
            }
            Engine::DuckDb(_) => "SELECT version() AS version, current_database() AS database",
            Engine::Postgres(_) => {
                "SELECT version() AS version, current_database() AS database, pg_size_pretty(pg_database_size(current_database())) AS size, (SELECT count(*)::text FROM pg_stat_activity) AS connections"
            }
            Engine::MySql(_) => "SELECT VERSION() AS version, @@hostname AS host, @@port AS port, @@character_set_server AS charset, @@max_connections AS max_connections",
            Engine::SqlServer(_) => {
                "SELECT CAST(SERVERPROPERTY('ProductVersion') AS varchar(64)) AS version, DB_NAME() AS database"
            }
            Engine::ClickHouse(_) => "SELECT version() AS version, currentDatabase() AS database",
        };
        let result = self.query(sql, 1)?;
        let row = result.rows.first().cloned().unwrap_or_default();
        Ok(result
            .columns
            .iter()
            .enumerate()
            .map(|(index, column)| {
                let label = match column.name.as_str() {
                    "version" => "版本",
                    "database" => "当前数据库",
                    "size" => "库大小",
                    "connections" => "当前连接数",
                    "host" => "主机名",
                    "port" => "端口",
                    "charset" => "字符集",
                    "max_connections" => "最大连接数",
                    "pages" => "总页数",
                    "page_size" => "页大小",
                    "free_pages" => "空闲页",
                    other => other,
                };
                (
                    label.to_string(),
                    row.get(index).cloned().flatten().unwrap_or_default(),
                )
            })
            .collect())
    }

    /// 读取对象的建表语句。PostgreSQL 没有直接命令，按列信息拼一份。
    fn ddl(&mut self, schema: &str, table: &str, view: bool) -> Result<String, String> {
        if view {
            // 视图的定义在各方言里形式不同，统一还原成 CREATE VIEW ... AS SELECT。
            let select = self.view_sql(schema, table)?;
            let object = object_name(self.db_kind(), schema, table);
            return Ok(format!("CREATE VIEW {object} AS\n{select};"));
        }
        match self.driver() {
            DbDriver::Sqlite => {
                let sql = format!(
                    "SELECT sql FROM sqlite_master WHERE name = {} LIMIT 1",
                    sql_str(table)
                );
                let result = self.query(&sql, 1)?;
                Ok(result
                    .rows
                    .first()
                    .and_then(|row| row.first().cloned().flatten())
                    .unwrap_or_default())
            }
            DbDriver::MySql => {
                let sql = format!(
                    "SHOW CREATE TABLE {}.{}",
                    quote_ident(DbKind::MySql, schema),
                    quote_ident(DbKind::MySql, table)
                );
                let result = self.query(&sql, 1)?;
                Ok(result
                    .rows
                    .first()
                    .and_then(|row| row.get(1).cloned().flatten())
                    .unwrap_or_default())
            }
            DbDriver::Postgres => {
                let columns = self.columns(schema, table)?;
                Ok(compose_ddl(DbKind::Postgres, schema, table, &columns))
            }
            DbDriver::DuckDb => {
                let sql = format!(
                    "SELECT sql FROM duckdb_tables() WHERE schema_name = {} AND table_name = {}",
                    sql_str(schema),
                    sql_str(table)
                );
                let result = self.query(&sql, 1)?;
                let ddl = result
                    .rows
                    .first()
                    .and_then(|row| row.first().cloned().flatten())
                    .unwrap_or_default();
                if !ddl.is_empty() {
                    return Ok(ddl);
                }
                let sql = format!(
                    "SELECT sql FROM duckdb_views() WHERE schema_name = {} AND view_name = {}",
                    sql_str(schema),
                    sql_str(table)
                );
                let result = self.query(&sql, 1)?;
                Ok(result
                    .rows
                    .first()
                    .and_then(|row| row.first().cloned().flatten())
                    .unwrap_or_default())
            }
            DbDriver::SqlServer => {
                let columns = self.columns(schema, table)?;
                Ok(compose_ddl(DbKind::SqlServer, schema, table, &columns))
            }
            DbDriver::ClickHouse => {
                let sql = format!(
                    "SHOW CREATE TABLE {}",
                    object_name(DbKind::ClickHouse, schema, table)
                );
                let result = self.query(&sql, 1)?;
                Ok(result
                    .rows
                    .first()
                    .and_then(|row| row.first().cloned().flatten())
                    .unwrap_or_default())
            }
        }
    }

    fn schemas(&mut self) -> Result<Vec<String>, String> {
        match self {
            Engine::Sqlite(_) => Ok(vec![String::from("main")]),
            Engine::Postgres(_) => {
                // 直接用 pg_namespace，GaussDB / openGauss 等兼容库里
                // information_schema.schemata 未必可用，而系统表一定存在。
                let result = self.query(
                    "SELECT n.nspname FROM pg_catalog.pg_namespace n \
                     WHERE n.nspname <> 'information_schema' \
                       AND n.nspname NOT LIKE 'pg\\_%' \
                     ORDER BY n.nspname",
                    1000,
                )?;
                Ok(collect_column(&result, 0))
            }
            Engine::MySql(_) => {
                let result = self.query("SHOW DATABASES", 5000)?;
                Ok(collect_column(&result, 0))
            }
            Engine::DuckDb(_) => {
                let result = self.query(
                    "SELECT DISTINCT schema_name FROM information_schema.schemata \
                     WHERE schema_name NOT IN ('information_schema', 'pg_catalog') \
                     ORDER BY schema_name",
                    1000,
                )?;
                Ok(collect_column(&result, 0))
            }
            Engine::SqlServer(_) => {
                let result = self.query(
                    "SELECT name FROM sys.databases \
                     WHERE name NOT IN ('master', 'tempdb', 'model', 'msdb') \
                     ORDER BY name",
                    5000,
                )?;
                Ok(collect_column(&result, 0))
            }
            Engine::ClickHouse(_) => {
                let result = self.query(
                    "SELECT name FROM system.databases \
                     WHERE name NOT IN ('system', 'INFORMATION_SCHEMA', 'information_schema') \
                     ORDER BY name",
                    5000,
                )?;
                Ok(collect_column(&result, 0))
            }
        }
    }

    fn tables(&mut self, schema: &str) -> Result<Vec<TableEntry>, String> {
        let sql = match self {
            Engine::Sqlite(_) => String::from(
                "SELECT name, type, '' FROM sqlite_master \
                 WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite_%' \
                 ORDER BY type, name",
            ),
            Engine::Postgres(_) => format!(
                "SELECT t.table_name, t.table_type, COALESCE(\
                    pg_catalog.obj_description(\
                        pg_catalog.to_regclass(\
                            pg_catalog.quote_ident(t.table_schema) || '.' || \
                            pg_catalog.quote_ident(t.table_name)\
                        )::oid,\
                        'pg_class'\
                    ), '') \
                 FROM information_schema.tables t \
                 WHERE t.table_schema = {} ORDER BY t.table_name",
                sql_str(schema)
            ),
            Engine::MySql(_) => format!(
                "SELECT table_name, table_type, COALESCE(table_comment, '') \
                 FROM information_schema.tables \
                 WHERE table_schema = {} ORDER BY table_name",
                sql_str(schema)
            ),
            Engine::DuckDb(_) => format!(
                "SELECT table_name, 'BASE TABLE', COALESCE(comment, '') \
                 FROM duckdb_tables() WHERE schema_name = {} \
                 UNION ALL \
                 SELECT view_name, 'VIEW', COALESCE(comment, '') \
                 FROM duckdb_views() WHERE schema_name = {} \
                 ORDER BY 1",
                sql_str(schema),
                sql_str(schema)
            ),
            Engine::SqlServer(_) => {
                let db = quote_ident(DbKind::SqlServer, schema);
                format!(
                    "SELECT t.TABLE_NAME, t.TABLE_TYPE, \
                        COALESCE(CAST(ep.value AS NVARCHAR(MAX)), '') \
                     FROM {db}.INFORMATION_SCHEMA.TABLES t \
                     LEFT JOIN {db}.sys.schemas s ON s.name = t.TABLE_SCHEMA \
                     LEFT JOIN {db}.sys.objects o \
                       ON o.schema_id = s.schema_id AND o.name = t.TABLE_NAME \
                     LEFT JOIN {db}.sys.extended_properties ep \
                       ON ep.class = 1 AND ep.major_id = o.object_id \
                      AND ep.minor_id = 0 AND ep.name = 'MS_Description' \
                     WHERE t.TABLE_SCHEMA = 'dbo' ORDER BY t.TABLE_NAME"
                )
            }
            Engine::ClickHouse(_) => format!(
                "SELECT name, engine, COALESCE(comment, '') FROM system.tables \
                 WHERE database = {} ORDER BY name",
                sql_str(schema)
            ),
        };
        let result = self.query(&sql, 100_000)?;
        Ok(result
            .rows
            .iter()
            .filter_map(|row| {
                let name = row.first().and_then(|v| v.clone())?;
                let kind = row.get(1).and_then(|v| v.as_deref()).unwrap_or("");
                let kind = kind.to_ascii_lowercase();
                Some(TableEntry {
                    name,
                    is_view: kind.contains("view"),
                    comment: row.get(2).and_then(|v| v.clone()).unwrap_or_default(),
                })
            })
            .collect())
    }

    fn columns(&mut self, schema: &str, table: &str) -> Result<Vec<ColumnInfo>, String> {
        match self {
            Engine::Sqlite(_) => {
                let sql = format!("PRAGMA table_info({})", sql_str(table));
                let result = self.query(&sql, 10_000)?;
                Ok(result
                    .rows
                    .iter()
                    .filter_map(|row| {
                        Some(ColumnInfo {
                            name: row.get(1).and_then(|v| v.clone())?,
                            data_type: row.get(2).and_then(|v| v.clone()).unwrap_or_default(),
                            nullable: row.get(3).and_then(|v| v.as_deref()) == Some("0"),
                            default: row.get(4).and_then(|v| v.clone()),
                            primary_key: row.get(5).and_then(|v| v.as_deref()).unwrap_or("0")
                                != "0",
                            comment: String::new(),
                            extra: String::new(),
                            collation: String::new(),
                        })
                    })
                    .collect())
            }
            Engine::Postgres(_) => {
                let sql = format!(
                    "SELECT c.column_name, c.data_type, c.is_nullable, \
                        COALESCE(c.column_default, ''), \
                        EXISTS ( \
                            SELECT 1 FROM information_schema.table_constraints tc \
                            JOIN information_schema.key_column_usage kcu \
                              ON tc.constraint_name = kcu.constraint_name \
                             AND tc.table_schema = kcu.table_schema \
                            WHERE tc.constraint_type = 'PRIMARY KEY' \
                              AND tc.table_schema = c.table_schema \
                              AND tc.table_name = c.table_name \
                              AND kcu.column_name = c.column_name \
                        ), COALESCE(pg_catalog.col_description(\
                            pg_catalog.to_regclass(\
                                pg_catalog.quote_ident(c.table_schema) || '.' || \
                                pg_catalog.quote_ident(c.table_name)\
                            )::oid,\
                            c.ordinal_position\
                        ), '') \
                     FROM information_schema.columns c \
                     WHERE c.table_schema = {} AND c.table_name = {} \
                     ORDER BY c.ordinal_position",
                    sql_str(schema),
                    sql_str(table)
                );
                let result = self.query(&sql, 10_000)?;
                Ok(result
                    .rows
                    .iter()
                    .filter_map(|row| {
                        let default = row.get(3).and_then(|v| v.clone());
                        Some(ColumnInfo {
                            name: row.get(0).and_then(|v| v.clone())?,
                            data_type: row.get(1).and_then(|v| v.clone()).unwrap_or_default(),
                            nullable: row.get(2).and_then(|v| v.as_deref()) == Some("YES"),
                            default: default.filter(|s| !s.is_empty()),
                            primary_key: matches!(
                                row.get(4).and_then(|v| v.as_deref()),
                                Some("t") | Some("true") | Some("1")
                            ),
                            comment: row.get(5).and_then(|v| v.clone()).unwrap_or_default(),
                            extra: String::new(),
                            collation: String::new(),
                        })
                    })
                    .collect())
            }
            Engine::MySql(_) => {
                let sql = format!(
                    "SELECT column_name, column_type, is_nullable, \
                        COALESCE(column_default, ''), column_key, \
                        COALESCE(extra, ''), COALESCE(collation_name, ''), \
                        COALESCE(column_comment, '') \
                     FROM information_schema.columns \
                     WHERE table_schema = {} AND table_name = {} \
                     ORDER BY ordinal_position",
                    sql_str(schema),
                    sql_str(table)
                );
                let result = self.query(&sql, 10_000)?;
                Ok(result
                    .rows
                    .iter()
                    .filter_map(|row| {
                        let default = row.get(3).and_then(|v| v.clone());
                        Some(ColumnInfo {
                            name: row.get(0).and_then(|v| v.clone())?,
                            data_type: row.get(1).and_then(|v| v.clone()).unwrap_or_default(),
                            nullable: row.get(2).and_then(|v| v.as_deref()) == Some("YES"),
                            default: default.filter(|s| !s.is_empty()),
                            primary_key: row.get(4).and_then(|v| v.as_deref()) == Some("PRI"),
                            extra: row.get(5).and_then(|v| v.clone()).unwrap_or_default(),
                            collation: row.get(6).and_then(|v| v.clone()).unwrap_or_default(),
                            comment: row.get(7).and_then(|v| v.clone()).unwrap_or_default(),
                        })
                    })
                    .collect())
            }
            Engine::DuckDb(_) => {
                let sql = format!(
                    "SELECT c.column_name, c.data_type, c.is_nullable, \
                        COALESCE(c.column_default, ''), \
                        EXISTS ( \
                            SELECT 1 FROM information_schema.table_constraints tc \
                            JOIN information_schema.key_column_usage kcu \
                              ON tc.constraint_name = kcu.constraint_name \
                             AND tc.table_schema = kcu.table_schema \
                            WHERE tc.constraint_type = 'PRIMARY KEY' \
                              AND tc.table_schema = c.table_schema \
                              AND tc.table_name = c.table_name \
                              AND kcu.column_name = c.column_name \
                        ), COALESCE((\
                            SELECT dc.comment FROM duckdb_columns() dc \
                            WHERE dc.schema_name = c.table_schema \
                              AND dc.table_name = c.table_name \
                              AND dc.column_name = c.column_name\
                        ), '') \
                     FROM information_schema.columns c \
                     WHERE c.table_schema = {} AND c.table_name = {} \
                     ORDER BY c.ordinal_position",
                    sql_str(schema),
                    sql_str(table)
                );
                let result = self.query(&sql, 10_000)?;
                Ok(result
                    .rows
                    .iter()
                    .filter_map(|row| {
                        let default = row.get(3).and_then(|v| v.clone());
                        Some(ColumnInfo {
                            name: row.get(0).and_then(|v| v.clone())?,
                            data_type: row.get(1).and_then(|v| v.clone()).unwrap_or_default(),
                            nullable: row.get(2).and_then(|v| v.as_deref()) == Some("YES"),
                            default: default.filter(|s| !s.is_empty()),
                            primary_key: matches!(
                                row.get(4).and_then(|v| v.as_deref()),
                                Some("t") | Some("true") | Some("1")
                            ),
                            comment: row.get(5).and_then(|v| v.clone()).unwrap_or_default(),
                            extra: String::new(),
                            collation: String::new(),
                        })
                    })
                    .collect())
            }
            Engine::SqlServer(_) => {
                let db = quote_ident(DbKind::SqlServer, schema);
                let sql = format!(
                    "SELECT c.COLUMN_NAME, c.DATA_TYPE, c.IS_NULLABLE, \
                        COALESCE(c.COLUMN_DEFAULT, ''), \
                        CASE WHEN EXISTS ( \
                            SELECT 1 FROM {db}.INFORMATION_SCHEMA.TABLE_CONSTRAINTS tc \
                            JOIN {db}.INFORMATION_SCHEMA.KEY_COLUMN_USAGE kcu \
                              ON tc.CONSTRAINT_NAME = kcu.CONSTRAINT_NAME \
                             AND tc.TABLE_SCHEMA = kcu.TABLE_SCHEMA \
                             AND tc.TABLE_NAME = kcu.TABLE_NAME \
                            WHERE tc.CONSTRAINT_TYPE = 'PRIMARY KEY' \
                              AND tc.TABLE_SCHEMA = 'dbo' \
                              AND tc.TABLE_NAME = c.TABLE_NAME \
                              AND kcu.COLUMN_NAME = c.COLUMN_NAME \
                        ) THEN 1 ELSE 0 END, \
                        COALESCE(CAST(ep.value AS NVARCHAR(MAX)), '') \
                     FROM {db}.INFORMATION_SCHEMA.COLUMNS c \
                     LEFT JOIN {db}.sys.schemas s ON s.name = c.TABLE_SCHEMA \
                     LEFT JOIN {db}.sys.objects o \
                       ON o.schema_id = s.schema_id AND o.name = c.TABLE_NAME \
                     LEFT JOIN {db}.sys.columns sc \
                       ON sc.object_id = o.object_id AND sc.name = c.COLUMN_NAME \
                     LEFT JOIN {db}.sys.extended_properties ep \
                       ON ep.class = 1 AND ep.major_id = o.object_id \
                      AND ep.minor_id = sc.column_id AND ep.name = 'MS_Description' \
                     WHERE c.TABLE_SCHEMA = 'dbo' AND c.TABLE_NAME = {} \
                     ORDER BY c.ORDINAL_POSITION",
                    sql_str(table)
                );
                let result = self.query(&sql, 10_000)?;
                Ok(result
                    .rows
                    .iter()
                    .filter_map(|row| {
                        let default = row.get(3).and_then(|v| v.clone());
                        Some(ColumnInfo {
                            name: row.get(0).and_then(|v| v.clone())?,
                            data_type: row.get(1).and_then(|v| v.clone()).unwrap_or_default(),
                            nullable: row.get(2).and_then(|v| v.as_deref()) == Some("YES"),
                            default: default.filter(|s| !s.is_empty()),
                            primary_key: row.get(4).and_then(|v| v.as_deref()) == Some("1"),
                            comment: row.get(5).and_then(|v| v.clone()).unwrap_or_default(),
                            extra: String::new(),
                            collation: String::new(),
                        })
                    })
                    .collect())
            }
            Engine::ClickHouse(_) => {
                let sql = format!(
                    "SELECT name, type, default_expression, is_in_primary_key, \
                        COALESCE(comment, '') \
                     FROM system.columns WHERE database = {} AND table = {} \
                     ORDER BY position",
                    sql_str(schema),
                    sql_str(table)
                );
                let result = self.query(&sql, 10_000)?;
                Ok(result
                    .rows
                    .iter()
                    .filter_map(|row| {
                        let raw_type = row.get(1).and_then(|v| v.clone()).unwrap_or_default();
                        let nullable = raw_type.starts_with("Nullable(");
                        let data_type = if nullable {
                            raw_type
                                .trim_start_matches("Nullable(")
                                .trim_end_matches(')')
                                .to_string()
                        } else {
                            raw_type
                        };
                        let default = row.get(2).and_then(|v| v.clone());
                        Some(ColumnInfo {
                            name: row.get(0).and_then(|v| v.clone())?,
                            data_type,
                            nullable,
                            default: default.filter(|s| !s.is_empty()),
                            primary_key: row.get(3).and_then(|v| v.as_deref()) == Some("1"),
                            comment: row.get(4).and_then(|v| v.clone()).unwrap_or_default(),
                            extra: String::new(),
                            collation: String::new(),
                        })
                    })
                    .collect())
            }
        }
    }

    /// 读取表的索引与外键。不支持的数据库返回空列表。
    fn indexes(
        &mut self,
        schema: &str,
        table: &str,
    ) -> Result<(Vec<IndexInfo>, Vec<ForeignKeyInfo>), String> {
        match self {
            Engine::Sqlite(_) => {
                let list = self.query(&format!("PRAGMA index_list({})", sql_str(table)), 10_000)?;
                let mut indexes = Vec::new();
                for row in &list.rows {
                    let Some(name) = row.get(1).and_then(|value| value.clone()) else {
                        continue;
                    };
                    let unique = row.get(2).and_then(|value| value.as_deref()) == Some("1");
                    let origin = row.get(3).and_then(|value| value.as_deref()).unwrap_or("");
                    let info =
                        self.query(&format!("PRAGMA index_info({})", sql_str(&name)), 10_000)?;
                    indexes.push(IndexInfo {
                        columns: info
                            .rows
                            .iter()
                            .filter_map(|row| row.get(2).and_then(|value| value.clone()))
                            .collect(),
                        name,
                        unique,
                        primary: origin == "pk",
                    });
                }
                let fks = self.query(
                    &format!("PRAGMA foreign_key_list({})", sql_str(table)),
                    10_000,
                )?;
                let mut foreign_keys: Vec<ForeignKeyInfo> = Vec::new();
                for row in &fks.rows {
                    let id = row.first().and_then(|value| value.clone()).unwrap_or_default();
                    let key = format!("fk_{id}");
                    let ref_table = row.get(2).and_then(|value| value.clone()).unwrap_or_default();
                    let from = row.get(3).and_then(|value| value.clone()).unwrap_or_default();
                    let to = row.get(4).and_then(|value| value.clone()).unwrap_or_default();
                    match foreign_keys.iter_mut().find(|fk| fk.name == key) {
                        Some(fk) => {
                            fk.columns.push(from);
                            fk.ref_columns.push(to);
                        }
                        None => foreign_keys.push(ForeignKeyInfo {
                            name: key,
                            columns: vec![from],
                            ref_table,
                            ref_columns: vec![to],
                        }),
                    }
                }
                Ok((indexes, foreign_keys))
            }
            Engine::Postgres(_) => {
                let sql = format!(
                    "SELECT i.relname, ix.indisunique, ix.indisprimary, \
                        (SELECT string_agg(pg_get_indexdef(ix.indexrelid, n, true), ', ' ORDER BY n) \
                           FROM generate_series(1, ix.indnkeyatts) AS n) AS columns \
                     FROM pg_class t \
                     JOIN pg_namespace ns ON ns.oid = t.relnamespace \
                     JOIN pg_index ix ON t.oid = ix.indrelid \
                     JOIN pg_class i ON i.oid = ix.indexrelid \
                     WHERE ns.nspname = {} AND t.relname = {} \
                     ORDER BY ix.indisprimary DESC, i.relname",
                    sql_str(schema),
                    sql_str(table)
                );
                let result = self.query(&sql, 10_000)?;
                let indexes = result
                    .rows
                    .iter()
                    .filter_map(|row| {
                        Some(IndexInfo {
                            name: row.first().and_then(|value| value.clone())?,
                            columns: split_list(row.get(3).and_then(|value| value.as_deref())),
                            unique: truthy(row.get(1).and_then(|value| value.as_deref())),
                            primary: truthy(row.get(2).and_then(|value| value.as_deref())),
                        })
                    })
                    .collect();
                let sql = format!(
                    "SELECT con.conname, \
                        (SELECT string_agg(a.attname, ', ' ORDER BY k.ord) \
                           FROM unnest(con.conkey) WITH ORDINALITY AS k(attnum, ord) \
                           JOIN pg_attribute a ON a.attrelid = con.conrelid AND a.attnum = k.attnum) AS columns, \
                        rt.relname, \
                        (SELECT string_agg(a.attname, ', ' ORDER BY k.ord) \
                           FROM unnest(con.confkey) WITH ORDINALITY AS k(attnum, ord) \
                           JOIN pg_attribute a ON a.attrelid = con.confrelid AND a.attnum = k.attnum) AS ref_columns \
                     FROM pg_constraint con \
                     JOIN pg_class t ON t.oid = con.conrelid \
                     JOIN pg_namespace ns ON ns.oid = t.relnamespace \
                     JOIN pg_class rt ON rt.oid = con.confrelid \
                     WHERE con.contype = 'f' AND ns.nspname = {} AND t.relname = {} \
                     ORDER BY con.conname",
                    sql_str(schema),
                    sql_str(table)
                );
                let result = self.query(&sql, 10_000)?;
                let foreign_keys = result
                    .rows
                    .iter()
                    .filter_map(|row| {
                        Some(ForeignKeyInfo {
                            name: row.first().and_then(|value| value.clone())?,
                            columns: split_list(row.get(1).and_then(|value| value.as_deref())),
                            ref_table: row.get(2).and_then(|value| value.clone()).unwrap_or_default(),
                            ref_columns: split_list(row.get(3).and_then(|value| value.as_deref())),
                        })
                    })
                    .collect();
                Ok((indexes, foreign_keys))
            }
            Engine::MySql(_) => {
                let sql = format!(
                    "SELECT index_name, non_unique, \
                        GROUP_CONCAT(column_name ORDER BY seq_in_index SEPARATOR ', ') \
                     FROM information_schema.statistics \
                     WHERE table_schema = {} AND table_name = {} \
                     GROUP BY index_name, non_unique \
                     ORDER BY index_name = 'PRIMARY' DESC, index_name",
                    sql_str(schema),
                    sql_str(table)
                );
                let result = self.query(&sql, 10_000)?;
                let indexes = result
                    .rows
                    .iter()
                    .filter_map(|row| {
                        let name = row.first().and_then(|value| value.clone())?;
                        Some(IndexInfo {
                            primary: name == "PRIMARY",
                            unique: row.get(1).and_then(|value| value.as_deref()) == Some("0"),
                            columns: split_list(row.get(2).and_then(|value| value.as_deref())),
                            name,
                        })
                    })
                    .collect();
                let sql = format!(
                    "SELECT constraint_name, \
                        GROUP_CONCAT(column_name ORDER BY ordinal_position SEPARATOR ', '), \
                        referenced_table_name, \
                        GROUP_CONCAT(referenced_column_name ORDER BY ordinal_position SEPARATOR ', ') \
                     FROM information_schema.key_column_usage \
                     WHERE table_schema = {} AND table_name = {} AND referenced_table_name IS NOT NULL \
                     GROUP BY constraint_name, referenced_table_name \
                     ORDER BY constraint_name",
                    sql_str(schema),
                    sql_str(table)
                );
                let result = self.query(&sql, 10_000)?;
                let foreign_keys = result
                    .rows
                    .iter()
                    .filter_map(|row| {
                        Some(ForeignKeyInfo {
                            name: row.first().and_then(|value| value.clone())?,
                            columns: split_list(row.get(1).and_then(|value| value.as_deref())),
                            ref_table: row.get(2).and_then(|value| value.clone()).unwrap_or_default(),
                            ref_columns: split_list(row.get(3).and_then(|value| value.as_deref())),
                        })
                    })
                    .collect();
                Ok((indexes, foreign_keys))
            }
            Engine::DuckDb(_) => {
                let sql = format!(
                    "SELECT index_name, is_unique, is_primary, CAST(expressions AS VARCHAR) \
                     FROM duckdb_indexes() WHERE schema_name = {} AND table_name = {} \
                     ORDER BY index_name",
                    sql_str(schema),
                    sql_str(table)
                );
                let result = self.query(&sql, 10_000)?;
                let indexes = result
                    .rows
                    .iter()
                    .filter_map(|row| {
                        Some(IndexInfo {
                            name: row.first().and_then(|value| value.clone())?,
                            columns: cells_to_columns(row.get(3).and_then(|value| value.as_deref())),
                            unique: truthy(row.get(1).and_then(|value| value.as_deref())),
                            primary: truthy(row.get(2).and_then(|value| value.as_deref())),
                        })
                    })
                    .collect();
                Ok((indexes, Vec::new()))
            }
            Engine::SqlServer(_) => {
                let db = quote_ident(DbKind::SqlServer, schema);
                let sql = format!(
                    "SELECT i.name, i.is_unique, i.is_primary_key, \
                        STUFF((SELECT ', ' + c.name FROM {db}.sys.index_columns ic \
                               JOIN {db}.sys.columns c ON c.object_id = ic.object_id AND c.column_id = ic.column_id \
                               WHERE ic.object_id = i.object_id AND ic.index_id = i.index_id \
                                 AND ic.is_included_column = 0 \
                               ORDER BY ic.key_ordinal FOR XML PATH('')), 1, 2, '') \
                     FROM {db}.sys.indexes i \
                     JOIN {db}.sys.tables t ON t.object_id = i.object_id \
                     JOIN {db}.sys.schemas s ON s.schema_id = t.schema_id \
                     WHERE s.name = 'dbo' AND t.name = {} AND i.name IS NOT NULL \
                     ORDER BY i.is_primary_key DESC, i.name",
                    sql_str(table)
                );
                let result = self.query(&sql, 10_000)?;
                let indexes = result
                    .rows
                    .iter()
                    .filter_map(|row| {
                        Some(IndexInfo {
                            name: row.first().and_then(|value| value.clone())?,
                            columns: split_list(row.get(3).and_then(|value| value.as_deref())),
                            unique: truthy(row.get(1).and_then(|value| value.as_deref())),
                            primary: truthy(row.get(2).and_then(|value| value.as_deref())),
                        })
                    })
                    .collect();
                let sql = format!(
                    "SELECT fk.name, \
                        STUFF((SELECT ', ' + c.name FROM {db}.sys.foreign_key_columns fkc \
                               JOIN {db}.sys.columns c ON c.object_id = fkc.parent_object_id \
                                 AND c.column_id = fkc.parent_column_id \
                               WHERE fkc.constraint_object_id = fk.object_id \
                               ORDER BY fkc.constraint_column_id FOR XML PATH('')), 1, 2, ''), \
                        OBJECT_NAME(fk.referenced_object_id), \
                        STUFF((SELECT ', ' + c.name FROM {db}.sys.foreign_key_columns fkc \
                               JOIN {db}.sys.columns c ON c.object_id = fkc.referenced_object_id \
                                 AND c.column_id = fkc.referenced_column_id \
                               WHERE fkc.constraint_object_id = fk.object_id \
                               ORDER BY fkc.constraint_column_id FOR XML PATH('')), 1, 2, '') \
                     FROM {db}.sys.foreign_keys fk \
                     JOIN {db}.sys.tables t ON t.object_id = fk.parent_object_id \
                     WHERE t.name = {} ORDER BY fk.name",
                    sql_str(table)
                );
                let result = self.query(&sql, 10_000)?;
                let foreign_keys = result
                    .rows
                    .iter()
                    .filter_map(|row| {
                        Some(ForeignKeyInfo {
                            name: row.first().and_then(|value| value.clone())?,
                            columns: split_list(row.get(1).and_then(|value| value.as_deref())),
                            ref_table: row.get(2).and_then(|value| value.clone()).unwrap_or_default(),
                            ref_columns: split_list(row.get(3).and_then(|value| value.as_deref())),
                        })
                    })
                    .collect();
                Ok((indexes, foreign_keys))
            }
            Engine::ClickHouse(_) => {
                let sql = format!(
                    "SELECT name, expr FROM system.data_skipping_indices \
                     WHERE database = {} AND table = {} ORDER BY name",
                    sql_str(schema),
                    sql_str(table)
                );
                let result = self.query(&sql, 10_000)?;
                let indexes = result
                    .rows
                    .iter()
                    .filter_map(|row| {
                        Some(IndexInfo {
                            name: row.first().and_then(|value| value.clone())?,
                            columns: vec![
                                row.get(1)
                                    .and_then(|value| value.clone())
                                    .unwrap_or_default(),
                            ],
                            unique: false,
                            primary: false,
                        })
                    })
                    .collect();
                Ok((indexes, Vec::new()))
            }
        }
    }

    fn query(&mut self, sql: &str, max_rows: usize) -> Result<QueryResult, String> {
        let max_rows = max_rows.max(1);
        let logging = crate::logging::enabled();
        if logging {
            // 先记一条「开始」，语句卡住时日志里就只剩这一条，便于判断是服务端没响应。
            crate::logging::log(format!("SQL 开始：{}", crate::logging::brief(sql)));
        }
        let started = Instant::now();
        let result = match self {
            Engine::Sqlite(conn) => sqlite_query(conn, sql, max_rows),
            Engine::DuckDb(conn) => duckdb_query(conn, sql, max_rows),
            Engine::Postgres(client) => postgres_query(client, sql, max_rows),
            Engine::MySql(conn) => mysql_query(conn, sql, max_rows),
            Engine::SqlServer(engine) => engine.query(sql, max_rows),
            Engine::ClickHouse(engine) => engine.query(sql, max_rows),
        };
        if logging {
            let elapsed = started.elapsed().as_millis();
            match &result {
                Ok(output) => crate::logging::log(format!(
                    "SQL 完成 {elapsed} ms，{} 行",
                    output.rows.len()
                )),
                Err(message) => {
                    crate::logging::log(format!("SQL 失败 {elapsed} ms：{message}"));
                }
            }
        }
        result
    }

    /// 开始、提交或回滚事务。后续请求走同一条连接，天然在事务内执行。
    fn transaction(&mut self, action: TxAction) -> Result<(), String> {
        let sql = match self.driver() {
            DbDriver::ClickHouse => {
                return Err(String::from(
                    "ClickHouse 通过 HTTP 接口访问，每条语句独立执行，不支持事务",
                ));
            }
            DbDriver::MySql => match action {
                TxAction::Begin => "START TRANSACTION",
                TxAction::Commit => "COMMIT",
                TxAction::Rollback => "ROLLBACK",
            },
            DbDriver::SqlServer => match action {
                TxAction::Begin => "BEGIN TRANSACTION",
                TxAction::Commit => "COMMIT TRANSACTION",
                TxAction::Rollback => "ROLLBACK TRANSACTION",
            },
            _ => match action {
                TxAction::Begin => "BEGIN",
                TxAction::Commit => "COMMIT",
                TxAction::Rollback => "ROLLBACK",
            },
        };
        self.query(sql, 1).map(|_| ())
    }

    /// 视图的 SELECT 定义。各方言保存的形式不同，这里统一抽出 SELECT 部分。
    fn view_sql(&mut self, schema: &str, view: &str) -> Result<String, String> {
        let definition = match self.driver() {
            DbDriver::Sqlite => {
                let result = self.query(
                    &format!(
                        "SELECT sql FROM sqlite_master WHERE type = 'view' AND name = {}",
                        sql_str(view)
                    ),
                    1,
                )?;
                cell_text(&result)
            }
            DbDriver::Postgres => {
                let object = object_name(DbKind::Postgres, schema, view);
                let result = self.query(
                    &format!(
                        "SELECT pg_get_viewdef(to_regclass({})::oid, true)",
                        sql_str(&object)
                    ),
                    1,
                )?;
                cell_text(&result)
            }
            DbDriver::MySql => {
                let result = self.query(
                    &format!(
                        "SELECT view_definition FROM information_schema.views \
                         WHERE table_schema = {} AND table_name = {}",
                        sql_str(schema),
                        sql_str(view)
                    ),
                    1,
                )?;
                cell_text(&result)
            }
            DbDriver::DuckDb => {
                let result = self.query(
                    &format!(
                        "SELECT sql FROM duckdb_views() WHERE schema_name = {} AND view_name = {}",
                        sql_str(schema),
                        sql_str(view)
                    ),
                    1,
                )?;
                cell_text(&result)
            }
            DbDriver::SqlServer => {
                let object = object_name(DbKind::SqlServer, schema, view);
                let result = self.query(
                    &format!(
                        "SELECT definition FROM sys.sql_modules \
                         WHERE object_id = OBJECT_ID({})",
                        sql_str(&object)
                    ),
                    1,
                )?;
                cell_text(&result)
            }
            DbDriver::ClickHouse => {
                let result = self.query(
                    &format!(
                        "SHOW CREATE TABLE {}",
                        object_name(DbKind::ClickHouse, schema, view)
                    ),
                    1,
                )?;
                cell_text(&result)
            }
        };
        if definition.trim().is_empty() {
            return Err(String::from("没有读到视图定义，可能已被删除"));
        }
        Ok(view_select(&definition))
    }

    /// 整个架构的结构脚本：先表后视图，每段附一行注释。
    fn schema_script(&mut self, schema: &str) -> Result<String, String> {
        let tables = self.tables(schema)?;
        let mut parts = vec![format!(
            "-- RustDB Studio 结构导出\n-- 架构：{schema}\n-- 对象：{} 个\n",
            tables.len()
        )];
        for want_view in [false, true] {
            for entry in tables.iter().filter(|entry| entry.is_view == want_view) {
                let ddl = self.ddl(schema, &entry.name, entry.is_view)?;
                let ddl = ddl.trim().trim_end_matches(';');
                if ddl.is_empty() {
                    continue;
                }
                let label = if want_view { "视图" } else { "表" };
                parts.push(format!("-- {label} {}\n{ddl};\n", entry.name));
            }
        }
        Ok(parts.join("\n"))
    }
}

// ---------------------------------------------------------------- SQL Server

impl SqlServerEngine {
    fn connect(cfg: &ConnectionConfig) -> Result<SqlServerEngine, String> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let mut config = tiberius::Config::new();
        config.host(&cfg.host);
        config.port(cfg.port);
        if !cfg.database.is_empty() {
            config.database(&cfg.database);
        }
        config.authentication(tiberius::AuthMethod::sql_server(
            &cfg.user,
            &cfg.password,
        ));
        config.encryption(match cfg.ssl_mode {
            SslMode::Default | SslMode::Require => tiberius::EncryptionLevel::Required,
            SslMode::Disable => tiberius::EncryptionLevel::NotSupported,
            SslMode::Prefer => tiberius::EncryptionLevel::On,
        });
        // SQL Server 常用自签名证书，这里只保证链路加密，不做证书校验。
        config.trust_cert();
        let addr = format!("{}:{}", cfg.host, cfg.port);
        let timeout = cfg.connect_timeout_secs;
        let client = runtime.block_on(async move {
            use tokio_util::compat::TokioAsyncWriteCompatExt;
            let attempt = tokio::net::TcpStream::connect(&addr);
            let tcp = if timeout > 0 {
                tokio::time::timeout(Duration::from_secs(timeout as u64), attempt)
                    .await
                    .map_err(|_| format!("连接超时（{timeout} 秒）"))?
                    .map_err(|e| e.to_string())?
            } else {
                attempt.await.map_err(|e| e.to_string())?
            };
            tcp.set_nodelay(true).map_err(|e| e.to_string())?;
            tiberius::Client::connect(config, tcp.compat_write())
                .await
                .map_err(|e| e.to_string())
        })?;
        Ok(SqlServerEngine { client, runtime })
    }

    fn query(&mut self, sql: &str, max_rows: usize) -> Result<QueryResult, String> {
        if is_sqlserver_mutation(sql) {
            let sql = sql.to_string();
            let client = &mut self.client;
            let affected = self
                .runtime
                .block_on(async move {
                    client
                        .execute(sql, &[])
                        .await
                        .map(|result| result.total())
                        .map_err(|e| e.to_string())
                })?
                .max(0) as u64;
            return Ok(QueryResult {
                affected_rows: Some(affected),
                ..QueryResult::default()
            });
        }
        let sql = sql.to_string();
        let client = &mut self.client;
        let results = self
            .runtime
            .block_on(async move {
                client
                    .simple_query(sql)
                    .await
                    .map_err(|e| e.to_string())?
                    .into_results()
                    .await
                    .map_err(|e| e.to_string())
            })?;
        let mut result = QueryResult::default();
        for rows in results {
            if result.columns.is_empty() {
                if let Some(row) = rows.first() {
                    result.columns = row
                        .columns()
                        .iter()
                        .map(|column| ResultColumn {
                            name: column.name().to_string(),
                        })
                        .collect();
                }
            } else if !rows.is_empty() {
                result.notice = Some(String::from("仅显示第一条语句的结果集"));
                break;
            }
            for row in rows {
                if result.rows.len() >= max_rows {
                    result.truncated = true;
                    break;
                }
                result
                    .rows
                    .push(row.into_iter().map(|data| sqlserver_value(&data)).collect());
            }
        }
        Ok(result)
    }
}

fn sqlserver_value(data: &tiberius::ColumnData<'_>) -> Option<String> {
    use tiberius::ColumnData;
    match data {
        ColumnData::U8(v) => v.map(|v| v.to_string()),
        ColumnData::I16(v) => v.map(|v| v.to_string()),
        ColumnData::I32(v) => v.map(|v| v.to_string()),
        ColumnData::I64(v) => v.map(|v| v.to_string()),
        ColumnData::F32(v) => v.map(|v| v.to_string()),
        ColumnData::F64(v) => v.map(|v| v.to_string()),
        ColumnData::Bit(v) => v.map(|v| v.to_string()),
        ColumnData::String(v) => v.as_ref().map(|v| v.to_string()),
        ColumnData::Guid(v) => v.map(|v| v.to_string()),
        ColumnData::Binary(v) => v.as_ref().map(|v| format!("<BLOB {} bytes>", v.len())),
        ColumnData::Numeric(v) => v.map(|v| v.to_string()),
        ColumnData::Xml(v) => v.as_ref().map(|v| format!("{:?}", v)),
        ColumnData::DateTime(v) => v.map(|v| {
            format!(
                "{} {}",
                date_from_days_1970(v.days() as i64 - 25567),
                clock_text((v.seconds_fragments() as u64 * 1_000_000_000 + 150) / 300, 9)
            )
        }),
        ColumnData::SmallDateTime(v) => v.map(|v| {
            format!(
                "{} {}",
                date_from_days_1970(v.days() as i64 - 25567),
                clock_text(v.seconds_fragments() as u64 * 60, 0)
            )
        }),
        ColumnData::Time(v) => v.map(|v| clock_text(v.increments(), v.scale())),
        ColumnData::Date(v) => v.map(|v| date_from_days_1970(v.days() as i64 - 719_162)),
        ColumnData::DateTime2(v) => v.map(|v| {
            format!(
                "{} {}",
                date_from_days_1970(v.date().days() as i64 - 719_162),
                clock_text(v.time().increments(), v.time().scale())
            )
        }),
        ColumnData::DateTimeOffset(v) => v.map(|v| {
            let minutes = v.offset();
            format!(
                "{} {}{:+03}:{:02}",
                date_from_days_1970(v.datetime2().date().days() as i64 - 719_162),
                clock_text(v.datetime2().time().increments(), v.datetime2().time().scale()),
                minutes / 60,
                (minutes % 60).abs()
            )
        }),
    }
}

/// 只有增删改和 DDL 需要受影响行数，其余走结果集查询。
fn is_sqlserver_mutation(sql: &str) -> bool {
    let keyword = first_keyword(sql);
    matches!(
        keyword.as_str(),
        "INSERT" | "UPDATE" | "DELETE" | "MERGE" | "CREATE" | "ALTER" | "DROP" | "TRUNCATE"
    )
}

fn first_keyword(sql: &str) -> String {
    let mut rest = sql.trim_start();
    while rest.starts_with("--") {
        rest = rest.split_once('\n').map(|(_, tail)| tail.trim_start()).unwrap_or("");
    }
    rest.split(|c: char| c.is_whitespace() || c == '(' || c == ';')
        .find(|word| !word.is_empty())
        .unwrap_or("")
        .to_ascii_uppercase()
}

// ---------------------------------------------------------------- ClickHouse

impl ClickHouseEngine {
    fn connect(cfg: &ConnectionConfig) -> Result<ClickHouseEngine, String> {
        let scheme = if matches!(cfg.ssl_mode, SslMode::Prefer | SslMode::Require) {
            "https"
        } else {
            "http"
        };
        let connect_timeout = if cfg.connect_timeout_secs == 0 {
            10
        } else {
            cfg.connect_timeout_secs
        };
        let engine = ClickHouseEngine {
            url: format!("{scheme}://{}:{}/", cfg.host, cfg.port),
            user: cfg.user.clone(),
            password: cfg.password.clone(),
            database: cfg.database.clone(),
            readonly: cfg.read_only,
            agent: ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(connect_timeout as u64))
                .timeout_read(Duration::from_secs(120))
                .build(),
        };
        let mut engine = engine;
        engine.query("SELECT 1", 1)?;
        Ok(engine)
    }

    fn query(&mut self, sql: &str, max_rows: usize) -> Result<QueryResult, String> {
        let mut request = self
            .agent
            .post(&self.url)
            .set("Content-Type", "text/plain; charset=utf-8")
            .query("default_format", "JSONCompact");
        if !self.user.is_empty() {
            request = request.set("X-ClickHouse-User", &self.user);
        }
        if !self.password.is_empty() {
            request = request.set("X-ClickHouse-Key", &self.password);
        }
        if !self.database.is_empty() {
            request = request.query("database", &self.database);
        }
        if self.readonly {
            request = request.query("readonly", "1");
        }
        let body = match request.send_string(sql) {
            Ok(response) => response.into_string().map_err(|e| e.to_string())?,
            Err(ureq::Error::Status(_, response)) => {
                let text = response.into_string().unwrap_or_default();
                return Err(clickhouse_error(&text));
            }
            Err(error) => return Err(error.to_string()),
        };
        let body = body.trim();
        if body.is_empty() {
            return Ok(QueryResult::default());
        }
        let value: serde_json::Value =
            serde_json::from_str(body).map_err(|_| shorten_text(body, 400))?;
        let mut result = QueryResult::default();
        if let Some(meta) = value.get("meta").and_then(|meta| meta.as_array()) {
            result.columns = meta
                .iter()
                .map(|column| ResultColumn {
                    name: column
                        .get("name")
                        .and_then(|name| name.as_str())
                        .unwrap_or("")
                        .to_string(),
                })
                .collect();
        }
        if let Some(rows) = value.get("data").and_then(|rows| rows.as_array()) {
            for row in rows {
                if result.rows.len() >= max_rows {
                    result.truncated = true;
                    break;
                }
                let cells = row
                    .as_array()
                    .map(|cells| cells.iter().map(json_cell).collect())
                    .unwrap_or_default();
                result.rows.push(cells);
            }
        }
        if let Some(statistics) = value.get("statistics") {
            if result.columns.is_empty() {
                let written = statistics
                    .get("written_rows")
                    .and_then(|rows| rows.as_str())
                    .and_then(|rows| rows.parse::<u64>().ok());
                let read = statistics
                    .get("rows_read")
                    .and_then(|rows| rows.as_str())
                    .and_then(|rows| rows.parse::<u64>().ok());
                result.affected_rows = written.or(read);
            }
        }
        Ok(result)
    }
}

fn clickhouse_error(body: &str) -> String {
    let text = body.trim();
    if let Some(index) = text.find("DB::Exception: ") {
        let rest = &text[index + "DB::Exception: ".len()..];
        return shorten_text(rest.lines().next().unwrap_or(rest), 400);
    }
    shorten_text(text, 400)
}

fn json_cell(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::Null => None,
        serde_json::Value::String(text) => Some(text.clone()),
        serde_json::Value::Bool(flag) => Some(flag.to_string()),
        other => Some(other.to_string()),
    }
}

// ---------------------------------------------------------------- DuckDB

fn duckdb_query(
    conn: &mut duckdb::Connection,
    sql: &str,
    max_rows: usize,
) -> Result<QueryResult, String> {
    let mut statement = conn.prepare(sql).map_err(|e| e.to_string())?;
    // 非查询语句只执行一次，直接从受影响行数返回，避免重复执行。
    let keyword = first_keyword(sql);
    let is_query = matches!(
        keyword.as_str(),
        "SELECT" | "WITH" | "SHOW" | "DESCRIBE" | "DESC" | "EXPLAIN" | "PRAGMA" | "SUMMARIZE"
            | "FROM" | "VALUES" | "TABLE" | "CALL"
    );
    if !is_query {
        let affected = statement.execute([]).map_err(|e| e.to_string())?;
        return Ok(QueryResult {
            affected_rows: Some(affected as u64),
            ..QueryResult::default()
        });
    }
    // 先执行一次拿到结果集的列信息。
    statement.execute([]).map_err(|e| e.to_string())?;
    let schema = statement.schema();
    let fields = schema.fields();
    if fields.is_empty() {
        return Ok(QueryResult::default());
    }
    let mut result = QueryResult {
        columns: fields
            .iter()
            .map(|field| ResultColumn {
                name: field.name().clone(),
            })
            .collect(),
        ..QueryResult::default()
    };
    let mut rows = statement.query([]).map_err(|e| e.to_string())?;
    loop {
        let Some(row) = rows.next().map_err(|e| e.to_string())? else {
            break;
        };
        if result.rows.len() >= max_rows {
            result.truncated = true;
            break;
        }
        let mut values = Vec::with_capacity(fields.len());
        for index in 0..fields.len() {
            let value = row.get_ref(index).map_err(|e| e.to_string())?;
            values.push(duckdb_value(value));
        }
        result.rows.push(values);
    }
    Ok(result)
}

fn duckdb_value(value: duckdb::types::ValueRef<'_>) -> Option<String> {
    use duckdb::types::{TimeUnit, ValueRef};
    Some(match value {
        ValueRef::Null => return None,
        ValueRef::Boolean(flag) => flag.to_string(),
        ValueRef::TinyInt(v) => v.to_string(),
        ValueRef::SmallInt(v) => v.to_string(),
        ValueRef::Int(v) => v.to_string(),
        ValueRef::BigInt(v) => v.to_string(),
        ValueRef::HugeInt(v) => v.to_string(),
        ValueRef::UHugeInt(v) => v.to_string(),
        ValueRef::UTinyInt(v) => v.to_string(),
        ValueRef::USmallInt(v) => v.to_string(),
        ValueRef::UInt(v) => v.to_string(),
        ValueRef::UBigInt(v) => v.to_string(),
        ValueRef::Float(v) => v.to_string(),
        ValueRef::Double(v) => v.to_string(),
        ValueRef::Decimal(v) => v.to_string(),
        ValueRef::Timestamp(unit, v) => {
            let micros = match unit {
                TimeUnit::Second => v.saturating_mul(1_000_000),
                TimeUnit::Millisecond => v.saturating_mul(1_000),
                TimeUnit::Microsecond => v,
                TimeUnit::Nanosecond => v / 1_000,
            };
            datetime_from_micros(micros)
        }
        ValueRef::Date32(days) => date_from_days_1970(days as i64),
        ValueRef::Time64(unit, v) => {
            let micros = match unit {
                TimeUnit::Second => v.saturating_mul(1_000_000),
                TimeUnit::Millisecond => v.saturating_mul(1_000),
                TimeUnit::Microsecond => v,
                TimeUnit::Nanosecond => v / 1_000,
            };
            clock_text(micros as u64, 6)
        }
        ValueRef::Interval {
            months,
            days,
            nanos,
        } => format!("{months} months {days} days {nanos} ns"),
        ValueRef::Text(text) => String::from_utf8_lossy(text).into_owned(),
        ValueRef::Blob(blob) => format!("<BLOB {} bytes>", blob.len()),
        ValueRef::Geometry(blob) => format!("<GEOMETRY {} bytes>", blob.len()),
        ValueRef::List(..) => String::from("<LIST>"),
        ValueRef::Enum(..) => String::from("<ENUM>"),
        ValueRef::Struct(..) => String::from("<STRUCT>"),
        ValueRef::Array(..) => String::from("<ARRAY>"),
        ValueRef::Map(..) => String::from("<MAP>"),
        ValueRef::Union(..) => String::from("<UNION>"),
        _ => String::from("<UNSUPPORTED>"),
    })
}

// ---------------------------------------------------------------- 通用工具

/// 由列信息拼一份 CREATE TABLE，PostgreSQL / SQL Server 共用。
pub fn compose_ddl(
    kind: DbKind,
    schema: &str,
    table: &str,
    columns: &[ColumnInfo],
) -> String {
    let mut parts = Vec::new();
    for column in columns {
        let mut part = format!(
            "{} {}",
            quote_ident(kind, &column.name),
            column.data_type
        );
        if !column.nullable {
            part.push_str(" NOT NULL");
        }
        if let Some(default) = &column.default {
            part.push_str(&format!(" DEFAULT {default}"));
        }
        parts.push(part);
    }
    let keys: Vec<String> = columns
        .iter()
        .filter(|column| column.primary_key)
        .map(|column| quote_ident(kind, &column.name))
        .collect();
    if !keys.is_empty() {
        parts.push(format!("PRIMARY KEY ({})", keys.join(", ")));
    }
    format!(
        "CREATE TABLE {}.{} (\n    {}\n)",
        quote_ident(kind, schema),
        quote_ident(kind, table),
        parts.join(",\n    ")
    )
}

fn shorten_text(text: &str, max: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(max).collect();
    out.push('…');
    out
}

/// 1970-01-01 起的天数转成 `YYYY-MM-DD`。
fn date_from_days_1970(days: i64) -> String {
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// 细微秒数转成 `HH:MM:SS[.ffff]`。
fn clock_text(micros: u64, scale: u8) -> String {
    let seconds = micros / 1_000_000;
    let fraction = micros % 1_000_000;
    let text = format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        (seconds % 3600) / 60,
        seconds % 60
    );
    if scale == 0 || fraction == 0 {
        return text;
    }
    let digits = fraction.to_string();
    let padded = format!("{digits:0>6}");
    let keep = (scale as usize).min(6);
    format!("{text}.{}", &padded[..keep])
}

fn datetime_from_micros(micros: i64) -> String {
    let days = micros.div_euclid(86_400_000_000);
    let rest = micros.rem_euclid(86_400_000_000) as u64;
    format!("{} {}", date_from_days_1970(days), clock_text(rest, 6))
}

/// 把 1970-01-01 起的天数换成公历年月日。
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// 生成 MySQL 的连接参数，`ssl` 为真时要求 TLS。
fn mysql_conn(cfg: &ConnectionConfig, ssl: bool) -> Result<mysql::Conn, mysql::Error> {
    let mut opts = mysql::OptsBuilder::new()
        .user(Some(cfg.user.clone()))
        .pass(Some(cfg.password.clone()))
        .prefer_socket(false);
    if cfg.socket.trim().is_empty() {
        opts = opts
            .ip_or_hostname(Some(cfg.host.clone()))
            .tcp_port(cfg.port);
    } else {
        opts = opts
            .socket(Some(cfg.socket.trim().to_string()))
            .prefer_socket(true);
    }
    if cfg.connect_timeout_secs > 0 {
        opts = opts.tcp_connect_timeout(Some(Duration::from_secs(
            cfg.connect_timeout_secs as u64,
        )));
    }
    if !cfg.database.is_empty() {
        opts = opts.db_name(Some(cfg.database.clone()));
    }
    if ssl {
        opts = opts.ssl_opts(mysql::SslOpts::default());
    }
    mysql::Conn::new(opts)
}

/// PostgreSQL 的 TLS 连接器，信任系统根证书。
#[allow(deprecated)]
fn pg_tls_connector() -> Result<tokio_postgres_rustls::MakeRustlsConnect, String> {
    let native = rustls_native_certs::load_native_certs();
    let mut roots = rustls::RootCertStore::empty();
    for cert in native.certs {
        let _ = roots.add(cert);
    }
    if roots.is_empty() {
        let reason = native
            .errors
            .first()
            .map(ToString::to_string)
            .unwrap_or_else(|| String::from("未找到系统根证书"));
        return Err(format!("无法启用 SSL：{reason}"));
    }
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|error| error.to_string())?
    .with_root_certificates(roots)
    .with_no_client_auth();
    Ok(tokio_postgres_rustls::MakeRustlsConnect::new(config))
}

fn sqlite_query(
    conn: &mut rusqlite::Connection,
    sql: &str,
    max_rows: usize,
) -> Result<QueryResult, String> {
    use rusqlite::types::ValueRef;

    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let count = stmt.column_count();
    if count == 0 {
        let affected = stmt.execute([]).map_err(|e| e.to_string())?;
        return Ok(QueryResult {
            affected_rows: Some(affected as u64),
            ..QueryResult::default()
        });
    }
    let columns: Vec<ResultColumn> = stmt
        .column_names()
        .into_iter()
        .map(|name| ResultColumn {
            name: name.to_string(),
        })
        .collect();
    let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let mut truncated = false;
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        if out.len() >= max_rows {
            truncated = true;
            break;
        }
        let mut values = Vec::with_capacity(count);
        for i in 0..count {
            let value = row.get_ref(i).map_err(|e| e.to_string())?;
            values.push(match value {
                ValueRef::Null => None,
                ValueRef::Integer(v) => Some(v.to_string()),
                ValueRef::Real(v) => Some(v.to_string()),
                ValueRef::Text(v) => Some(String::from_utf8_lossy(v).into_owned()),
                ValueRef::Blob(v) => Some(format!("<BLOB {} bytes>", v.len())),
            });
        }
        out.push(values);
    }
    Ok(QueryResult {
        columns,
        rows: out,
        affected_rows: None,
        elapsed_ms: 0,
        truncated,
        notice: None,
    })
}

fn postgres_query(
    client: &mut postgres::Client,
    sql: &str,
    max_rows: usize,
) -> Result<QueryResult, String> {
    let messages = client.simple_query(sql).map_err(|e| e.to_string())?;
    let mut result = QueryResult::default();
    let mut started = false;
    let mut accept = true;
    let mut commands = 0u64;
    for message in messages {
        match message {
            postgres::SimpleQueryMessage::RowDescription(columns) => {
                if !started {
                    started = true;
                    accept = true;
                    result.columns = columns
                        .iter()
                        .map(|c| ResultColumn {
                            name: c.name().to_string(),
                        })
                        .collect();
                } else {
                    accept = false;
                    result.notice = Some(String::from("仅显示第一条语句的结果集"));
                }
            }
            postgres::SimpleQueryMessage::Row(row) => {
                if !started {
                    started = true;
                    result.columns = row
                        .columns()
                        .iter()
                        .map(|c| ResultColumn {
                            name: c.name().to_string(),
                        })
                        .collect();
                }
                if accept {
                    if result.rows.len() >= max_rows {
                        result.truncated = true;
                    } else {
                        let values = (0..row.len())
                            .map(|i| row.get(i).map(str::to_string))
                            .collect();
                        result.rows.push(values);
                    }
                }
            }
            postgres::SimpleQueryMessage::CommandComplete(n) => {
                commands += n;
                if started {
                    accept = false;
                }
            }
            _ => {}
        }
    }
    if result.columns.is_empty() {
        result.affected_rows = Some(commands);
    }
    Ok(result)
}

fn mysql_query(conn: &mut mysql::Conn, sql: &str, max_rows: usize) -> Result<QueryResult, String> {
    use mysql::prelude::Queryable;
    let mut query = conn.query_iter(sql).map_err(|e| e.to_string())?;
    let columns: Vec<ResultColumn> = {
        let set = query.columns();
        set.as_ref()
            .iter()
            .map(|c| ResultColumn {
                name: c.name_str().into_owned(),
            })
            .collect()
    };
    let mut rows = Vec::new();
    let mut truncated = false;
    for row in query.by_ref() {
        let row = row.map_err(|e| e.to_string())?;
        if rows.len() >= max_rows {
            truncated = true;
            continue;
        }
        rows.push(row.unwrap().into_iter().map(mysql_value).collect());
    }
    let affected = query.affected_rows();
    let affected_rows = columns.is_empty().then_some(affected);
    Ok(QueryResult {
        columns,
        rows,
        affected_rows,
        elapsed_ms: 0,
        truncated,
        notice: None,
    })
}

fn mysql_value(value: mysql::Value) -> Option<String> {
    use mysql::Value;
    match value {
        Value::NULL => None,
        Value::Bytes(bytes) => Some(String::from_utf8_lossy(&bytes).into_owned()),
        Value::Int(v) => Some(v.to_string()),
        Value::UInt(v) => Some(v.to_string()),
        Value::Float(v) => Some(v.to_string()),
        Value::Double(v) => Some(v.to_string()),
        Value::Date(year, month, day, hour, minute, second, micros) => Some(format!(
            "{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}.{micros:06}"
        )),
        Value::Time(neg, days, hours, minutes, seconds, micros) => Some(format!(
            "{}{days:03} {hours:02}:{minutes:02}:{seconds:02}.{micros:06}",
            if neg { "-" } else { "" }
        )),
    }
}

fn collect_column(result: &QueryResult, index: usize) -> Vec<String> {
    result
        .rows
        .iter()
        .filter_map(|row| row.get(index).and_then(|v| v.clone()))
        .collect()
}

/// 结果集第一行第一列的文本。
fn cell_text(result: &QueryResult) -> String {
    result
        .rows
        .first()
        .and_then(|row| row.first())
        .and_then(|cell| cell.clone())
        .unwrap_or_default()
}

/// 从 `CREATE VIEW ... AS SELECT` 里取出 SELECT 部分。
fn view_select(definition: &str) -> String {
    let text = definition.trim().trim_end_matches(';').trim();
    let upper = text.to_ascii_uppercase();
    if upper.starts_with("CREATE")
        && let Some(index) = upper.find(" AS ")
    {
        return text[index + 4..].trim().to_string();
    }
    text.to_string()
}

/// 事务操作成功后的提示。
fn transaction_message(action: TxAction) -> &'static str {
    match action {
        TxAction::Begin => "事务已开始，之后的修改需要提交才会生效",
        TxAction::Commit => "事务已提交",
        TxAction::Rollback => "事务已回滚",
    }
}

/// 数据库返回的布尔文本。不同驱动的写法不完全一致。
fn truthy(value: Option<&str>) -> bool {
    matches!(
        value,
        Some("1") | Some("t") | Some("true") | Some("TRUE") | Some("True")
    )
}

/// 逗号分隔的列名列表。
fn split_list(value: Option<&str>) -> Vec<String> {
    let Some(text) = value else {
        return Vec::new();
    };
    text.trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(|item| item.trim().trim_matches('"').trim_matches('`').to_string())
        .filter(|item| !item.is_empty())
        .collect()
}

/// DuckDB 的表达式列表文本，形如 `[col_a, col_b]`。
fn cells_to_columns(value: Option<&str>) -> Vec<String> {
    split_list(value)
}

/// SQL 字符串字面量。
pub fn sql_str(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// 按数据库类型引用标识符。
pub fn quote_ident(kind: DbKind, name: &str) -> String {
    match kind.driver() {
        DbDriver::MySql | DbDriver::ClickHouse => format!("`{}`", name.replace('`', "``")),
        DbDriver::SqlServer => format!("[{}]", name.replace(']', "]]")),
        _ => format!("\"{}\"", name.replace('"', "\"\"")),
    }
}

/// 表数据的查询语句。
pub fn table_select_sql(
    kind: DbKind,
    schema: &str,
    table: &str,
    limit: usize,
    offset: usize,
    sort: Option<(String, bool)>,
    filter: Option<&str>,
) -> String {
    let object = object_name(kind, schema, table);
    let mut sql = format!("SELECT * FROM {object}");
    if let Some(filter) = filter.map(str::trim).filter(|text| !text.is_empty()) {
        sql.push_str(&format!(" WHERE {filter}"));
    }
    if kind.driver() == DbDriver::SqlServer {
        // SQL Server 没有 LIMIT，分页要用 ORDER BY + OFFSET/FETCH。
        match sort {
            Some((column, ascending)) => sql.push_str(&format!(
                " ORDER BY {} {}",
                quote_ident(kind, &column),
                if ascending { "ASC" } else { "DESC" }
            )),
            None => sql.push_str(" ORDER BY (SELECT NULL)"),
        }
        sql.push_str(&format!(" OFFSET {offset} ROWS FETCH NEXT {limit} ROWS ONLY"));
        return sql;
    }
    if let Some((column, ascending)) = sort {
        sql.push_str(&format!(
            " ORDER BY {} {}",
            quote_ident(kind, &column),
            if ascending { "ASC" } else { "DESC" }
        ));
    }
    sql.push_str(&format!(" LIMIT {limit} OFFSET {offset}"));
    sql
}

/// 表数据的行数统计语句。
pub fn table_count_sql(kind: DbKind, schema: &str, table: &str, filter: Option<&str>) -> String {
    let object = object_name(kind, schema, table);
    let mut sql = format!("SELECT COUNT(*) FROM {object}");
    if let Some(filter) = filter.map(str::trim).filter(|text| !text.is_empty()) {
        sql.push_str(&format!(" WHERE {filter}"));
    }
    sql
}

/// 带模式限定的对象名，SQLite 的 `main` 会省略。
pub fn object_name(kind: DbKind, schema: &str, table: &str) -> String {
    if kind.driver() == DbDriver::SqlServer {
        // SQL Server 的对象名是 数据库.架构.表。
        if schema.is_empty() {
            return quote_ident(kind, table);
        }
        return format!(
            "{}.dbo.{}",
            quote_ident(kind, schema),
            quote_ident(kind, table)
        );
    }
    let mut object = String::new();
    if !schema.is_empty() && !(kind.is_file() && schema == "main") {
        object.push_str(&quote_ident(kind, schema));
        object.push('.');
    }
    object.push_str(&quote_ident(kind, table));
    object
}

/// 生成一条 INSERT 语句，跨连接复制时用。
pub fn insert_row_sql(
    kind: DbKind,
    schema: &str,
    table: &str,
    columns: &[String],
    types: &[String],
    row: &[Option<String>],
) -> String {
    let object = object_name(kind, schema, table);
    let names: Vec<String> = columns.iter().map(|name| quote_ident(kind, name)).collect();
    let values: Vec<String> = row
        .iter()
        .enumerate()
        .map(|(index, cell)| {
            let data_type = types.get(index).map(String::as_str).unwrap_or("");
            sql_literal(kind, data_type, cell.as_deref())
        })
        .collect();
    format!(
        "INSERT INTO {object} ({}) VALUES ({});",
        names.join(", "),
        values.join(", ")
    )
}

fn sql_literal(kind: DbKind, data_type: &str, value: Option<&str>) -> String {
    let Some(text) = value else {
        return String::from("NULL");
    };
    let upper = data_type.to_ascii_uppercase();
    let numeric = upper.contains("INT")
        || upper.contains("REAL")
        || upper.contains("DOUBLE")
        || upper.contains("NUMERIC")
        || upper.contains("DECIMAL")
        || upper.contains("FLOAT")
        || upper.contains("NUMBER")
        || upper.contains("SERIAL")
        || upper.contains("MONEY");
    if numeric && text.parse::<f64>().is_ok() {
        return text.to_string();
    }
    if upper.contains("BOOL") {
        let flag = matches!(
            text.to_ascii_lowercase().as_str(),
            "true" | "1" | "t" | "yes"
        );
        return if kind.driver() == DbDriver::SqlServer {
            if flag { String::from("1") } else { String::from("0") }
        } else if flag {
            String::from("TRUE")
        } else {
            String::from("FALSE")
        };
    }
    format!("'{}'", text.replace('\'', "''"))
}

#[cfg(test)]
mod index_tests {
    use super::Engine;

    #[test]
    fn sqlite_reads_indexes_and_foreign_keys() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE parent(id INTEGER PRIMARY KEY); \
             CREATE TABLE child(id INTEGER PRIMARY KEY, pid INTEGER REFERENCES parent(id)); \
             CREATE UNIQUE INDEX idx_child_pid ON child(pid);",
        )
        .unwrap();
        let mut engine = Engine::Sqlite(conn);
        let (indexes, foreign_keys) = engine.indexes("main", "child").unwrap();
        let index = indexes
            .iter()
            .find(|index| index.name == "idx_child_pid")
            .expect("应当读到唯一索引");
        assert!(index.unique);
        assert_eq!(index.columns, vec![String::from("pid")]);
        let fk = foreign_keys.first().expect("应当读到外键");
        assert_eq!(fk.columns, vec![String::from("pid")]);
        assert_eq!(fk.ref_table, "parent");
        assert_eq!(fk.ref_columns, vec![String::from("id")]);
    }
}

#[cfg(test)]
mod comment_tests {
    use super::Engine;

    #[test]
    fn duckdb_reads_table_view_and_column_comments() {
        let conn = duckdb::Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE documented(id BIGINT PRIMARY KEY);
             COMMENT ON TABLE documented IS '表备注';
             COMMENT ON COLUMN documented.id IS '字段备注';
             CREATE VIEW documented_view AS SELECT * FROM documented;
             COMMENT ON VIEW documented_view IS '视图备注';",
        )
        .unwrap();
        let mut engine = Engine::DuckDb(conn);
        let tables = engine.tables("main").unwrap();
        let table = tables
            .iter()
            .find(|entry| entry.name == "documented")
            .unwrap();
        let view = tables
            .iter()
            .find(|entry| entry.name == "documented_view")
            .unwrap();
        assert_eq!(table.comment, "表备注");
        assert!(!table.is_view);
        assert_eq!(view.comment, "视图备注");
        assert!(view.is_view);

        let columns = engine.columns("main", "documented").unwrap();
        assert_eq!(columns[0].comment, "字段备注");
        assert!(columns[0].primary_key);
    }
}

#[cfg(test)]
mod transaction_tests {
    use super::Engine;
    use crate::model::TxAction;

    #[test]
    fn sqlite_transaction_rolls_back_and_commits() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, value TEXT);")
            .unwrap();
        let mut engine = Engine::Sqlite(conn);
        engine.transaction(TxAction::Begin).unwrap();
        engine
            .query("INSERT INTO t(value) VALUES ('a')", 1)
            .unwrap();
        engine.transaction(TxAction::Rollback).unwrap();
        let count = engine.query("SELECT COUNT(*) FROM t", 1).unwrap();
        assert_eq!(count.rows[0][0].as_deref(), Some("0"));

        engine.transaction(TxAction::Begin).unwrap();
        engine
            .query("INSERT INTO t(value) VALUES ('b')", 1)
            .unwrap();
        engine.transaction(TxAction::Commit).unwrap();
        let count = engine.query("SELECT COUNT(*) FROM t", 1).unwrap();
        assert_eq!(count.rows[0][0].as_deref(), Some("1"));
    }
}

#[cfg(test)]
mod view_tests {
    use super::Engine;

    #[test]
    fn sqlite_reads_view_select_and_schema_script() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE t(id INTEGER PRIMARY KEY, value TEXT);
             CREATE VIEW v_t AS SELECT id, value FROM t;",
        )
        .unwrap();
        let mut engine = Engine::Sqlite(conn);
        let select = engine.view_sql("main", "v_t").unwrap();
        assert!(select.to_ascii_uppercase().starts_with("SELECT"));
        assert!(select.contains("value"));

        let script = engine.schema_script("main").unwrap();
        assert!(script.contains("CREATE TABLE"));
        assert!(script.contains("v_t"));
        assert!(script.contains("-- 视图 v_t"));

        // 视图的建表语句应当还原成 CREATE VIEW ... AS SELECT。
        let ddl = engine.ddl("main", "v_t", true).unwrap();
        assert!(ddl.starts_with("CREATE VIEW \"v_t\" AS"));
        assert!(ddl.contains("SELECT"));
    }
}

#[cfg(test)]
mod cancel_tests {
    use super::CancelHandle;
    use std::sync::Arc;
    use std::time::Duration;

    #[test]
    fn sqlite_interrupt_stops_query() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        let cancel = CancelHandle::Sqlite(Arc::new(conn.get_interrupt_handle()));
        assert!(cancel.supported());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let outcome = conn.query_row(
                "WITH RECURSIVE c(x) AS (
                    SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 500000000
                 ) SELECT count(*) FROM c",
                [],
                |row| row.get::<_, i64>(0),
            );
            let _ = tx.send(outcome.is_err());
        });
        std::thread::sleep(Duration::from_millis(300));
        cancel.cancel();
        assert!(
            rx.recv_timeout(Duration::from_secs(10)).unwrap(),
            "中断后查询应当返回错误"
        );
    }

    #[test]
    fn unsupported_engine_reports_false() {
        assert!(!CancelHandle::None.supported());
    }
}
