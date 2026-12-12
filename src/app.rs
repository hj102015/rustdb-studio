//! 应用状态与行为。

use std::collections::{BTreeSet, HashMap, HashSet};

use cpui::{App, Appearance, Ui, Waker};

use crate::db::{self, Event, Request, Worker};
use crate::model::*;
use crate::storage::{self, Settings};
use crate::ui;

/// 一条连接在界面侧的完整状态。
pub struct ConnState {
    pub cfg: ConnectionConfig,
    pub status: ConnStatus,
    pub info: String,
    pub schemas: Vec<String>,
    pub schemas_loaded: bool,
    pub schemas_loading: bool,
    pub tables: HashMap<String, Vec<TableEntry>>,
    pub loading_tables: HashSet<String>,
    pub columns: HashMap<(String, String), Vec<ColumnInfo>>,
    pub loading_columns: HashSet<(String, String)>,
    pub worker: Option<Worker>,
}

impl ConnState {
    fn new(cfg: ConnectionConfig) -> ConnState {
        ConnState {
            cfg,
            status: ConnStatus::Disconnected,
            info: String::new(),
            schemas: Vec::new(),
            schemas_loaded: false,
            schemas_loading: false,
            tables: HashMap::new(),
            loading_tables: HashSet::new(),
            columns: HashMap::new(),
            loading_columns: HashSet::new(),
            worker: None,
        }
    }

    fn send(&mut self, request: Request) {
        if let Some(worker) = &self.worker {
            let _ = worker.tx.send(request);
        }
    }

    pub fn request_schemas(&mut self) {
        if self.worker.is_some() && !self.schemas_loaded && !self.schemas_loading {
            self.schemas_loading = true;
            self.send(Request::LoadSchemas);
        }
    }

    pub fn request_tables(&mut self, schema: &str) {
        if self.worker.is_some()
            && !self.tables.contains_key(schema)
            && self.loading_tables.insert(schema.to_string())
        {
            self.send(Request::LoadTables {
                schema: schema.to_string(),
            });
        }
    }

    pub fn request_columns(&mut self, schema: &str, table: &str) {
        let key = (schema.to_string(), table.to_string());
        if self.worker.is_some()
            && !self.columns.contains_key(&key)
            && self.loading_columns.insert(key)
        {
            self.send(Request::LoadColumns {
                schema: schema.to_string(),
                table: table.to_string(),
            });
        }
    }

    pub fn clear_metadata(&mut self) {
        self.schemas.clear();
        self.schemas_loaded = false;
        self.schemas_loading = false;
        self.tables.clear();
        self.loading_tables.clear();
        self.columns.clear();
        self.loading_columns.clear();
    }
}

/// 新建 / 编辑连接对话框的状态。
pub struct ConnDialog {
    pub editing: Option<u64>,
    pub draft: ConnectionConfig,
    pub error: Option<String>,
}

/// 应用根状态。
pub struct Studio {
    pub connections: Vec<ConnState>,
    pub tabs: Vec<Tab>,
    pub active_tab: Option<u64>,
    pub selected: Option<NodeKey>,
    pub expanded: BTreeSet<NodeKey>,
    pub filter: String,
    pub sidebar_width: f32,
    pub inspector_width: f32,
    pub show_inspector: bool,
    pub editor_height: f32,
    pub history_height: f32,
    pub dialog: ConnDialog,
    pub pending_delete: Option<u64>,
    pub status: String,
    pub history: Vec<HistoryEntry>,
    pub history_open: bool,
    pub export_target: Option<u64>,
    pub appearance: Appearance,
    next_conn: u64,
    next_tab: u64,
    next_request: u64,
}

impl Studio {
    pub fn new() -> Studio {
        let settings = storage::load();
        let mut next_conn = 1;
        let mut connections = Vec::new();
        for cfg in settings.connections {
            next_conn = next_conn.max(cfg.id + 1);
            connections.push(ConnState::new(cfg));
        }
        Studio {
            connections,
            tabs: Vec::new(),
            active_tab: None,
            selected: None,
            expanded: BTreeSet::new(),
            filter: String::new(),
            sidebar_width: 272.0,
            inspector_width: 296.0,
            show_inspector: true,
            editor_height: 260.0,
            history_height: 190.0,
            dialog: ConnDialog {
                editing: None,
                draft: ConnectionConfig::new(0),
                error: None,
            },
            pending_delete: None,
            status: String::from("就绪"),
            history: Vec::new(),
            history_open: false,
            export_target: None,
            appearance: Appearance::System,
            next_conn,
            next_tab: 1,
            next_request: 1,
        }
    }

