//! 数据库连接、元数据读取与查询执行。
//!
//! 每个连接在后台线程中持有一个 `Engine`，界面通过通道发送请求，
//! 结果准备好后由 `Waker` 唤醒界面重绘。

use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

use cpui::Waker;

use crate::model::{ColumnInfo, ConnectionConfig, DbKind, QueryResult, ResultColumn, TableEntry};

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
    /// 读取对象的建表语句。
    Ddl {
        schema: String,
        table: String,
    },
    /// 统计表数据行数，结果回到对应标签页。
    Count {
        tab: u64,
        sql: String,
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
    Tables {
        schema: String,
        tables: Vec<TableEntry>,
    },
    Columns {
        schema: String,
        table: String,
        columns: Vec<ColumnInfo>,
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
    Ddl {
        schema: String,
        table: String,
        sql: String,
    },
    Count {
        tab: u64,
        total: usize,
    },
    Notice {
        message: String,
    },
}

/// 一条连接的后台工作线程。
pub struct Worker {
    pub tx: Sender<Request>,
    pub rx: Receiver<Event>,
}

impl Worker {
    pub fn spawn(cfg: ConnectionConfig, waker: Waker) -> Worker {
        let (tx, requests) = channel();
        let (events, rx) = channel();
        std::thread::spawn(move || {
            let mut engine = match Engine::connect(&cfg) {
                Ok(engine) => engine,
                Err(message) => {
                    let _ = events.send(Event::Failed {
                        request: None,
                        message,
                    });
                    waker.wake();
                    return;
                }
            };
            let info = engine.info().unwrap_or_default();
            let _ = events.send(Event::Connected { info });
            waker.wake();
            while let Ok(request) = requests.recv() {
                let event = match request {
                    Request::LoadSchemas => match engine.schemas() {
                        Ok(schemas) => Some(Event::Schemas(schemas)),
                        Err(message) => Some(Event::Notice { message }),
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
                    Request::Ddl { schema, table } => match engine.ddl(&schema, &table) {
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
                };
                if let Some(event) = event {
                    if events.send(event).is_err() {
                        break;
                    }
                    waker.wake();
                }
            }
        });
        Worker { tx, rx }
    }
}

/// 具体数据库实现。
enum Engine {
    Sqlite(rusqlite::Connection),
    Postgres(postgres::Client),
    MySql(mysql::Conn),
}

impl Engine {
    fn connect(cfg: &ConnectionConfig) -> Result<Engine, String> {
        match cfg.kind {
            DbKind::Sqlite => {
                if cfg.database.trim().is_empty() {
                    return Err(String::from("请先选择 SQLite 数据库文件"));
                }
                let conn = rusqlite::Connection::open(&cfg.database).map_err(|e| e.to_string())?;
                let _ = conn.execute_batch("PRAGMA foreign_keys = ON;");
                Ok(Engine::Sqlite(conn))
            }
            DbKind::Postgres => {
                let mut config = postgres::Config::new();
                config
                    .host(&cfg.host)
                    .port(cfg.port)
                    .user(&cfg.user)
                    .application_name("rustdb-studio");
                if !cfg.password.is_empty() {
                    config.password(&cfg.password);
                }
                if !cfg.database.is_empty() {
                    config.dbname(&cfg.database);
                }
                config
                    .connect(postgres::NoTls)
                    .map(Engine::Postgres)
                    .map_err(|e| e.to_string())
            }
            DbKind::MySql => {
                let opts = mysql::OptsBuilder::new()
                    .ip_or_hostname(Some(cfg.host.clone()))
                    .tcp_port(cfg.port)
                    .user(Some(cfg.user.clone()))
                    .pass(Some(cfg.password.clone()))
                    .prefer_socket(false);
                let opts = if cfg.database.is_empty() {
                    opts
                } else {
                    opts.db_name(Some(cfg.database.clone()))
                };
                mysql::Conn::new(opts)
                    .map(Engine::MySql)
                    .map_err(|e| e.to_string())
            }
        }
    }

    fn kind(&self) -> DbKind {
        match self {
            Engine::Sqlite(_) => DbKind::Sqlite,
            Engine::Postgres(_) => DbKind::Postgres,
            Engine::MySql(_) => DbKind::MySql,
        }
    }

    fn info(&mut self) -> Result<String, String> {
        let sql = match self {
            Engine::Sqlite(_) => "SELECT sqlite_version()",
            Engine::Postgres(_) => "SHOW server_version",
            Engine::MySql(_) => "SELECT VERSION()",
        };
        let result = self.query(sql, 1)?;
        Ok(result
            .rows
            .first()
            .and_then(|row| row.first())
            .and_then(|cell| cell.clone())
            .unwrap_or_default())
    }

    /// 对象的建表语句。PostgreSQL 没有直接命令，按列信息拼一份。
    fn ddl(&mut self, schema: &str, table: &str) -> Result<String, String> {
        match self.kind() {
            DbKind::Sqlite => {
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
            DbKind::MySql => {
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
            DbKind::Postgres => {
                let columns = self.columns(schema, table)?;
                let mut parts = Vec::new();
                for column in &columns {
                    let mut part = format!(
                        "{} {}",
                        quote_ident(DbKind::Postgres, &column.name),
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
                    .map(|column| quote_ident(DbKind::Postgres, &column.name))
                    .collect();
                if !keys.is_empty() {
                    parts.push(format!("PRIMARY KEY ({})", keys.join(", ")));
                }
                Ok(format!(
                    "CREATE TABLE {}.{} (\n    {}\n)",
                    quote_ident(DbKind::Postgres, schema),
                    quote_ident(DbKind::Postgres, table),
                    parts.join(",\n    ")
                ))
            }
        }
    }

    fn schemas(&mut self) -> Result<Vec<String>, String> {
        match self {
            Engine::Sqlite(_) => Ok(vec![String::from("main")]),
            Engine::Postgres(_) => {
                let result = self.query(
                    "SELECT schema_name FROM information_schema.schemata \
                     WHERE schema_name <> 'information_schema' AND schema_name NOT LIKE 'pg_%' \
                     ORDER BY schema_name",
                    1000,
                )?;
                Ok(collect_column(&result, 0))
            }
            Engine::MySql(_) => {
                let result = self.query("SHOW DATABASES", 5000)?;
                Ok(collect_column(&result, 0))
            }
        }
    }

    fn tables(&mut self, schema: &str) -> Result<Vec<TableEntry>, String> {
        let sql = match self {
            Engine::Sqlite(_) => String::from(
                "SELECT name, type FROM sqlite_master \
                 WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite_%' \
                 ORDER BY type, name",
            ),
            Engine::Postgres(_) => format!(
                "SELECT table_name, table_type FROM information_schema.tables \
                 WHERE table_schema = {} ORDER BY table_name",
                sql_str(schema)
            ),
            Engine::MySql(_) => format!(
                "SELECT table_name, table_type FROM information_schema.tables \
                 WHERE table_schema = {} ORDER BY table_name",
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
                        ) \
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
                        })
                    })
                    .collect())
            }
            Engine::MySql(_) => {
                let sql = format!(
                    "SELECT column_name, column_type, is_nullable, \
                        COALESCE(column_default, ''), column_key \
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
                        })
                    })
                    .collect())
            }
        }
    }

    fn query(&mut self, sql: &str, max_rows: usize) -> Result<QueryResult, String> {
        let max_rows = max_rows.max(1);
        match self {
            Engine::Sqlite(conn) => sqlite_query(conn, sql, max_rows),
            Engine::Postgres(client) => postgres_query(client, sql, max_rows),
            Engine::MySql(conn) => mysql_query(conn, sql, max_rows),
        }
    }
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

/// SQL 字符串字面量。
pub fn sql_str(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// 按数据库类型引用标识符。
pub fn quote_ident(kind: DbKind, name: &str) -> String {
    match kind {
        DbKind::MySql => format!("`{}`", name.replace('`', "``")),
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
    let mut object = String::new();
    if !schema.is_empty() && !(matches!(kind, DbKind::Sqlite) && schema == "main") {
        object.push_str(&quote_ident(kind, schema));
        object.push('.');
    }
    object.push_str(&quote_ident(kind, table));
    object
}