    fn alloc_conn(&mut self) -> u64 {
        let id = self.next_conn;
        self.next_conn += 1;
        id
    }

    fn alloc_tab(&mut self) -> u64 {
        let id = self.next_tab;
        self.next_tab += 1;
        id
    }

    fn alloc_request(&mut self) -> u64 {
        let id = self.next_request;
        self.next_request += 1;
        id
    }

    fn persist(&mut self) {
        let settings = Settings {
            connections: self.connections.iter().map(|c| c.cfg.clone()).collect(),
        };
        if let Err(message) = storage::save(&settings) {
            self.status = message;
        }
    }

    // ---------------------------------------------------------------- 连接

    fn connect(&mut self, id: u64, waker: Waker) {
        let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == id) else {
            return;
        };
        if conn.worker.is_some() {
            return;
        }
        conn.clear_metadata();
        conn.status = ConnStatus::Connecting;
        conn.info.clear();
        let cfg = conn.cfg.clone();
        let name = cfg.name.clone();
        conn.worker = Some(Worker::spawn(cfg, waker));
        self.expanded.insert(NodeKey::Connection(id));
        self.status = format!("正在连接「{name}」…");
    }

    fn disconnect(&mut self, id: u64) {
        let mut name = String::new();
        if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == id) {
            name = conn.cfg.name.clone();
            conn.worker = None;
            conn.status = ConnStatus::Disconnected;
            conn.info.clear();
            conn.clear_metadata();
        }
        for tab in &mut self.tabs {
            if tab.conn == Some(id) {
                tab.running = false;
                tab.request = None;
                tab.error = Some(String::from("连接已断开"));
            }
        }
        if !name.is_empty() {
            self.status = format!("已断开「{name}」");
        }
    }

    fn remove_connection(&mut self, id: u64) {
        self.disconnect(id);
        self.connections.retain(|c| c.cfg.id != id);
        self.tabs.retain(|t| t.conn != Some(id));
        if self
            .selected
            .as_ref()
            .is_some_and(|node| node.connection() == id)
        {
            self.selected = None;
        }
        if self
            .active_tab
            .is_some_and(|active| !self.tabs.iter().any(|t| t.id == active))
        {
            self.active_tab = self.tabs.last().map(|t| t.id);
        }
        self.expanded.retain(|node| node.connection() != id);
        self.persist();
        self.status = String::from("连接已删除");
    }

    // ---------------------------------------------------------------- 事件

    pub fn poll_events(&mut self) {
        let ids: Vec<u64> = self.connections.iter().map(|c| c.cfg.id).collect();
        for id in ids {
            let mut events = Vec::new();
            if let Some(conn) = self.connections.iter().find(|c| c.cfg.id == id) {
                if let Some(worker) = &conn.worker {
                    while let Ok(event) = worker.rx.try_recv() {
                        events.push(event);
                    }
                }
            }
            for event in events {
                self.handle_event(id, event);
            }
        }
    }

    fn handle_event(&mut self, id: u64, event: Event) {
        match event {
            Event::Connected { info } => {
                let mut name = String::new();
                if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == id) {
                    name = conn.cfg.name.clone();
                    let kind = conn.cfg.kind;
                    conn.status = ConnStatus::Ready;
                    conn.info = info;
                    conn.clear_metadata();
                    conn.request_schemas();
                    if matches!(kind, DbKind::Sqlite) {
                        self.expanded
                            .insert(NodeKey::Schema(id, String::from("main")));
                    }
                }
                self.expanded.insert(NodeKey::Connection(id));
                self.status = format!("已连接「{name}」");
            }
            Event::Failed {
                request: None,
                message,
            } => {
                let mut name = String::new();
                if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == id) {
                    name = conn.cfg.name.clone();
                    conn.status = ConnStatus::Error(message.clone());
                    conn.worker = None;
                    conn.clear_metadata();
                }
                self.status = format!("连接「{name}」失败：{message}");
            }
            Event::Failed {
                request: Some(request),
                message,
            } => {
                let mut history = None;
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.request == Some(request)) {
                    tab.running = false;
                    tab.request = None;
                    tab.error = Some(message.clone());
                    history = Some((tab.conn, tab.last_sql.clone()));
                }
                if let Some((conn, sql)) = history {
                    self.record_history(conn, sql, 0, false);
                }
                self.status = message;
            }
            Event::Notice { message } => {
                if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == id) {
                    conn.schemas_loading = false;
                    conn.loading_tables.clear();
                    conn.loading_columns.clear();
                }
                self.status = message;
            }
            Event::Schemas(schemas) => {
                if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == id) {
                    conn.schemas = schemas;
                    conn.schemas_loaded = true;
                    conn.schemas_loading = false;
                }
            }
            Event::Tables { schema, tables } => {
                if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == id) {
                    conn.tables.insert(schema.clone(), tables);
                    conn.loading_tables.remove(&schema);
                }
            }
            Event::Columns {
                schema,
                table,
                columns,
            } => {
                if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == id) {
                    conn.columns
                        .insert((schema.clone(), table.clone()), columns);
                    conn.loading_columns.remove(&(schema, table));
                }
            }
            Event::QueryDone { request, result } => {
                let Some(index) = self.tabs.iter().position(|t| t.request == Some(request)) else {
                    return;
                };
                let elapsed = result.elapsed_ms;
                let truncated = result.truncated;
                let affected = result.affected_rows;
                let rows = result.rows.len();
                let conn_id = self.tabs[index].conn;
                let sql = self.tabs[index].last_sql.clone();
                self.tabs[index].result = Some(result);
                self.tabs[index].running = false;
                self.tabs[index].request = None;
                self.tabs[index].error = None;
                self.record_history(conn_id, sql, elapsed, true);
                self.status = if truncated {
                    format!("查询完成：仅显示前 {rows} 行（{elapsed} ms）")
                } else if let Some(affected) = affected {
                    format!("执行完成：影响 {affected} 行（{elapsed} ms）")
                } else {
                    format!("查询完成：{rows} 行（{elapsed} ms）")
                };
            }
        }
    }

    fn record_history(&mut self, conn: Option<u64>, sql: String, elapsed_ms: u128, ok: bool) {
        if sql.trim().is_empty() {
            return;
        }
        let conn_name = conn
            .and_then(|id| {
                self.connections
                    .iter()
                    .find(|c| c.cfg.id == id)
                    .map(|c| c.cfg.name.clone())
            })
            .unwrap_or_default();
        self.history.insert(
            0,
            HistoryEntry {
                sql,
                conn,
                conn_name,
                elapsed_ms,
                ok,
            },
        );
        self.history.truncate(100);
    }

    /// 选中的表需要列信息时补一次请求。
    pub fn ensure_selection_metadata(&mut self) {
        let Some(NodeKey::Table {
            conn,
            schema,
            table,
            ..
        }) = self.selected.clone()
        else {
            return;
        };
        if let Some(state) = self.connections.iter_mut().find(|c| c.cfg.id == conn) {
            if state.status.is_ready() {
                state.request_columns(&schema, &table);
            }
        }
    }

    // ---------------------------------------------------------------- 查询

    fn run_tab(&mut self, tab_id: u64) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        if tab.running {
            return;
        }
        let Some(conn_id) = tab.conn else {
            self.status = String::from("请先为标签页选择连接");
            return;
        };
        let Some(conn) = self.connections.iter().find(|c| c.cfg.id == conn_id) else {
            return;
        };
        if !conn.status.is_ready() {
            self.status = format!("连接「{}」尚未就绪", conn.cfg.name);
            return;
        }
        let kind = conn.cfg.kind;
        let (sql, max_rows) = match tab.kind {
            TabKind::Query => {
                let sql = tab.sql.trim().to_string();
                if sql.is_empty() {
                    self.status = String::from("请输入 SQL");
                    return;
                }
                (sql, tab.limit)
            }
            TabKind::Table => {
                let Some((schema, table)) = tab.object.clone() else {
                    return;
                };
                let sort = tab.sort.and_then(|sort| {
                    tab.result
                        .as_ref()
                        .and_then(|result| result.columns.get(sort.column.saturating_sub(1)))
                        .map(|column| {
                            (
                                column.name.clone(),
                                matches!(sort.direction, cpui::SortDirection::Ascending),
                            )
                        })
                });
                let sql = db::table_select_sql(
                    kind,
                    &schema,
                    &table,
                    tab.page_size,
                    tab.page * tab.page_size,
                    sort,
                );
                (sql, tab.page_size)
            }
        };
        let request = self.alloc_request();
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            tab.running = true;
            tab.request = Some(request);
            tab.error = None;
            tab.last_sql = sql.clone();
        }
        if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == conn_id) {
            conn.send(Request::Query {
                id: request,
                sql,
                max_rows,
            });
        }
        self.status = String::from("正在执行…");
    }

    fn open_table(&mut self, conn_id: u64, schema: String, table: String) {
        if let Some(existing) = self.tabs.iter().find(|t| {
            t.kind == TabKind::Table
                && t.conn == Some(conn_id)
                && t.object.as_ref() == Some(&(schema.clone(), table.clone()))
        }) {
            let id = existing.id;
            self.active_tab = Some(id);
            return;
        }
        let id = self.alloc_tab();
        self.tabs.push(Tab::new_table(id, conn_id, schema, table));
        self.active_tab = Some(id);
        self.run_tab(id);
    }

    fn new_query_tab(&mut self, conn: Option<u64>, sql: String) {
        let conn = conn
            .or_else(|| self.selected.as_ref().map(NodeKey::connection))
            .or_else(|| {
                self.active_tab
                    .and_then(|id| self.tabs.iter().find(|t| t.id == id).and_then(|t| t.conn))
            })
            .or_else(|| {
                self.connections
                    .iter()
                    .find(|c| c.status.is_ready())
                    .map(|c| c.cfg.id)
            });
        let number = self
            .tabs
            .iter()
            .filter(|t| t.kind == TabKind::Query)
            .count()
            + 1;
        let id = self.alloc_tab();
        let mut tab = Tab::new_query(id, format!("查询 {number}"), conn);
        tab.sql = sql;
        self.tabs.push(tab);
        self.active_tab = Some(id);
    }

    fn close_tab(&mut self, id: u64) {
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        self.tabs.remove(index);
        if self.active_tab == Some(id) {
            self.active_tab = self
                .tabs
                .get(index.min(self.tabs.len().saturating_sub(1)))
                .map(|t| t.id);
        }
    }

    fn generate_select(&mut self, conn_id: u64, schema: String, table: String) {
        let Some(conn) = self.connections.iter().find(|c| c.cfg.id == conn_id) else {
            return;
        };
        let kind = conn.cfg.kind;
        let mut object = String::new();
        if !schema.is_empty() && !(matches!(kind, DbKind::Sqlite) && schema == "main") {
            object.push_str(&db::quote_ident(kind, &schema));
            object.push('.');
        }
        object.push_str(&db::quote_ident(kind, &table));
        self.new_query_tab(
            Some(conn_id),
            format!("SELECT * FROM {object} LIMIT 100;\n"),
        );
    }

    pub fn export_to(&mut self, path: &std::path::Path) {
        let Some(id) = self.export_target else {
            return;
        };
        let Some(tab) = self.tabs.iter().find(|t| t.id == id) else {
            self.export_target = None;
            return;
        };
        let Some(result) = &tab.result else {
            self.export_target = None;
            return;
        };
        match write_csv(path, result) {
            Ok(()) => self.status = format!("已导出到 {}", path.display()),
            Err(message) => self.status = format!("导出失败：{message}"),
        }
        self.export_target = None;
    }

    // ---------------------------------------------------------------- 动作

    pub fn apply(&mut self, action: Action, ui: &mut Ui<'_>) {
        match action {
            Action::NewConnection => {
                let id = self.alloc_conn();
                self.dialog.editing = None;
                self.dialog.draft = ConnectionConfig::new(id);
                self.dialog.error = None;
                ui.open_dialog("connection");
            }
            Action::EditConnection(id) => {
                let Some(conn) = self.connections.iter().find(|c| c.cfg.id == id) else {
                    return;
                };
                self.dialog.editing = Some(id);
                self.dialog.draft = conn.cfg.clone();
                self.dialog.error = None;
                ui.open_dialog("connection");
            }
            Action::SaveConnection { connect } => self.save_connection(connect, ui),
            Action::Connect(id) => self.connect(id, ui.waker()),
            Action::Disconnect(id) => self.disconnect(id),
            Action::DeleteConnection(id) => self.remove_connection(id),
            Action::AskDelete(id) => self.pending_delete = Some(id),
            Action::RefreshConnection(id) => {
                if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == id) {
                    if conn.status.is_ready() {
                        conn.clear_metadata();
                        conn.request_schemas();
                        self.status = format!("已刷新「{}」", conn.cfg.name);
                    } else if !matches!(conn.status, ConnStatus::Connecting) {
                        self.connect(id, ui.waker());
                    }
                }
            }
            Action::RefreshSchema(id, schema) => {
                if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == id) {
                    conn.tables.remove(&schema);
                    conn.loading_tables.remove(&schema);
                    conn.request_tables(&schema);
                    self.status = format!("已刷新 {schema}");
                }
            }
            Action::RefreshTable(id, schema, table) => {
                if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == id) {
                    conn.columns.remove(&(schema.clone(), table.clone()));
                    conn.loading_columns
                        .remove(&(schema.clone(), table.clone()));
                    conn.request_columns(&schema, &table);
                    self.status = format!("已刷新 {table}");
                }
            }
            Action::OpenTable(id, schema, table) => self.open_table(id, schema, table),
            Action::NewQueryTab(conn) => self.new_query_tab(conn, String::new()),
            Action::CloseTab(id) => self.close_tab(id),
            Action::RunTab(id) => self.run_tab(id),
            Action::RefreshTab(id) => {
                self.run_tab(id);
            }
            Action::ExportTab(id) => {
                let title = self
                    .tabs
                    .iter()
                    .find(|t| t.id == id)
                    .map(|t| t.title.clone())
                    .unwrap_or_else(|| String::from("result"));
                let name = format!("{}.csv", sanitize_filename(&title));
                self.export_target = Some(id);
                ui.show_file_dialog(
                    "export",
                    cpui::FileDialog::save_file()
                        .title("导出为 CSV")
                        .file_name(name)
                        .filter("CSV", &["csv"]),
                );
            }
            Action::GenerateSelect(id, schema, table) => self.generate_select(id, schema, table),
            Action::CopyText(text) => {
                ui.copy_text(text);
                ui.toast("已复制到剪贴板");
            }
            Action::ToggleInspector => self.show_inspector = !self.show_inspector,
            Action::SetAppearance(dark) => {
                self.appearance = match dark {
                    Some(true) => Appearance::Dark,
                    Some(false) => Appearance::Light,
                    None => Appearance::System,
                };
                ui.set_appearance(self.appearance);
            }
            Action::ToggleHistory => self.history_open = !self.history_open,
            Action::OpenHistory(index) => {
                if let Some(entry) = self.history.get(index).cloned() {
                    self.new_query_tab(entry.conn, entry.sql);
                    self.history_open = true;
                }
            }
            Action::ClearHistory => {
                self.history.clear();
                self.status = String::from("已清空 SQL 历史");
            }
            Action::ShowAbout => ui.open_dialog("about"),
        }
    }

    fn save_connection(&mut self, connect: bool, ui: &mut Ui<'_>) {
        let mut draft = self.dialog.draft.clone();
        draft.name = draft.name.trim().to_string();
        if draft.name.is_empty() {
            self.dialog.error = Some(String::from("请填写连接名称"));
            return;
        }
        if matches!(draft.kind, DbKind::Sqlite) {
            if draft.database.trim().is_empty() {
                self.dialog.error = Some(String::from("请选择 SQLite 数据库文件"));
                return;
            }
        } else {
            if draft.host.trim().is_empty() {
                self.dialog.error = Some(String::from("请填写主机地址"));
                return;
            }
            if draft.port == 0 {
                draft.port = draft.kind.default_port();
            }
        }
        let id = draft.id;
        if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == id) {
            let was_connected = conn.worker.is_some();
            conn.worker = None;
            conn.status = ConnStatus::Disconnected;
            conn.clear_metadata();
            conn.cfg = draft;
            if was_connected {
                self.status = String::from("连接配置已更新，请重新连接");
            }
        } else {
            if self.connections.iter().any(|c| c.cfg.id == id) {
                return;
            }
            self.connections.push(ConnState::new(draft));
        }
        self.persist();
        ui.close_dialog("connection");
        self.dialog.error = None;
        self.status = String::from("连接已保存");
        if connect {
            self.connect(id, ui.waker());
        }
    }
}

impl App for Studio {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui::render(self, ui);
    }
}

fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c => c,
        })
        .collect();
    if cleaned.trim().is_empty() {
        String::from("result")
    } else {
        cleaned
    }
}

fn write_csv(path: &std::path::Path, result: &QueryResult) -> Result<(), String> {
    use std::io::Write;
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut writer = std::io::BufWriter::new(file);
    // UTF-8 BOM，便于 Excel 直接识别中文。
    writer
        .write_all(&[0xEF, 0xBB, 0xBF])
        .map_err(|e| e.to_string())?;
    let header = result
        .columns
        .iter()
        .map(|c| csv_field(&c.name))
        .collect::<Vec<_>>()
        .join(",");
    writeln!(writer, "{header}").map_err(|e| e.to_string())?;
    for row in &result.rows {
        let line = row
            .iter()
            .map(|cell| csv_field(cell.as_deref().unwrap_or("")))
            .collect::<Vec<_>>()
            .join(",");
        writeln!(writer, "{line}").map_err(|e| e.to_string())?;
    }
    writer.flush().map_err(|e| e.to_string())
}

fn csv_field(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}
