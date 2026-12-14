//! 应用状态与行为。

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use cpui::{App, Appearance, Ui, Waker};

use crate::db::{self, Event, Request, Worker};
use crate::logging;
use crate::model::*;
use crate::storage::{self, Settings};
use crate::ui;

/// 项目主页，设置菜单里的 GitHub 入口。
const PROJECT_URL: &str = "https://github.com/hj102015/rustdb-studio";

fn open_project_page() {
    open_external(PROJECT_URL);
}

/// 用系统默认程序打开链接或目录。
fn open_external(target: impl AsRef<std::ffi::OsStr>) {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(program).arg(target).spawn();
}

/// 一条连接在界面侧的完整状态。
pub struct ConnState {
    pub cfg: ConnectionConfig,
    pub status: ConnStatus,
    pub info: String,
    pub schemas: Vec<String>,
    pub schemas_loaded: bool,
    pub schemas_loading: bool,
    /// 最近一次读取库 / Schema 列表失败的原因，有值时不再自动重试。
    pub schemas_error: Option<String>,
    pub tables: HashMap<String, Vec<TableEntry>>,
    pub loading_tables: HashSet<String>,
    pub columns: HashMap<(String, String), Vec<ColumnInfo>>,
    pub loading_columns: HashSet<(String, String)>,
    /// 当前连接是否处于显式事务中。
    pub in_transaction: bool,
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
            schemas_error: None,
            tables: HashMap::new(),
            loading_tables: HashSet::new(),
            columns: HashMap::new(),
            loading_columns: HashSet::new(),
            in_transaction: false,
            worker: None,
        }
    }

    fn send(&mut self, request: Request) {
        if let Some(worker) = &self.worker {
            let _ = worker.tx.send(request);
        }
    }

    pub fn request_schemas(&mut self) {
        if self.worker.is_some()
            && !self.schemas_loaded
            && !self.schemas_loading
            && self.schemas_error.is_none()
        {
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
        self.schemas_error = None;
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
    /// 正在测试连接。
    pub testing: bool,
    /// 最近一次测试的结果：true 成功。
    pub test_result: Option<(bool, String)>,
}

/// 应用根状态。
pub struct Studio {
    pub connections: Vec<ConnState>,
    /// 连接目录，按 parent 组成多层级。
    pub groups: Vec<ConnGroup>,
    pub tabs: Vec<Tab>,
    pub active_tab: Option<u64>,
    pub selected: Option<NodeKey>,
    pub expanded: BTreeSet<NodeKey>,
    pub filter: String,
    pub sidebar_width: f32,
    pub inspector_width: f32,
    pub show_inspector: bool,
    /// 记录调试日志，设置里切换。
    pub debug_log: bool,
    pub editor_height: f32,
    pub dialog: ConnDialog,
    pub confirm: Option<Confirm>,
    pub row_editor: Option<RowEditor>,
    /// 正在行内编辑的那一行。
    pub row_edit: Option<RowEdit>,
    /// SQL 编辑器的补全弹层。
    pub completion: Option<Completion>,
    /// 补全写回文本后，下一帧要主动重绘一次。
    pub completion_kick: bool,
    pub designer: Option<TableDesigner>,
    pub column_editor: Option<ColumnEditor>,
    pub rename: Option<RenameTable>,
    /// 索引与外键对话框。
    pub index_dialog: Option<IndexDialog>,
    /// 新建 / 编辑视图的对话框。
    pub view_draft: Option<ViewDraft>,
    /// 等待视图定义返回的连接、架构与视图名。
    pending_view: Option<(u64, String, String)>,
    /// 结构脚本预览。
    pub schema_script: Option<SchemaScriptView>,
    /// 结果集行详情对话框。
    pub row_detail: Option<RowDetail>,
    /// 新建 / 重命名目录的对话框。
    pub group_edit: Option<GroupDraft>,
    pub ddl: Option<DdlView>,
    /// 事件里不方便直接打开的对话框，在下一帧渲染时打开。
    pub pending_dialog: Option<&'static str>,
    pub status: String,
    pub history: Vec<HistoryEntry>,
    pub history_open: bool,
    /// 历史记录与 SQL 库的搜索关键字。
    pub history_filter: String,
    pub sql_filter: String,
    pub export_target: Option<(u64, ExportFormat)>,
    /// 导出时只包含这些行；为空表示整张结果集。
    pub export_rows: Option<Vec<usize>>,
    /// 等待选择文件的导入标签页。
    pub import_target: Option<u64>,
    /// 批量执行任务的进度。
    pub transfers: Vec<Transfer>,
    pub transfer_open: bool,
    /// 跨连接复制表的对话框。
    pub copy: Option<CopyDialog>,
    /// SQL 库。
    pub sql_folders: Vec<SqlFolder>,
    pub sql_snippets: Vec<SqlSnippet>,
    pub sql_library_open: bool,
    pub sql_draft: Option<SqlDraft>,
    /// 「数据库状态与详情」对话框。
    pub server_info: Option<ServerInfoView>,
    /// 左侧栏当前页，默认显示对象树。
    pub sidebar_tab: SidebarTab,
    /// 导出连接时勾选哪些连接。
    pub conn_export: Option<ConnExportDraft>,
    /// 正在等待选择导出 / 导入的文件。
    pub conn_export_target: bool,
    pub conn_import_target: bool,
    /// 「新建数据库」对话框。
    pub create_db: Option<CreateDbDraft>,
    pub appearance: Appearance,
    next_conn: u64,
    next_group: u64,
    next_tab: u64,
    next_request: u64,
    next_transfer: u64,
    next_sql: u64,
    /// 定时保存会话，避免每敲一个字就写磁盘。
    last_persist: std::time::Instant,
    last_signature: String,
    /// 复制任务：拿到源表数据后往目标连接写入。
    copy_jobs: Vec<CopyJob>,
    /// 依次执行的表结构语句。
    ddl_queue: VecDeque<(u64, String, Option<String>, Option<String>)>,
    /// 上一条表结构语句还在执行。
    ddl_busy: bool,
    /// 「测试连接」用的临时连接，收到结果后丢弃。
    test_conn: Option<Worker>,
}

/// 跨连接复制中等待写入的目标。
pub struct CopyJob {
    pub id: u64,
    pub target: u64,
    pub schema: String,
    pub table: String,
    pub create: Option<String>,
    pub columns: Vec<ColumnInfo>,
}

impl Studio {
    pub fn new() -> Studio {
        let settings = storage::load();
        // 上次开着调试日志的话，启动就继续记录。
        let debug_log = settings.debug_log;
        if let Err(message) = logging::set_enabled(debug_log) {
            eprintln!("{message}");
        }
        let mut next_conn = 1;
        let mut connections = Vec::new();
        for cfg in settings.connections {
            next_conn = next_conn.max(cfg.id + 1);
            connections.push(ConnState::new(cfg));
        }
        let mut next_group = 1;
        for group in &settings.groups {
            next_group = next_group.max(group.id + 1);
        }
        let mut next_sql = 1;
        for folder in &settings.sql_folders {
            next_sql = next_sql.max(folder.id + 1);
        }
        for snippet in &settings.sql_snippets {
            next_sql = next_sql.max(snippet.id + 1);
        }
        let mut next_tab = 1;
        let mut tabs = Vec::new();
        for saved in settings.session.tabs {
            let id = saved.id.max(1);
            next_tab = next_tab.max(id + 1);
            let mut tab = match (saved.kind, saved.conn, saved.object.clone()) {
                (TabKind::Table, Some(conn), Some((schema, table))) => {
                    Tab::new_table(id, conn, schema, table)
                }
                _ => Tab::new_query(id, saved.title.clone(), saved.conn),
            };
            tab.title = saved.title;
            tab.sql = saved.sql;
            tab.filter = saved.filter;
            tabs.push(tab);
        }
        let active_tab = settings
            .session
            .active
            .filter(|id| tabs.iter().any(|tab| tab.id == *id));
        let appearance = match settings.session.dark {
            Some(true) => Appearance::Dark,
            Some(false) => Appearance::Light,
            None => Appearance::System,
        };
        Studio {
            connections,
            groups: settings.groups,
            tabs,
            active_tab,
            selected: None,
            expanded: settings.session.expanded.into_iter().collect(),
            filter: String::new(),
            sidebar_width: 272.0,
            inspector_width: 296.0,
            show_inspector: settings.session.show_inspector.unwrap_or(true),
            debug_log,
            editor_height: 260.0,
            dialog: ConnDialog {
                editing: None,
                draft: ConnectionConfig::new(0),
                error: None,
                testing: false,
                test_result: None,
            },
            confirm: None,
            row_editor: None,
            row_edit: None,
            completion: None,
            completion_kick: false,
            designer: None,
            column_editor: None,
            rename: None,
            index_dialog: None,
            view_draft: None,
            pending_view: None,
            schema_script: None,
            row_detail: None,
            group_edit: None,
            ddl: None,
            pending_dialog: None,
            status: String::from("就绪"),
            history: settings.session.history,
            history_open: false,
            history_filter: String::new(),
            sql_filter: String::new(),
            export_target: None,
            export_rows: None,
            import_target: None,
            transfers: Vec::new(),
            transfer_open: false,
            copy: None,
            sql_folders: settings.sql_folders,
            sql_snippets: settings.sql_snippets,
            sql_library_open: true,
            sql_draft: None,
            server_info: None,
            sidebar_tab: SidebarTab::Objects,
            conn_export: None,
            conn_export_target: false,
            conn_import_target: false,
            create_db: None,
            appearance,
            next_conn,
            next_group,
            next_tab,
            next_request: 1,
            next_transfer: 1,
            next_sql,
            last_persist: std::time::Instant::now(),
            last_signature: String::new(),
            ddl_queue: VecDeque::new(),
            ddl_busy: false,
            test_conn: None,
            copy_jobs: Vec::new(),
        }
    }

    fn alloc_conn(&mut self) -> u64 {
        let id = self.next_conn;
        self.next_conn += 1;
        id
    }

    fn alloc_group(&mut self) -> u64 {
        let id = self.next_group;
        self.next_group += 1;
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

    /// 连接是否开启只读。
    pub fn conn_read_only(&self, conn_id: Option<u64>) -> bool {
        conn_id
            .and_then(|id| self.connections.iter().find(|c| c.cfg.id == id))
            .is_some_and(|c| c.cfg.read_only)
    }

    fn persist(&mut self) {
        let settings = Settings {
            connections: self.connections.iter().map(|c| c.cfg.clone()).collect(),
            groups: self.groups.clone(),
            sql_folders: self.sql_folders.clone(),
            sql_snippets: self.sql_snippets.clone(),
            debug_log: self.debug_log,
            session: self.session_snapshot(),
        };
        if let Err(message) = storage::save(&settings) {
            self.status = message;
        }
    }

    fn session_snapshot(&self) -> storage::Session {
        storage::Session {
            tabs: self
                .tabs
                .iter()
                .map(|tab| SessionTab {
                    id: tab.id,
                    title: tab.title.clone(),
                    kind: tab.kind,
                    conn: tab.conn,
                    sql: tab.sql.clone(),
                    object: tab.object.clone(),
                    filter: tab.filter.clone(),
                })
                .collect(),
            active: self.active_tab,
            expanded: self.expanded.iter().cloned().collect(),
            history: self.history.iter().take(200).cloned().collect(),
            dark: match self.appearance {
                Appearance::Dark => Some(true),
                Appearance::Light => Some(false),
                Appearance::System => None,
            },
            show_inspector: Some(self.show_inspector),
        }
    }

    /// 标签页 / 历史 / 展开状态变化后延迟写盘，避免每输入一个字就落盘。
    pub fn auto_persist(&mut self) {
        let now = std::time::Instant::now();
        if now.duration_since(self.last_persist).as_secs() < 2 {
            return;
        }
        let signature = format!(
            "{:?}",
            (
                self.tabs
                    .iter()
                    .map(|tab| (tab.id, tab.title.as_str(), tab.sql.as_str(), tab.filter.as_str()))
                    .collect::<Vec<_>>(),
                self.active_tab,
                self.expanded.iter().collect::<Vec<_>>(),
                self.history.len(),
                self.sql_snippets.len(),
                self.sql_folders.len(),
                self.show_inspector,
                self.appearance,
            )
        );
        if signature == self.last_signature {
            return;
        }
        self.last_signature = signature;
        self.last_persist = now;
        self.persist();
    }

    /// 把 SQL 草稿写入 SQL 库。
    fn save_sql_draft(&mut self) -> bool {
        let Some(draft) = self.sql_draft.clone() else {
            return false;
        };
        let name = draft.name.trim().to_string();
        if name.is_empty() {
            if let Some(state) = &mut self.sql_draft {
                state.error = Some(String::from("名称不能为空"));
            }
            return false;
        }
        if draft.folder_only {
            if self
                .sql_folders
                .iter()
                .any(|folder| folder.name == name && folder.parent == draft.folder)
            {
                if let Some(state) = &mut self.sql_draft {
                    state.error = Some(String::from("同名文件夹已存在"));
                }
                return false;
            }
            let id = self.next_sql;
            self.next_sql += 1;
            self.sql_folders.push(SqlFolder {
                id,
                name,
                parent: draft.folder,
            });
        } else if let Some(id) = draft.id {
            if let Some(snippet) = self.sql_snippets.iter_mut().find(|item| item.id == id) {
                snippet.name = name;
                snippet.sql = draft.sql;
                snippet.folder = draft.folder;
            }
        } else {
            let id = self.next_sql;
            self.next_sql += 1;
            self.sql_snippets.push(SqlSnippet {
                id,
                name,
                sql: draft.sql,
                folder: draft.folder,
            });
        }
        self.sql_draft = None;
        self.persist();
        self.status = String::from("已保存到 SQL 库");
        true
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
        conn.in_transaction = false;
        conn.status = ConnStatus::Connecting;
        conn.info.clear();
        let mut cfg = conn.cfg.clone();
        load_keyring_password(&mut cfg);
        conn.cfg.password = cfg.password.clone();
        conn.cfg.keyring = cfg.keyring;
        let name = cfg.name.clone();
        conn.worker = Some(Worker::spawn(cfg, waker));
        self.expanded.insert(NodeKey::Connection(id));
        self.status = format!("正在连接「{name}」…");
    }

    fn disconnect(&mut self, id: u64) {
        self.ddl_queue.retain(|(conn, ..)| *conn != id);
        let mut name = String::new();
        if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == id) {
            name = conn.cfg.name.clone();
            conn.worker = None;
            conn.status = ConnStatus::Disconnected;
            conn.in_transaction = false;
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
        if self
            .connections
            .iter()
            .any(|c| c.cfg.id == id && c.cfg.keyring)
        {
            storage::keyring_delete(id);
        }
        self.disconnect(id);
        self.connections.retain(|c| c.cfg.id != id);
        self.tabs.retain(|t| t.conn != Some(id));
        if self
            .selected
            .as_ref()
            .is_some_and(|node| node.connection() == Some(id))
        {
            self.selected = None;
        }
        if self
            .active_tab
            .is_some_and(|active| !self.tabs.iter().any(|t| t.id == active))
        {
            self.active_tab = self.tabs.last().map(|t| t.id);
        }
        self.expanded.retain(|node| node.connection() != Some(id));
        self.persist();
        self.status = String::from("连接已删除");
    }

    // ---------------------------------------------------------------- 目录

    fn new_group(&mut self, parent: Option<u64>) {
        self.group_edit = Some(GroupDraft {
            id: None,
            parent,
            name: String::from("新建目录"),
            error: None,
        });
    }

    fn rename_group(&mut self, id: u64) {
        let Some(group) = self.groups.iter().find(|g| g.id == id) else {
            return;
        };
        self.group_edit = Some(GroupDraft {
            id: Some(id),
            parent: group.parent,
            name: group.name.clone(),
            error: None,
        });
    }

    fn save_group(&mut self) {
        let Some(draft) = self.group_edit.clone() else {
            return;
        };
        let name = draft.name.trim().to_string();
        if name.is_empty() {
            if let Some(edit) = &mut self.group_edit {
                edit.error = Some(String::from("请填写目录名称"));
            }
            return;
        }
        if self.groups.iter().any(|group| {
            group.parent == draft.parent && group.name == name && Some(group.id) != draft.id
        }) {
            if let Some(edit) = &mut self.group_edit {
                edit.error = Some(String::from("同一层级已存在同名目录"));
            }
            return;
        }
        match draft.id {
            Some(id) => {
                if let Some(group) = self.groups.iter_mut().find(|g| g.id == id) {
                    group.name = name;
                }
            }
            None => {
                let id = self.alloc_group();
                self.groups.push(ConnGroup {
                    id,
                    name,
                    parent: draft.parent,
                });
                self.expanded.insert(NodeKey::Group(id));
            }
        }
        self.group_edit = None;
        self.status = String::from("目录已保存");
        self.persist();
    }

    fn delete_group(&mut self, id: u64) {
        let Some(group) = self.groups.iter().find(|g| g.id == id).cloned() else {
            return;
        };
        // 子目录和连接上移到被删目录的父级，避免数据丢失。
        for child in &mut self.groups {
            if child.parent == Some(id) {
                child.parent = group.parent;
            }
        }
        self.groups.retain(|g| g.id != id);
        for conn in &mut self.connections {
            if conn.cfg.group == Some(id) {
                conn.cfg.group = group.parent;
            }
        }
        self.expanded.remove(&NodeKey::Group(id));
        if self.selected == Some(NodeKey::Group(id)) {
            self.selected = None;
        }
        self.persist();
        self.status = format!("目录「{}」已删除", group.name);
    }

    /// 把连接移到某个目录或根目录。
    fn move_connection(&mut self, conn_id: u64, group: Option<u64>) {
        if let Some(group) = group
            && !self.groups.iter().any(|item| item.id == group)
        {
            return;
        }
        let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == conn_id) else {
            return;
        };
        if conn.cfg.group == group {
            return;
        }
        conn.cfg.group = group;
        let name = conn.cfg.name.clone();
        if let Some(group) = group {
            self.expanded.insert(NodeKey::Group(group));
        }
        self.persist();
        let place = group
            .and_then(|id| self.groups.iter().find(|item| item.id == id))
            .map(|item| item.name.clone())
            .unwrap_or_else(|| String::from("根目录"));
        self.status = format!("已把「{name}」移动到{place}");
    }

    /// 把连接拖到另一条连接的前面 / 后面，同时落到目标所在的目录。
    fn reorder_connection(&mut self, conn_id: u64, target_id: u64, after: bool) {
        if conn_id == target_id {
            return;
        }
        let Some(target_group) = self
            .connections
            .iter()
            .find(|c| c.cfg.id == target_id)
            .map(|c| c.cfg.group)
        else {
            return;
        };
        let Some(from) = self
            .connections
            .iter()
            .position(|c| c.cfg.id == conn_id)
        else {
            return;
        };
        let mut conn = self.connections.remove(from);
        conn.cfg.group = target_group;
        let Some(target) = self
            .connections
            .iter()
            .position(|c| c.cfg.id == target_id)
        else {
            self.connections.push(conn);
            self.persist();
            return;
        };
        self.connections
            .insert(if after { target + 1 } else { target }, conn);
        if let Some(group) = target_group {
            self.expanded.insert(NodeKey::Group(group));
        }
        self.persist();
        self.status = String::from("连接顺序已更新");
    }

    /// 在同目录内上移 / 下移一位。
    fn move_connection_step(&mut self, conn_id: u64, up: bool) {
        let Some(index) = self
            .connections
            .iter()
            .position(|c| c.cfg.id == conn_id)
        else {
            return;
        };
        let group = self.connections[index].cfg.group;
        let neighbor = if up {
            (0..index)
                .rev()
                .find(|i| self.connections[*i].cfg.group == group)
        } else {
            (index + 1..self.connections.len())
                .find(|i| self.connections[*i].cfg.group == group)
        };
        let Some(neighbor) = neighbor else {
            self.status = String::from(if up {
                "已经是第一个连接"
            } else {
                "已经是最后一个连接"
            });
            return;
        };
        self.connections.swap(index, neighbor);
        self.persist();
        self.status = String::from("连接顺序已更新");
    }

    /// 复制一条连接，保留全部配置，名称加「副本」。
    fn duplicate_connection(&mut self, conn_id: u64) {
        let Some(source) = self
            .connections
            .iter()
            .find(|c| c.cfg.id == conn_id)
            .map(|c| c.cfg.clone())
        else {
            return;
        };
        let mut cfg = source;
        cfg.id = self.alloc_conn();
        cfg.name = format!("{} 副本", cfg.name);
        // 副本使用新的连接 id，密钥环里没有对应条目，退回明文保存。
        cfg.keyring = false;
        let name = cfg.name.clone();
        let group = cfg.group;
        self.connections.push(ConnState::new(cfg));
        if let Some(group) = group {
            self.expanded.insert(NodeKey::Group(group));
        }
        self.persist();
        self.status = format!("已复制连接「{name}」");
    }

    fn set_create_db_error(&mut self, message: &str) {
        if let Some(draft) = &mut self.create_db {
            draft.error = Some(message.to_string());
        }
    }

    /// 新建数据库：文件型数据库新建一条指向新文件的连接，服务端执行 CREATE DATABASE。
    fn create_database(&mut self, waker: Waker) {
        let Some(draft) = self.create_db.clone() else {
            return;
        };
        let Some(conn) = self
            .connections
            .iter()
            .find(|c| c.cfg.id == draft.conn)
            .map(|c| (c.cfg.kind, c.cfg.group, c.status.is_ready(), c.cfg.read_only))
        else {
            return;
        };
        let (kind, group, ready, read_only) = conn;
        let name = draft.name.trim().to_string();
        if kind.is_file() {
            let path = draft.file.trim().to_string();
            if path.is_empty() {
                self.set_create_db_error("请选择新数据库文件保存的位置");
                return;
            }
            let id = self.alloc_conn();
            let mut cfg = ConnectionConfig::new(id);
            cfg.kind = kind;
            cfg.name = if name.is_empty() {
                std::path::Path::new(&path)
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().to_string())
                    .unwrap_or_else(|| String::from("新建数据库"))
            } else {
                name
            };
            cfg.database = path.clone();
            cfg.group = group;
            let new_name = cfg.name.clone();
            self.connections.push(ConnState::new(cfg));
            self.create_db = None;
            self.persist();
            self.connect(id, waker);
            self.status = format!("已创建数据库「{new_name}」");
            return;
        }
        if !ready {
            self.set_create_db_error("请先连接该数据库");
            return;
        }
        if read_only {
            self.set_create_db_error("只读连接不能新建数据库");
            return;
        }
        if name.is_empty() {
            self.set_create_db_error("请填写数据库名称");
            return;
        }
        if name
            .chars()
            .any(|ch| ch.is_whitespace() || matches!(ch, '"' | '\'' | '`' | '[' | ']' | ';'))
        {
            self.set_create_db_error("数据库名称不能包含空格或引号");
            return;
        }
        let quoted = db::quote_ident(kind, &name);
        let sql = match kind.driver() {
            DbDriver::MySql => format!("CREATE DATABASE {quoted} DEFAULT CHARACTER SET utf8mb4"),
            DbDriver::Postgres | DbDriver::ClickHouse => format!("CREATE DATABASE {quoted}"),
            DbDriver::SqlServer => format!("CREATE DATABASE {quoted}"),
            _ => {
                self.set_create_db_error("该数据库不支持新建数据库");
                return;
            }
        };
        self.create_db = None;
        self.run_ddl(draft.conn, sql, None, None);
        self.status = format!("正在创建数据库「{name}」…");
    }

    // ---------------------------------------------------------------- 连接导入 / 导出

    /// 导出选中的连接为 JSON 文件。
    pub fn export_connections(&mut self, path: &std::path::Path) {
        self.conn_export_target = false;
        let Some(draft) = self.conn_export.take() else {
            return;
        };
        let chosen: Vec<u64> = draft
            .selected
            .iter()
            .filter(|(_, on)| *on)
            .map(|(id, _)| *id)
            .collect();
        if chosen.is_empty() {
            self.conn_export = Some(draft);
            self.conn_export_target = false;
            if let Some(draft) = &mut self.conn_export {
                draft.error = Some(String::from("请至少勾选一条连接"));
            }
            return;
        }
        // 连同目录结构一起导出：先收集被选中连接用到的目录及所有祖先。
        let mut used: HashSet<u64> = HashSet::new();
        let mut stack: Vec<u64> = self
            .connections
            .iter()
            .filter(|c| chosen.contains(&c.cfg.id))
            .filter_map(|c| c.cfg.group)
            .collect();
        while let Some(id) = stack.pop() {
            if !used.insert(id) {
                continue;
            }
            if let Some(group) = self.groups.iter().find(|group| group.id == id)
                && let Some(parent) = group.parent
            {
                stack.push(parent);
            }
        }
        // 目录 id 重新编号，父目录一并映射，导出文件与本地 id 无关。
        let mut mapping: HashMap<u64, u64> = HashMap::new();
        let mut groups = Vec::new();
        for group in self.groups.iter().filter(|group| used.contains(&group.id)) {
            let id = mapping.len() as u64 + 1;
            mapping.insert(group.id, id);
            groups.push(ConnGroup {
                id,
                name: group.name.clone(),
                parent: None,
            });
        }
        for group in &mut groups {
            let source = self
                .groups
                .iter()
                .find(|item| mapping.get(&item.id) == Some(&group.id));
            group.parent = source
                .and_then(|item| item.parent)
                .and_then(|parent| mapping.get(&parent).copied());
        }
        let connections: Vec<ConnectionConfig> = self
            .connections
            .iter()
            .filter(|c| chosen.contains(&c.cfg.id))
            .map(|c| {
                let mut cfg = c.cfg.clone();
                cfg.group = cfg.group.and_then(|group| mapping.get(&group).copied());
                if draft.include_password {
                    load_keyring_password(&mut cfg);
                } else {
                    cfg.password.clear();
                }
                // 导出文件不带密钥环标记，导入后按普通的保存密码处理。
                cfg.keyring = false;
                cfg
            })
            .collect();
        let count = connections.len();
        let bundle = ConnectionBundle {
            app: String::from("rustdb-studio"),
            connections,
            groups,
        };
        let text = match serde_json::to_string_pretty(&bundle) {
            Ok(text) => text,
            Err(error) => {
                self.status = format!("导出连接失败：{error}");
                self.conn_export = Some(draft);
                return;
            }
        };
        match std::fs::write(path, text) {
            Ok(()) => {
                self.status = format!("已导出 {count} 条连接到 {}", path.display());
            }
            Err(error) => {
                self.status = format!("导出连接失败：{error}");
                self.conn_export = Some(draft);
            }
        }
    }

    /// 从 JSON 文件导入连接，自动分配新 id，放进当前选中的目录。
    pub fn import_connections(&mut self, path: &std::path::Path) {
        self.conn_import_target = false;
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) => {
                self.status = format!("读取连接文件失败：{error}");
                return;
            }
        };
        let mut bundle = match serde_json::from_str::<ConnectionBundle>(&text) {
            Ok(bundle) => bundle,
            Err(_) => match serde_json::from_str::<Vec<ConnectionConfig>>(&text) {
                Ok(connections) => ConnectionBundle {
                    app: String::from("rustdb-studio"),
                    connections,
                    groups: Vec::new(),
                },
                Err(error) => {
                    self.status = format!("连接文件格式不正确：{error}");
                    return;
                }
            },
        };
        if bundle.connections.is_empty() {
            self.status = String::from("连接文件里没有连接");
            return;
        }
        // 导入到选中的目录下；文件里的顶层目录也挂到这里，保持原有层级。
        let group = match self.selected {
            Some(NodeKey::Group(id)) => Some(id),
            _ => None,
        };
        let mut mapping: HashMap<u64, u64> = HashMap::new();
        for item in &bundle.groups {
            mapping.insert(item.id, self.alloc_group());
        }
        let mut created_groups = 0;
        for item in bundle.groups.drain(..) {
            let Some(id) = mapping.get(&item.id).copied() else {
                continue;
            };
            let parent = item
                .parent
                .and_then(|parent| mapping.get(&parent).copied())
                .or(group);
            let base = if item.name.trim().is_empty() {
                String::from("导入的目录")
            } else {
                item.name.trim().to_string()
            };
            let mut name = base.clone();
            let mut index = 2;
            while self
                .groups
                .iter()
                .any(|existing| existing.parent == parent && existing.name == name)
            {
                name = format!("{base} ({index})");
                index += 1;
            }
            self.groups.push(ConnGroup { id, name, parent });
            created_groups += 1;
            if let Some(parent) = parent {
                self.expanded.insert(NodeKey::Group(parent));
            }
        }
        let mut added = 0;
        for cfg in bundle.connections.drain(..) {
            let mut cfg = cfg;
            cfg.id = self.alloc_conn();
            // 新 id 在密钥环里没有条目，导入后按明文保存密码。
            cfg.keyring = false;
            let base = if cfg.name.trim().is_empty() {
                String::from("导入的连接")
            } else {
                cfg.name.trim().to_string()
            };
            let mut name = base.clone();
            let mut index = 2;
            while self.connections.iter().any(|c| c.cfg.name == name) {
                name = format!("{base} ({index})");
                index += 1;
            }
            cfg.name = name;
            cfg.group = cfg
                .group
                .and_then(|id| mapping.get(&id).copied())
                .or(group);
            self.connections.push(ConnState::new(cfg));
            added += 1;
            if let Some(group) = group {
                self.expanded.insert(NodeKey::Group(group));
            }
        }
        self.persist();
        self.status = if created_groups > 0 {
            format!("已导入 {added} 条连接和 {created_groups} 个目录")
        } else {
            format!("已导入 {added} 条连接")
        };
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
        self.poll_test_connection();
    }

    /// 轮询「测试连接」的临时连接，只关心第一个结果。
    fn poll_test_connection(&mut self) {
        let Some(worker) = &self.test_conn else {
            return;
        };
        let mut outcome = None;
        while let Ok(event) = worker.rx.try_recv() {
            match event {
                Event::Connected { info } => outcome = Some((true, info)),
                Event::Failed { message, .. } => outcome = Some((false, message)),
                _ => {}
            }
        }
        if let Some((ok, message)) = outcome {
            self.dialog.testing = false;
            self.dialog.test_result = Some((ok, message));
            self.test_conn = None;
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
                    if kind.is_file() {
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
                    conn.in_transaction = false;
                    conn.clear_metadata();
                }
                self.status = format!("连接「{name}」失败：{message}");
            }
            Event::Failed {
                request: Some(request),
                message,
            } => {
                let mut history = None;
                let mut cancelled = false;
                let mut reason = None;
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.request == Some(request)) {
                    tab.running = false;
                    tab.request = None;
                    tab.mutation = false;
                    cancelled = tab.cancelling;
                    tab.cancelling = false;
                    tab.started = None;
                    reason = tab.cancel_reason.take();
                    tab.error = Some(match &reason {
                        Some(reason) => reason.clone(),
                        None => message.clone(),
                    });
                    history = Some((tab.conn, tab.last_sql.clone()));
                }
                if let Some((conn, sql)) = history {
                    self.record_history(conn, sql, 0, false);
                }
                self.status = match reason {
                    Some(reason) => reason,
                    None if cancelled => String::from("已取消执行"),
                    None => message,
                };
            }
            Event::Notice { message } => {
                self.ddl_queue.clear();
                self.ddl_busy = false;
                if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == id) {
                    conn.loading_tables.clear();
                    conn.loading_columns.clear();
                }
                if let Some(dialog) = self.index_dialog.as_mut() {
                    if dialog.conn == id {
                        dialog.loading = false;
                        dialog.error = Some(message.clone());
                    }
                }
                self.status = message;
            }
            Event::ServerInfo { fields, error } => {
                if let Some(view) = self.server_info.as_mut()
                    && view.conn == id
                {
                    view.loading = false;
                    if fields.is_empty() {
                        view.error = error;
                    } else {
                        view.fields.extend(fields);
                        view.error = error;
                    }
                }
            }
            Event::Schemas(schemas) => {
                if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == id) {
                    conn.schemas = schemas;
                    conn.schemas_loaded = true;
                    conn.schemas_loading = false;
                    conn.schemas_error = None;
                }
            }
            Event::SchemasFailed { message } => {
                if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == id) {
                    conn.schemas.clear();
                    conn.schemas_loading = false;
                    conn.schemas_error = Some(message.clone());
                }
                self.status = format!("加载库 / Schema 列表失败：{message}");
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
            Event::Indexes {
                schema,
                table,
                indexes,
                foreign_keys,
            } => {
                if let Some(dialog) = self.index_dialog.as_mut()
                    && dialog.conn == id
                    && dialog.schema == schema
                    && dialog.table == table
                {
                    dialog.indexes = indexes;
                    dialog.foreign_keys = foreign_keys;
                    dialog.loading = false;
                    dialog.error = None;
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
                let mutation = std::mem::take(&mut self.tabs[index].mutation);
                let tab_id = self.tabs[index].id;
                self.tabs[index].result = Some(result);
                self.tabs[index].running = false;
                self.tabs[index].cancelling = false;
                self.tabs[index].cancel_reason = None;
                self.tabs[index].started = None;
                self.tabs[index].request = None;
                self.tabs[index].error = None;
                if !mutation {
                    self.tabs[index].selected_rows.clear();
                }
                self.record_history(conn_id, sql, elapsed, true);
                self.status = if truncated {
                    format!("查询完成：仅显示前 {rows} 行（{elapsed} ms）")
                } else if let Some(affected) = affected {
                    format!("执行完成：影响 {affected} 行（{elapsed} ms）")
                } else {
                    format!("查询完成：{rows} 行（{elapsed} ms）")
                };
                if mutation {
                    // 增删改之后重新拉取当前页的数据。
                    self.run_tab(tab_id);
                }
            }
            Event::Executed {
                schema,
                table,
                message,
            } => {
                if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == id) {
                    conn.clear_metadata();
                    conn.request_schemas();
                    if let Some(schema) = &schema {
                        conn.request_tables(schema);
                    }
                }
                let targets: Vec<u64> = self
                    .tabs
                    .iter()
                    .filter(|tab| {
                        tab.kind == TabKind::Table
                            && tab.conn == Some(id)
                            && match (&tab.object, &table) {
                                (Some((_, current)), Some(table)) => current == table,
                                _ => false,
                            }
                    })
                    .map(|tab| tab.id)
                    .collect();
                for tab in targets {
                    self.run_tab(tab);
                }
                if let Some(dialog) = self.index_dialog.as_ref()
                    && dialog.conn == id
                    && schema.as_deref() == Some(dialog.schema.as_str())
                    && table.as_deref() == Some(dialog.table.as_str())
                {
                    let (dialog_schema, dialog_table) =
                        (dialog.schema.clone(), dialog.table.clone());
                    self.load_indexes(id, dialog_schema, dialog_table);
                }
                self.status = message;
                self.ddl_busy = false;
                self.pump_ddl();
            }
            Event::Edited { tab, ok, message } => {
                if let Some(state) = self.tabs.iter_mut().find(|t| t.id == tab) {
                    if ok {
                        state.error = None;
                    } else {
                        state.error = Some(message.clone());
                    }
                }
                self.status = message;
            }
            Event::Ddl { schema, table, sql } => {
                self.ddl = Some(DdlView {
                    title: format!("{schema}.{table}"),
                    sql,
                });
                self.pending_dialog = Some("ddl");
            }
            Event::Count { tab, total } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab) {
                    tab.total = Some(total);
                }
            }
            Event::BatchProgress {
                id,
                done,
                total,
                error,
            } => {
                let title = self
                    .transfers
                    .iter()
                    .find(|transfer| transfer.id == id)
                    .map(|transfer| transfer.title.clone())
                    .unwrap_or_default();
                if let Some(transfer) = self.transfers.iter_mut().find(|item| item.id == id) {
                    transfer.done = done;
                    transfer.total = total;
                    if let Some(message) = &error {
                        transfer.errors.push(message.clone());
                        transfer.finished = true;
                    } else if done >= total {
                        transfer.finished = true;
                    }
                }
                match &error {
                    None if done >= total => {
                        self.status = format!("{title} 完成，共执行 {total} 条语句");
                    }
                    None => {
                        self.status = format!("{title}：{done}/{total}");
                    }
                    Some(message) => {
                        self.status = format!("{title} 在第 {done} 条失败：{message}");
                    }
                }
            }
            Event::Rows { id, result } => self.apply_copy_rows(id, result),
            Event::Transaction {
                action,
                ok,
                message,
            } => {
                if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == id)
                    && ok
                {
                    conn.in_transaction = action == TxAction::Begin;
                }
                self.status = message;
                if ok && action != TxAction::Begin {
                    // 提交或回滚后数据可能已经变化，刷新这张连接的表格页。
                    let targets: Vec<u64> = self
                        .tabs
                        .iter()
                        .filter(|tab| tab.kind == TabKind::Table && tab.conn == Some(id))
                        .map(|tab| tab.id)
                        .collect();
                    for tab in targets {
                        self.run_tab(tab);
                    }
                }
            }
            Event::ViewSql { schema, view, sql } => {
                if let Some((conn, pending_schema, pending_view)) = self.pending_view.clone()
                    && pending_schema == schema
                    && pending_view == view
                {
                    self.pending_view = None;
                    self.view_draft = Some(ViewDraft {
                        conn,
                        schema,
                        original: Some(view.clone()),
                        name: view,
                        sql,
                        error: None,
                    });
                    self.pending_dialog = Some("view-editor");
                }
            }
            Event::SchemaScript { schema, sql } => {
                self.schema_script = Some(SchemaScriptView {
                    schema: schema.clone(),
                    sql,
                });
                self.pending_dialog = Some("schema-script");
                self.status = format!("已生成「{schema}」的结构脚本");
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
        self.run_tab_with(tab_id, None);
    }

    /// 只执行编辑器里选中的那段 SQL。
    fn run_tab_selection(&mut self, tab_id: u64, sql: String) {
        self.run_tab_with(tab_id, Some(sql));
    }

    /// 新开一个标签页，执行当前 SQL 的执行计划。
    fn explain_tab(&mut self, tab_id: u64) {
        let Some((sql, conn_id, kind, title)) = self.tabs.iter().find(|tab| tab.id == tab_id).and_then(
            |tab| {
                let conn_id = tab.conn?;
                let kind = self
                    .connections
                    .iter()
                    .find(|conn| conn.cfg.id == conn_id)?
                    .cfg
                    .kind;
                Some((
                    tab.sql.trim().trim_end_matches(';').trim().to_string(),
                    conn_id,
                    kind,
                    tab.title.clone(),
                ))
            },
        ) else {
            return;
        };
        if sql.is_empty() {
            self.status = String::from("请输入要分析的 SQL");
            return;
        }
        let explain = match kind.driver() {
            DbDriver::Sqlite => format!("EXPLAIN QUERY PLAN {sql}"),
            DbDriver::SqlServer => {
                format!("SET SHOWPLAN_ALL ON;\n{sql};\nSET SHOWPLAN_ALL OFF;")
            }
            _ => format!("EXPLAIN {sql}"),
        };
        let id = self.alloc_tab();
        let mut tab = Tab::new_query(id, format!("执行计划 · {title}"), Some(conn_id));
        tab.sql = explain;
        self.tabs.push(tab);
        self.active_tab = Some(id);
        self.run_tab(id);
        self.status = String::from("正在生成执行计划…");
    }

    fn run_tab_with(&mut self, tab_id: u64, selected: Option<String>) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        if tab.running {
            return;
        }
        // 重新查询后行号会变，正在行内编辑的状态失效。
        if self
            .row_edit
            .as_ref()
            .is_some_and(|edit| edit.tab == tab_id)
        {
            self.row_edit = None;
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
        let selection = selected
            .map(|sql| sql.trim().to_string())
            .filter(|sql| !sql.is_empty());
        if conn.cfg.read_only && tab.kind == TabKind::Query {
            let sql = selection.as_deref().unwrap_or(tab.sql.trim());
            if !is_query_sql(sql) {
                let message = String::from("该连接是只读连接，只能执行查询语句");
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    tab.error = Some(message.clone());
                }
                self.status = message;
                return;
            }
        }
        let (sql, max_rows) = match tab.kind {
            TabKind::Query => {
                let sql = match selection {
                    Some(sql) => sql,
                    None => tab.sql.trim().to_string(),
                };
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
                    Some(&tab.filter),
                );
                (sql, tab.page_size)
            }
        };
        let count_sql = if tab.kind == TabKind::Table {
            tab.object
                .as_ref()
                .map(|(schema, table)| db::table_count_sql(kind, schema, table, Some(&tab.filter)))
        } else {
            None
        };
        let request = self.alloc_request();
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            tab.running = true;
            tab.cancelling = false;
            tab.cancel_reason = None;
            tab.started = Some(std::time::Instant::now());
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
            if let Some(sql) = count_sql {
                conn.send(Request::Count { tab: tab_id, sql });
            }
        }
        self.status = String::from("正在执行…");
    }

    /// 语句执行超过连接配置的超时时间时自动取消。
    pub fn enforce_timeouts(&mut self) {
        let mut expired: Vec<(u64, u32, String)> = Vec::new();
        for tab in &self.tabs {
            if !tab.running || tab.cancelling {
                continue;
            }
            let (Some(started), Some(conn_id)) = (tab.started, tab.conn) else {
                continue;
            };
            let Some(conn) = self.connections.iter().find(|c| c.cfg.id == conn_id) else {
                continue;
            };
            let limit = conn.cfg.timeout_secs;
            if limit == 0 || started.elapsed().as_secs() < limit as u64 {
                continue;
            }
            expired.push((tab.id, limit, conn.cfg.name.clone()));
        }
        for (tab_id, limit, name) in expired {
            self.cancel_tab(tab_id);
            let mut cancelled = false;
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id)
                && tab.cancelling
            {
                tab.cancel_reason = Some(format!("查询超过 {limit} 秒，已自动取消"));
                cancelled = true;
            }
            self.status = if cancelled {
                format!("「{name}」的查询超过 {limit} 秒，已自动取消")
            } else {
                // 驱动不支持取消时不再每帧重复提示。
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    tab.started = None;
                }
                format!("「{name}」的查询已超过 {limit} 秒，该数据库不支持自动取消")
            };
        }
    }

    /// 中断标签页正在执行的语句。驱动不支持时给出提示。
    fn cancel_tab(&mut self, tab_id: u64) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) else {
            return;
        };
        if !tab.running || tab.cancelling {
            return;
        }
        let Some(conn_id) = tab.conn else {
            return;
        };
        let cancelled = self
            .connections
            .iter()
            .find(|c| c.cfg.id == conn_id)
            .and_then(|conn| conn.worker.as_ref())
            .is_some_and(|worker| worker.cancel());
        if cancelled {
            tab.cancelling = true;
            tab.cancel_reason = Some(String::from("已取消执行"));
            self.status = String::from("正在取消…");
        } else {
            self.status = String::from("该数据库不支持取消正在执行的语句");
        }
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

    fn new_query_tab(&mut self, conn: Option<u64>, sql: String) -> u64 {
        let conn = conn
            .or_else(|| self.selected.as_ref().and_then(NodeKey::connection))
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
        id
    }

    fn close_tab(&mut self, id: u64) {
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        self.tabs.remove(index);
        if self.row_edit.as_ref().is_some_and(|edit| edit.tab == id) {
            self.row_edit = None;
        }
        if self.active_tab == Some(id) {
            self.active_tab = self
                .tabs
                .get(index.min(self.tabs.len().saturating_sub(1)))
                .map(|t| t.id);
        }
    }

    /// 关掉除 `keep` 以外的标签页。
    fn close_other_tabs(&mut self, keep: u64) {
        if !self.tabs.iter().any(|t| t.id == keep) {
            return;
        }
        self.tabs.retain(|t| t.id == keep);
        self.active_tab = Some(keep);
        if self.row_edit.as_ref().is_some_and(|edit| edit.tab != keep) {
            self.row_edit = None;
        }
    }

    /// 关掉 `id` 右边的全部标签页。
    fn close_tabs_after(&mut self, id: u64) {
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        self.tabs.truncate(index + 1);
        let active_missing = self
            .active_tab
            .is_none_or(|active| !self.tabs.iter().any(|t| t.id == active));
        if active_missing {
            self.active_tab = Some(id);
        }
        if self
            .row_edit
            .as_ref()
            .is_some_and(|edit| !self.tabs.iter().any(|t| t.id == edit.tab))
        {
            self.row_edit = None;
        }
    }

    fn close_all_tabs(&mut self) {
        self.tabs.clear();
        self.active_tab = None;
        self.row_edit = None;
    }

    fn generate_select(&mut self, conn_id: u64, schema: String, table: String) {
        let Some(conn) = self.connections.iter().find(|c| c.cfg.id == conn_id) else {
            return;
        };
        let kind = conn.cfg.kind;
        let object = db::object_name(kind, &schema, &table);
        self.new_query_tab(
            Some(conn_id),
            format!("SELECT * FROM {object} LIMIT 100;\n"),
        );
    }

    // ---------------------------------------------------------------- 数据编辑

    /// 表结构元数据，编辑数据前需要它来判断主键和字段类型。
    fn table_columns(&self, conn_id: u64, schema: &str, table: &str) -> Option<Vec<ColumnInfo>> {
        self.connections
            .iter()
            .find(|c| c.cfg.id == conn_id)
            .and_then(|conn| conn.columns.get(&(schema.to_string(), table.to_string())))
            .cloned()
    }

    fn open_row_editor(&mut self, tab_id: u64, row: usize, insert: bool) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        let (Some(conn_id), Some((schema, table))) = (tab.conn, tab.object.clone()) else {
            return;
        };
        if tab.kind != TabKind::Table {
            return;
        }
        let Some(result) = tab.result.as_ref() else {
            self.status = String::from("没有可编辑的数据");
            return;
        };
        if !insert && row >= result.rows.len() {
            return;
        }
        if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == conn_id) {
            conn.request_columns(&schema, &table);
        }
        let Some(columns) = self.table_columns(conn_id, &schema, &table) else {
            self.status = String::from("正在读取表结构，请稍后再试");
            return;
        };
        let keys: Vec<ColumnInfo> = columns
            .iter()
            .filter(|column| column.primary_key)
            .cloned()
            .collect();
        if !insert && keys.is_empty() {
            self.status = String::from("该表没有主键，无法定位要更新的行");
            return;
        }
        let values: Vec<Option<String>> = if insert {
            columns.iter().map(|_| Some(String::new())).collect()
        } else {
            columns
                .iter()
                .map(|column| row_value(result, row, &column.name).flatten())
                .collect()
        };
        let identity: Vec<(String, Option<String>)> = keys
            .iter()
            .map(|column| {
                (
                    column.name.clone(),
                    row_value(result, row, &column.name).flatten(),
                )
            })
            .collect();
        let include = columns
            .iter()
            .map(|column| !(column.primary_key && is_integer_type(&column.data_type)))
            .collect();
        self.row_editor = Some(RowEditor {
            tab: tab_id,
            insert,
            columns,
            values,
            include,
            identity,
            error: None,
        });
    }

    fn submit_row_editor(&mut self) {
        let Some(editor) = self.row_editor.clone() else {
            return;
        };
        let Some(tab) = self.tabs.iter().find(|t| t.id == editor.tab) else {
            self.row_editor = None;
            return;
        };
        let Some(conn_id) = tab.conn else {
            return;
        };
        let Some((schema, table)) = tab.object.clone() else {
            return;
        };
        let Some(conn) = self.connections.iter().find(|c| c.cfg.id == conn_id) else {
            return;
        };
        let kind = conn.cfg.kind;
        let object = db::object_name(kind, &schema, &table);
        if editor.insert {
            let mut names = Vec::new();
            let mut literals = Vec::new();
            for (index, column) in editor.columns.iter().enumerate() {
                if !editor.include.get(index).copied().unwrap_or(false) {
                    continue;
                }
                let value = editor.values.get(index).cloned().flatten();
                // 整数主键留空时交给数据库自增。
                if column.primary_key
                    && is_integer_type(&column.data_type)
                    && value.as_deref().map(str::trim).unwrap_or("").is_empty()
                {
                    continue;
                }
                names.push(db::quote_ident(kind, &column.name));
                literals.push(sql_literal(&column.data_type, value.as_deref()));
            }
            if names.is_empty() {
                if let Some(editor) = &mut self.row_editor {
                    editor.error = Some(String::from("至少要写入一列"));
                }
                return;
            }
            let sql = format!(
                "INSERT INTO {object} ({}) VALUES ({})",
                names.join(", "),
                literals.join(", ")
            );
            self.row_editor = None;
            self.execute_mutation(editor.tab, sql);
        } else {
            let mut sets = Vec::new();
            for (index, column) in editor.columns.iter().enumerate() {
                sets.push(format!(
                    "{} = {}",
                    db::quote_ident(kind, &column.name),
                    sql_literal(
                        &column.data_type,
                        editor.values.get(index).cloned().flatten().as_deref()
                    )
                ));
            }
            if editor.identity.is_empty() {
                return;
            }
            let mut conditions = Vec::new();
            for (name, value) in &editor.identity {
                let data_type = editor
                    .columns
                    .iter()
                    .find(|column| &column.name == name)
                    .map(|column| column.data_type.clone())
                    .unwrap_or_default();
                conditions.push(format!(
                    "{} = {}",
                    db::quote_ident(kind, name),
                    sql_literal(&data_type, value.as_deref())
                ));
            }
            let sql = format!(
                "UPDATE {object} SET {} WHERE {}",
                sets.join(", "),
                conditions.join(" AND ")
            );
            self.row_editor = None;
            self.execute_mutation(editor.tab, sql);
        }
    }

    fn duplicate_row(&mut self, tab_id: u64, row: usize) {
        self.open_row_editor(tab_id, row, true);
        if let Some(editor) = &mut self.row_editor {
            // 复制时自增主键留给数据库生成。
            for (index, column) in editor.columns.iter().enumerate() {
                if column.primary_key && is_integer_type(&column.data_type) {
                    if let Some(slot) = editor.include.get_mut(index) {
                        *slot = false;
                    }
                }
            }
            editor.insert = true;
        }
    }

    // ---------------------------------------------------------------- 行内编辑

    /// 双击一行进入行内编辑：把这一行的值读进缓冲区，交给表格直接编辑。
    fn begin_row_edit(&mut self, tab_id: u64, row: usize) {
        if self
            .row_edit
            .as_ref()
            .is_some_and(|edit| edit.tab == tab_id && edit.row == row)
        {
            return;
        }
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        if tab.kind != TabKind::Table {
            return;
        }
        let (Some(conn_id), Some((schema, table))) = (tab.conn, tab.object.clone()) else {
            return;
        };
        let Some((result_columns, values)) = tab.result.as_ref().and_then(|result| {
            result
                .rows
                .get(row)
                .map(|row| (result.columns.clone(), row.clone()))
        }) else {
            return;
        };
        if self.conn_read_only(Some(conn_id)) {
            self.status = String::from("该连接是只读连接，不能直接改数据；可用弹窗查看这一行");
            return;
        }
        if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == conn_id) {
            conn.request_columns(&schema, &table);
        }
        let Some(columns) = self.table_columns(conn_id, &schema, &table) else {
            self.status = String::from("正在读取表结构，请稍后再试");
            return;
        };
        let keys: Vec<ColumnInfo> = columns
            .iter()
            .filter(|column| column.primary_key)
            .cloned()
            .collect();
        if keys.is_empty() {
            self.status =
                String::from("该表没有主键，无法直接改数据；可以用「弹窗编辑」查看这一行");
            return;
        }
        let mut edit_columns = Vec::with_capacity(result_columns.len());
        let mut edit_values = Vec::with_capacity(result_columns.len());
        let mut nulls = Vec::with_capacity(result_columns.len());
        let mut original = Vec::with_capacity(result_columns.len());
        for (index, column) in result_columns.iter().enumerate() {
            let value = values.get(index).cloned().flatten();
            let info = columns
                .iter()
                .find(|info| info.name == column.name)
                .cloned()
                .unwrap_or(ColumnInfo {
                    name: column.name.clone(),
                    data_type: String::new(),
                    nullable: value.is_none(),
                    default: None,
                    primary_key: false,
                    comment: String::new(),
                    extra: String::new(),
                    collation: String::new(),
                });
            edit_columns.push(info);
            nulls.push(value.is_none());
            edit_values.push(value.clone().unwrap_or_default());
            original.push(value);
        }
        let identity = keys
            .iter()
            .map(|column| {
                let value = result_columns
                    .iter()
                    .position(|item| item.name == column.name)
                    .and_then(|index| values.get(index).cloned().flatten());
                (column.name.clone(), column.data_type.clone(), value)
            })
            .collect();
        self.row_edit = Some(RowEdit {
            tab: tab_id,
            row,
            columns: edit_columns,
            values: edit_values,
            nulls,
            original,
            identity,
            fresh: true,
        });
        self.status = String::from(
            "行内编辑：按 Enter 或点击其他位置即写入数据库，Ctrl+S 保存并刷新，Esc 取消",
        );
    }

    /// 行内编辑的一个单元格结束输入，立即写回数据库。
    fn commit_cell(&mut self, tab_id: u64, row: usize, column: usize) {
        let Some((info, value, identity)) = ({
            let Some(edit) = self.row_edit.as_mut() else {
                return;
            };
            if edit.tab != tab_id || edit.row != row || column >= edit.values.len() {
                return;
            }
            if edit.columns[column].primary_key {
                return;
            }
            let value = cell_value(edit, column);
            if value == edit.original[column] {
                return;
            }
            let info = edit.columns[column].clone();
            let identity = edit.identity.clone();
            edit.original[column] = value.clone();
            Some((info, value, identity))
        }) else {
            return;
        };
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        let (Some(conn_id), Some((schema, table))) = (tab.conn, tab.object.clone()) else {
            return;
        };
        let Some(kind) = self
            .connections
            .iter()
            .find(|c| c.cfg.id == conn_id)
            .map(|c| c.cfg.kind)
        else {
            return;
        };
        let object = db::object_name(kind, &schema, &table);
        let sql = format!(
            "UPDATE {object} SET {} = {} WHERE {}",
            db::quote_ident(kind, &info.name),
            sql_literal(&info.data_type, value.as_deref()),
            where_clause(kind, &identity)
        );
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            if let Some(result) = tab.result.as_mut() {
                if let Some(cell) = result
                    .rows
                    .get_mut(row)
                    .and_then(|cells| cells.get_mut(column))
                {
                    *cell = value;
                }
            }
        }
        if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == conn_id) {
            conn.send(Request::Edit { tab: tab_id, sql });
        }
        self.status = String::from("正在保存修改…");
    }

    /// 把行内编辑里所有改动合成一条 UPDATE 写库。
    fn commit_row_edit(&mut self, tab_id: u64) {
        let Some(edit) = self
            .row_edit
            .as_ref()
            .filter(|edit| edit.tab == tab_id)
            .cloned()
        else {
            return;
        };
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        let (Some(conn_id), Some((schema, table))) = (tab.conn, tab.object.clone()) else {
            return;
        };
        let Some(kind) = self
            .connections
            .iter()
            .find(|c| c.cfg.id == conn_id)
            .map(|c| c.cfg.kind)
        else {
            return;
        };
        let mut sets = Vec::new();
        let mut pending = Vec::new();
        for column in 0..edit.values.len() {
            if edit.columns[column].primary_key {
                continue;
            }
            let value = cell_value(&edit, column);
            if value == edit.original[column] {
                continue;
            }
            sets.push(format!(
                "{} = {}",
                db::quote_ident(kind, &edit.columns[column].name),
                sql_literal(&edit.columns[column].data_type, value.as_deref())
            ));
            pending.push((column, value));
        }
        if sets.is_empty() {
            return;
        }
        let object = db::object_name(kind, &schema, &table);
        let sql = format!(
            "UPDATE {object} SET {} WHERE {}",
            sets.join(", "),
            where_clause(kind, &edit.identity)
        );
        for (column, value) in pending {
            if let Some(edit) = self.row_edit.as_mut() {
                if column < edit.original.len() {
                    edit.original[column] = value.clone();
                }
            }
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                if let Some(result) = tab.result.as_mut() {
                    if let Some(cell) = result
                        .rows
                        .get_mut(edit.row)
                        .and_then(|cells| cells.get_mut(column))
                    {
                        *cell = value;
                    }
                }
            }
        }
        if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == conn_id) {
            conn.send(Request::Edit { tab: tab_id, sql });
        }
    }

    /// Ctrl+S：提交行内编辑（或弹窗）的改动并刷新数据。
    fn save_tab(&mut self, tab_id: u64) {
        if self
            .row_edit
            .as_ref()
            .is_some_and(|edit| edit.tab == tab_id)
        {
            self.commit_row_edit(tab_id);
            self.row_edit = None;
            self.run_tab(tab_id);
            self.status = String::from("已保存修改并刷新数据");
        } else if self.row_editor.is_some() {
            self.submit_row_editor();
        } else {
            self.run_tab(tab_id);
            self.status = String::from("已刷新数据");
        }
    }

    fn cancel_row_edit(&mut self) {
        if self.row_edit.take().is_some() {
            self.status = String::from("已取消行内编辑");
        }
    }

    fn delete_rows(&mut self, tab_id: u64) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        let (Some(conn_id), Some((schema, table))) = (tab.conn, tab.object.clone()) else {
            return;
        };
        let Some(result) = tab.result.as_ref() else {
            return;
        };
        if tab.selected_rows.is_empty() {
            self.status = String::from("请先选择要删除的行");
            return;
        }
        let Some(conn) = self.connections.iter().find(|c| c.cfg.id == conn_id) else {
            return;
        };
        let kind = conn.cfg.kind;
        let Some(columns) = self.table_columns(conn_id, &schema, &table) else {
            self.status = String::from("正在读取表结构，请稍后再试");
            return;
        };
        let keys: Vec<ColumnInfo> = columns
            .iter()
            .filter(|column| column.primary_key)
            .cloned()
            .collect();
        if keys.is_empty() {
            self.status = String::from("该表没有主键，无法删除行");
            return;
        }
        let mut tuples = Vec::new();
        for row in &tab.selected_rows {
            let values: Vec<String> = keys
                .iter()
                .map(|column| {
                    sql_literal(
                        &column.data_type,
                        row_value(result, *row, &column.name).flatten().as_deref(),
                    )
                })
                .collect();
            tuples.push(format!("({})", values.join(", ")));
        }
        let object = db::object_name(kind, &schema, &table);
        let sql = if keys.len() == 1 {
            let values: Vec<String> = tuples
                .iter()
                .map(|tuple| tuple.trim_matches(['(', ')']).to_string())
                .collect();
            format!(
                "DELETE FROM {object} WHERE {} IN ({})",
                db::quote_ident(kind, &keys[0].name),
                values.join(", ")
            )
        } else {
            let names: Vec<String> = keys
                .iter()
                .map(|column| db::quote_ident(kind, &column.name))
                .collect();
            format!(
                "DELETE FROM {object} WHERE ({}) IN ({})",
                names.join(", "),
                tuples.join(", ")
            )
        };
        self.execute_mutation(tab_id, sql);
    }

    /// 增删改语句走标签页的通道，完成后自动刷新数据。
    fn execute_mutation(&mut self, tab_id: u64, sql: String) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        if tab.running {
            self.status = String::from("上一次操作还在执行，请稍候");
            return;
        }
        let Some(conn_id) = tab.conn else {
            return;
        };
        if self.conn_read_only(Some(conn_id)) {
            self.status = String::from("该连接是只读连接，不能修改数据");
            return;
        }
        if !self
            .connections
            .iter()
            .any(|c| c.cfg.id == conn_id && c.status.is_ready())
        {
            self.status = String::from("连接尚未就绪");
            return;
        }
        let request = self.alloc_request();
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            tab.running = true;
            tab.cancelling = false;
            tab.cancel_reason = None;
            tab.started = Some(std::time::Instant::now());
            tab.request = Some(request);
            tab.mutation = true;
            tab.error = None;
            tab.last_sql = sql.clone();
        }
        if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == conn_id) {
            conn.send(Request::Query {
                id: request,
                sql,
                max_rows: 1,
            });
        }
        self.status = String::from("正在保存修改…");
    }

    fn run_ddl(
        &mut self,
        conn_id: u64,
        sql: String,
        schema: Option<String>,
        table: Option<String>,
    ) {
        self.run_ddl_batch(conn_id, vec![sql], schema, table);
    }

    /// 表结构改动可能包含多条语句，按顺序一条条执行。
    fn run_ddl_batch(
        &mut self,
        conn_id: u64,
        statements: Vec<String>,
        schema: Option<String>,
        table: Option<String>,
    ) {
        if self.conn_read_only(Some(conn_id)) {
            self.status = String::from("该连接是只读连接，不能修改表结构");
            return;
        }
        if !self
            .connections
            .iter()
            .any(|c| c.cfg.id == conn_id && c.status.is_ready())
        {
            self.status = String::from("连接尚未就绪");
            return;
        }
        for sql in statements {
            self.ddl_queue
                .push_back((conn_id, sql, schema.clone(), table.clone()));
        }
        self.pump_ddl();
    }

    fn pump_ddl(&mut self) {
        if self.ddl_busy {
            return;
        }
        let Some((conn_id, sql, schema, table)) = self.ddl_queue.pop_front() else {
            return;
        };
        if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == conn_id) {
            conn.send(Request::Exec { sql, schema, table });
            self.ddl_busy = true;
            self.status = String::from("正在更新表结构…");
        }
    }

    fn build_create_table(&mut self) -> Option<Vec<String>> {
        let designer = self.designer.clone()?;
        let kind = self
            .connections
            .iter()
            .find(|c| c.cfg.id == designer.conn)
            .map(|c| c.cfg.kind)?;
        match create_table_statements(
            kind,
            &designer.schema,
            &designer.name,
            &designer.comment,
            &designer.columns,
        ) {
            Ok(statements) => Some(statements),
            Err(message) => {
                if let Some(designer) = &mut self.designer {
                    designer.error = Some(message);
                }
                None
            }
        }
    }

    fn save_new_table(&mut self) {
        let Some(statements) = self.build_create_table() else {
            return;
        };
        let Some(designer) = self.designer.clone() else {
            return;
        };
        self.designer = None;
        self.run_ddl_batch(
            designer.conn,
            statements,
            Some(designer.schema),
            Some(designer.name),
        );
    }

    /// 打开已有表的表设计器，按当前列信息填充草稿。
    fn open_table_designer(&mut self, conn_id: u64, schema: String, table: String) {
        let comment = self
            .connections
            .iter()
            .find(|conn| conn.cfg.id == conn_id)
            .and_then(|conn| conn.tables.get(&schema))
            .and_then(|tables| tables.iter().find(|entry| entry.name == table))
            .map(|entry| entry.comment.clone())
            .unwrap_or_default();
        if let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == conn_id) {
            conn.request_columns(&schema, &table);
        }
        let Some(columns) = self.table_columns(conn_id, &schema, &table) else {
            self.status = String::from("正在读取表结构，请稍后再试");
            return;
        };
        let kind = self
            .connections
            .iter()
            .find(|c| c.cfg.id == conn_id)
            .map(|c| c.cfg.kind);
        let notice = match kind {
            Some(DbKind::Sqlite) => Some(String::from(
                "SQLite 不支持原生表 / 字段备注；修改类型 / NOT NULL / 默认值需要重建表。",
            )),
            _ => None,
        };
        self.designer = Some(TableDesigner {
            conn: conn_id,
            schema,
            name: table.clone(),
            table: Some(table),
            comment: comment.clone(),
            original_comment: comment,
            columns: columns.iter().map(ColumnDraft::from_column).collect(),
            original: columns,
            error: None,
            notice,
        });
    }

    /// 请求读取表的索引与外键。
    fn load_indexes(&mut self, conn_id: u64, schema: String, table: String) {
        let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == conn_id) else {
            return;
        };
        if !conn.status.is_ready() {
            if let Some(dialog) = self.index_dialog.as_mut() {
                dialog.loading = false;
                dialog.error = Some(String::from("连接尚未就绪"));
            }
            return;
        }
        if let Some(dialog) = self.index_dialog.as_mut()
            && dialog.conn == conn_id
            && dialog.schema == schema
            && dialog.table == table
        {
            dialog.loading = true;
            dialog.error = None;
        }
        conn.send(Request::LoadIndexes { schema, table });
    }

    /// 按对话框里的名称与列创建索引。
    fn create_index(&mut self) {
        let Some(dialog) = self.index_dialog.clone() else {
            return;
        };
        let Some(kind) = self
            .connections
            .iter()
            .find(|c| c.cfg.id == dialog.conn)
            .map(|c| c.cfg.kind)
        else {
            return;
        };
        let columns: Vec<String> = dialog
            .columns
            .split(',')
            .map(|column| column.trim().to_string())
            .filter(|column| !column.is_empty())
            .collect();
        match create_index_sql(
            kind,
            &dialog.schema,
            &dialog.table,
            dialog.name.trim(),
            &columns,
            dialog.unique,
        ) {
            Ok(sql) => {
                if let Some(dialog) = self.index_dialog.as_mut() {
                    dialog.error = None;
                }
                self.run_ddl(
                    dialog.conn,
                    sql,
                    Some(dialog.schema),
                    Some(dialog.table),
                );
            }
            Err(message) => {
                if let Some(dialog) = self.index_dialog.as_mut() {
                    dialog.error = Some(message);
                }
            }
        }
    }

    fn drop_index(&mut self, conn_id: u64, schema: String, table: String, name: String) {
        let Some(kind) = self
            .connections
            .iter()
            .find(|c| c.cfg.id == conn_id)
            .map(|c| c.cfg.kind)
        else {
            return;
        };
        match drop_index_sql(kind, &schema, &table, &name) {
            Ok(sql) => self.run_ddl(conn_id, sql, Some(schema), Some(table)),
            Err(message) => self.status = message,
        }
    }

    /// 在指定连接上开始、提交或回滚事务。
    fn run_transaction(&mut self, conn_id: u64, action: TxAction) {
        let Some(kind) = self
            .connections
            .iter()
            .find(|c| c.cfg.id == conn_id)
            .map(|c| c.cfg.kind)
        else {
            return;
        };
        if !supports_transactions(kind) {
            self.status = String::from("ClickHouse 不支持事务");
            return;
        }
        if self.conn_read_only(Some(conn_id)) {
            self.status = String::from("该连接是只读连接，不能开启事务");
            return;
        }
        let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == conn_id) else {
            return;
        };
        if !conn.status.is_ready() {
            self.status = String::from("连接尚未就绪");
            return;
        }
        conn.send(Request::Transaction { action });
        self.status = match action {
            TxAction::Begin => String::from("正在开启事务…"),
            TxAction::Commit => String::from("正在提交事务…"),
            TxAction::Rollback => String::from("正在回滚事务…"),
        };
    }

    /// 读取视图定义，读到后打开编辑对话框。
    fn open_view_editor(&mut self, conn_id: u64, schema: String, view: String) {
        let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == conn_id) else {
            return;
        };
        if !conn.status.is_ready() {
            self.status = String::from("连接尚未就绪");
            return;
        }
        conn.send(Request::ViewSql {
            schema: schema.clone(),
            view: view.clone(),
        });
        self.pending_view = Some((conn_id, schema, view));
        self.status = String::from("正在读取视图定义…");
    }

    fn save_view(&mut self) {
        let Some(draft) = self.view_draft.clone() else {
            return;
        };
        let Some(kind) = self
            .connections
            .iter()
            .find(|c| c.cfg.id == draft.conn)
            .map(|c| c.cfg.kind)
        else {
            return;
        };
        match view_statements(
            kind,
            &draft.schema,
            &draft.name,
            draft.original.as_deref(),
            &draft.sql,
        ) {
            Ok(statements) => {
                let name = draft.name.trim().to_string();
                self.view_draft = None;
                self.run_ddl_batch(draft.conn, statements, Some(draft.schema), Some(name));
            }
            Err(message) => {
                if let Some(draft) = self.view_draft.as_mut() {
                    draft.error = Some(message);
                }
            }
        }
    }

    fn drop_view(&mut self, conn_id: u64, schema: String, view: String) {
        let Some(kind) = self
            .connections
            .iter()
            .find(|c| c.cfg.id == conn_id)
            .map(|c| c.cfg.kind)
        else {
            return;
        };
        match drop_view_sql(kind, &schema, &view) {
            Ok(sql) => self.run_ddl(conn_id, sql, Some(schema), Some(view)),
            Err(message) => self.status = message,
        }
    }

    /// 按对话框里的信息创建外键。
    fn create_foreign_key(&mut self) {
        let Some(dialog) = self.index_dialog.clone() else {
            return;
        };
        let Some(kind) = self
            .connections
            .iter()
            .find(|c| c.cfg.id == dialog.conn)
            .map(|c| c.cfg.kind)
        else {
            return;
        };
        let columns = split_names(&dialog.fk_columns);
        let ref_columns = split_names(&dialog.fk_ref_columns);
        match create_foreign_key_sql(
            kind,
            &dialog.schema,
            &dialog.table,
            dialog.fk_name.trim(),
            &columns,
            dialog.fk_ref_table.trim(),
            &ref_columns,
        ) {
            Ok(sql) => {
                if let Some(dialog) = self.index_dialog.as_mut() {
                    dialog.error = None;
                    dialog.fk_name.clear();
                    dialog.fk_columns.clear();
                    dialog.fk_ref_table.clear();
                    dialog.fk_ref_columns.clear();
                }
                self.run_ddl(dialog.conn, sql, Some(dialog.schema), Some(dialog.table));
            }
            Err(message) => {
                if let Some(dialog) = self.index_dialog.as_mut() {
                    dialog.error = Some(message);
                }
            }
        }
    }

    fn drop_foreign_key(&mut self, conn_id: u64, schema: String, table: String, name: String) {
        let Some(kind) = self
            .connections
            .iter()
            .find(|c| c.cfg.id == conn_id)
            .map(|c| c.cfg.kind)
        else {
            return;
        };
        match drop_foreign_key_sql(kind, &schema, &table, &name) {
            Ok(sql) => self.run_ddl(conn_id, sql, Some(schema), Some(table)),
            Err(message) => self.status = message,
        }
    }

    /// 请求生成整个架构的结构脚本。
    fn export_schema_script(&mut self, conn_id: u64, schema: String) {
        let Some(conn) = self.connections.iter_mut().find(|c| c.cfg.id == conn_id) else {
            return;
        };
        if !conn.status.is_ready() {
            self.status = String::from("连接尚未就绪");
            return;
        }
        conn.send(Request::SchemaScript {
            schema: schema.clone(),
        });
        self.status = format!("正在生成「{schema}」的结构脚本…");
    }

    /// 把结构脚本写到用户选择的文件。
    pub fn save_schema_script(&mut self, path: &std::path::Path) {
        let Some(view) = self.schema_script.as_ref() else {
            return;
        };
        match std::fs::write(path, &view.sql) {
            Ok(()) => self.status = format!("结构脚本已保存到 {}", path.display()),
            Err(error) => self.status = format!("保存失败：{error}"),
        }
    }

    /// 把表设计器的结构与备注改动翻译成一组 DDL，按顺序执行。
    fn save_table_designer(&mut self) {
        let Some(designer) = self.designer.clone() else {
            return;
        };
        let Some(kind) = self
            .connections
            .iter()
            .find(|c| c.cfg.id == designer.conn)
            .map(|c| c.cfg.kind)
        else {
            return;
        };
        let name = designer.name.trim().to_string();
        if name.is_empty() {
            self.designer_error(String::from("请填写表名"));
            return;
        }
        let mut seen = std::collections::HashSet::new();
        for draft in &designer.columns {
            let column = draft.name.trim();
            if column.is_empty() {
                self.designer_error(String::from("列名不能为空"));
                return;
            }
            if !seen.insert(column.to_ascii_lowercase()) {
                self.designer_error(format!("列名「{column}」重复"));
                return;
            }
        }
        if designer.columns.is_empty() {
            self.designer_error(String::from("至少要有一列"));
            return;
        }
        let Some(table) = designer.table.clone() else {
            return;
        };
        let old_object = db::object_name(kind, &designer.schema, &table);
        let mut statements = Vec::new();
        if name != table {
            statements.push(match kind.driver() {
                DbDriver::MySql => format!(
                    "RENAME TABLE {old_object} TO {}",
                    db::object_name(kind, &designer.schema, &name)
                ),
                _ => format!(
                    "ALTER TABLE {old_object} RENAME TO {}",
                    db::quote_ident(kind, &name)
                ),
            });
        }
        let object = db::object_name(kind, &designer.schema, &name);
        let mut unsupported = Vec::new();
        for draft in &designer.columns {
            let column_name = draft.name.trim();
            let Some(original_name) = draft.original_name.clone() else {
                statements.push(add_column_sql(kind, &object, draft));
                if !inline_comments(kind)
                    && let Some(sql) = column_comment_sql(
                        kind,
                        &designer.schema,
                        &name,
                        column_name,
                        None,
                        &draft.comment,
                    )
                {
                    statements.push(sql);
                }
                continue;
            };
            let Some(original) = designer
                .original
                .iter()
                .find(|column| column.name == original_name)
                .cloned()
            else {
                continue;
            };
            if draft.primary_key != original.primary_key {
                self.designer_error(String::from("暂不支持在表设计器里修改主键"));
                return;
            }
            if draft.name != original_name {
                statements.push(format!(
                    "ALTER TABLE {object} RENAME COLUMN {} TO {}",
                    db::quote_ident(kind, &original_name),
                    db::quote_ident(kind, column_name)
                ));
            }
            let type_changed = !draft.primary_key
                && draft.data_type.trim().to_ascii_uppercase()
                    != original.data_type.trim().to_ascii_uppercase();
            let null_changed = !draft.primary_key && draft.not_null == original.nullable;
            let old_default = original.default.clone().unwrap_or_default();
            let default_changed =
                !draft.primary_key && draft.default.trim() != old_default.trim();
            let comment_changed = draft.comment.trim() != original.comment.trim();
            if !(type_changed || null_changed || default_changed || comment_changed) {
                continue;
            }
            match kind.driver() {
                DbDriver::Sqlite => unsupported.push(column_name.to_string()),
                DbDriver::MySql => {
                    let extra = original.extra.to_ascii_uppercase();
                    if extra.contains("STORED GENERATED") || extra.contains("VIRTUAL GENERATED") {
                        self.designer_error(format!(
                            "MySQL 生成列「{column_name}」请使用 SQL 编辑器修改，避免丢失生成表达式"
                        ));
                        return;
                    }
                    let mut part = format!(
                        "ALTER TABLE {object} MODIFY COLUMN {} {}",
                        db::quote_ident(kind, column_name),
                        dialect_type(kind, &draft.data_type)
                    );
                    if !type_changed && !original.collation.is_empty() {
                        let charset = original.collation.split('_').next().unwrap_or("");
                        part.push_str(&format!(
                            " CHARACTER SET {} COLLATE {}",
                            db::quote_ident(kind, charset),
                            db::quote_ident(kind, &original.collation)
                        ));
                    }
                    part.push_str(if draft.not_null { " NOT NULL" } else { " NULL" });
                    if !draft.default.trim().is_empty() {
                        part.push_str(&format!(" DEFAULT {}", draft.default.trim()));
                    }
                    if extra.contains("AUTO_INCREMENT") {
                        part.push_str(" AUTO_INCREMENT");
                    }
                    if let Some(index) = extra.find("ON UPDATE") {
                        part.push(' ');
                        part.push_str(&original.extra[index..]);
                    }
                    if extra.contains("INVISIBLE") {
                        part.push_str(" INVISIBLE");
                    }
                    append_inline_column_comment(kind, &mut part, &draft.comment);
                    statements.push(part);
                }
                DbDriver::Postgres | DbDriver::DuckDb => {
                    let column = db::quote_ident(kind, column_name);
                    if type_changed {
                        statements.push(format!(
                            "ALTER TABLE {object} ALTER COLUMN {column} TYPE {}",
                            dialect_type(kind, &draft.data_type)
                        ));
                    }
                    if null_changed {
                        statements.push(format!(
                            "ALTER TABLE {object} ALTER COLUMN {column} {}",
                            if draft.not_null {
                                "SET NOT NULL"
                            } else {
                                "DROP NOT NULL"
                            }
                        ));
                    }
                    if default_changed {
                        statements.push(if draft.default.trim().is_empty() {
                            format!("ALTER TABLE {object} ALTER COLUMN {column} DROP DEFAULT")
                        } else {
                            format!(
                                "ALTER TABLE {object} ALTER COLUMN {column} SET DEFAULT {}",
                                draft.default.trim()
                            )
                        });
                    }
                    if let Some(sql) = column_comment_sql(
                        kind,
                        &designer.schema,
                        &name,
                        column_name,
                        Some(&original.comment),
                        &draft.comment,
                    ) {
                        statements.push(sql);
                    }
                }
                DbDriver::SqlServer => {
                    if type_changed || null_changed {
                        statements.push(format!(
                            "ALTER TABLE {object} ALTER COLUMN {} {} {}",
                            db::quote_ident(kind, column_name),
                            dialect_type(kind, &draft.data_type),
                            if draft.not_null { "NOT NULL" } else { "NULL" }
                        ));
                    }
                    if default_changed {
                        unsupported.push(column_name.to_string());
                    }
                    if let Some(sql) = column_comment_sql(
                        kind,
                        &designer.schema,
                        &name,
                        column_name,
                        Some(&original.comment),
                        &draft.comment,
                    ) {
                        statements.push(sql);
                    }
                }
                DbDriver::ClickHouse => {
                    if type_changed || null_changed || default_changed {
                        unsupported.push(column_name.to_string());
                    }
                    if let Some(sql) = column_comment_sql(
                        kind,
                        &designer.schema,
                        &name,
                        column_name,
                        Some(&original.comment),
                        &draft.comment,
                    ) {
                        statements.push(sql);
                    }
                }
            }
        }
        if !unsupported.is_empty() {
            self.designer_error(format!(
                "{} 不支持修改这些列的类型 / NOT NULL / 默认值：{}。请改用 SQL 重建表。",
                kind.label(),
                unsupported.join("、")
            ));
            return;
        }
        for original in &designer.original {
            let kept = designer
                .columns
                .iter()
                .any(|draft| draft.original_name.as_deref() == Some(original.name.as_str()));
            if !kept {
                statements.push(format!(
                    "ALTER TABLE {object} DROP COLUMN {}",
                    db::quote_ident(kind, &original.name)
                ));
            }
        }
        if let Some(sql) = table_comment_sql(
            kind,
            &designer.schema,
            &name,
            &designer.original_comment,
            &designer.comment,
        ) {
            statements.push(sql);
        }
        if statements.is_empty() {
            self.designer_error(String::from("没有检测到结构或备注改动"));
            return;
        }
        self.designer = None;
        let schema = designer.schema.clone();
        self.run_ddl_batch(designer.conn, statements, Some(schema), Some(name));
    }

    fn designer_error(&mut self, message: String) {
        if let Some(designer) = &mut self.designer {
            designer.error = Some(message);
        }
    }

    fn save_add_column(&mut self) {
        let Some(editor) = self.column_editor.clone() else {
            return;
        };
        let kind = match self
            .connections
            .iter()
            .find(|c| c.cfg.id == editor.conn)
            .map(|c| c.cfg.kind)
        {
            Some(kind) => kind,
            None => return,
        };
        let name = editor.draft.name.trim().to_string();
        if name.is_empty() {
            if let Some(editor) = &mut self.column_editor {
                editor.error = Some(String::from("请填写列名"));
            }
            return;
        }
        if self
            .table_columns(editor.conn, &editor.schema, &editor.table)
            .is_some_and(|columns| {
                columns
                    .iter()
                    .any(|column| column.name.eq_ignore_ascii_case(&name))
            })
        {
            if let Some(editor) = &mut self.column_editor {
                editor.error = Some(format!("列「{name}」已存在"));
            }
            return;
        }
        if editor.draft.not_null
            && editor.draft.default.trim().is_empty()
            && kind.driver() != DbDriver::MySql
        {
            if let Some(editor) = &mut self.column_editor {
                editor.error = Some(String::from("NOT NULL 需要填写默认值"));
            }
            return;
        }
        let object = db::object_name(kind, &editor.schema, &editor.table);
        let mut statements = vec![add_column_sql(kind, &object, &editor.draft)];
        if !inline_comments(kind)
            && let Some(sql) = column_comment_sql(
                kind,
                &editor.schema,
                &editor.table,
                &name,
                None,
                &editor.draft.comment,
            )
        {
            statements.push(sql);
        }
        self.column_editor = None;
        self.run_ddl_batch(
            editor.conn,
            statements,
            Some(editor.schema),
            Some(editor.table),
        );
    }

    fn save_rename_table(&mut self) {
        let Some(draft) = self.rename.clone() else {
            return;
        };
        let name = draft.name.trim().to_string();
        if name.is_empty() {
            if let Some(rename) = &mut self.rename {
                rename.error = Some(String::from("请填写新表名"));
            }
            return;
        }
        let kind = match self
            .connections
            .iter()
            .find(|c| c.cfg.id == draft.conn)
            .map(|c| c.cfg.kind)
        {
            Some(kind) => kind,
            None => return,
        };
        let sql = match kind.driver() {
            DbDriver::MySql => format!(
                "RENAME TABLE {} TO {}",
                db::object_name(kind, &draft.schema, &draft.table),
                db::object_name(kind, &draft.schema, &name)
            ),
            _ => format!(
                "ALTER TABLE {} RENAME TO {}",
                db::object_name(kind, &draft.schema, &draft.table),
                db::quote_ident(kind, &name)
            ),
        };
        self.rename = None;
        self.run_ddl(draft.conn, sql, Some(draft.schema), Some(draft.table));
    }

    fn truncate_table(&mut self, conn_id: u64, schema: String, table: String) {
        let kind = match self
            .connections
            .iter()
            .find(|c| c.cfg.id == conn_id)
            .map(|c| c.cfg.kind)
        {
            Some(kind) => kind,
            None => return,
        };
        let object = db::object_name(kind, &schema, &table);
        let sql = if kind.is_file() {
            format!("DELETE FROM {object}")
        } else {
            format!("TRUNCATE TABLE {object}")
        };
        self.run_ddl(conn_id, sql, Some(schema), Some(table));
    }

    fn drop_table(&mut self, conn_id: u64, schema: String, table: String) {
        let kind = match self
            .connections
            .iter()
            .find(|c| c.cfg.id == conn_id)
            .map(|c| c.cfg.kind)
        {
            Some(kind) => kind,
            None => return,
        };
        let sql = format!("DROP TABLE {}", db::object_name(kind, &schema, &table));
        self.tabs.retain(|tab| {
            !(tab.kind == TabKind::Table
                && tab.conn == Some(conn_id)
                && tab
                    .object
                    .as_ref()
                    .is_some_and(|(_, current)| current == &table))
        });
        if self
            .active_tab
            .is_some_and(|active| !self.tabs.iter().any(|tab| tab.id == active))
        {
            self.active_tab = self.tabs.last().map(|tab| tab.id);
        }
        self.run_ddl(conn_id, sql, Some(schema), Some(table));
    }

    /// 删除数据库。文件型数据库不在这里删文件，避免误删。
    fn drop_database(&mut self, conn_id: u64, database: String) {
        let name = database.trim().to_string();
        if name.is_empty() {
            self.status = String::from("请先在连接设置里填写数据库名");
            return;
        }
        let Some(kind) = self
            .connections
            .iter()
            .find(|c| c.cfg.id == conn_id)
            .map(|c| c.cfg.kind)
        else {
            return;
        };
        if kind.is_file() {
            self.status = String::from("文件型数据库请直接删除对应连接");
            return;
        }
        if self.conn_read_only(Some(conn_id)) {
            self.status = String::from("只读连接不能删除数据库");
            return;
        }
        let quoted = db::quote_ident(kind, &name);
        let sql = match kind.driver() {
            DbDriver::MySql | DbDriver::ClickHouse => format!("DROP DATABASE {quoted}"),
            DbDriver::Postgres => format!("DROP DATABASE {quoted}"),
            DbDriver::SqlServer => format!("DROP DATABASE {quoted}"),
            _ => {
                self.status = String::from("该数据库不支持删除数据库");
                return;
            }
        };
        self.run_ddl(conn_id, sql, None, None);
        self.status = format!("正在删除数据库「{name}」…");
    }

    /// 打开「数据库状态与详情」，先显示本地已知信息，再异步补运行状态。
    fn open_server_info(&mut self, conn_id: u64) {
        let Some(index) = self
            .connections
            .iter()
            .position(|c| c.cfg.id == conn_id)
        else {
            return;
        };
        let ready = self.connections[index].status.is_ready();
        let fields = {
            let conn = &self.connections[index];
            let cfg = &conn.cfg;
            let state = match &conn.status {
                ConnStatus::Ready => "已连接",
                ConnStatus::Connecting => "连接中",
                ConnStatus::Disconnected => "未连接",
                ConnStatus::Error(_) => "连接失败",
            };
            let address = if cfg.kind.is_file() {
                cfg.database.clone()
            } else {
                format!("{}:{}", cfg.host, cfg.port)
            };
            let tables: usize = conn.tables.values().map(|items| items.len()).sum();
            let mut fields = vec![
                (String::from("驱动"), cfg.kind.label().to_string()),
                (String::from("状态"), state.to_string()),
            ];
            // 连接后由服务端返回版本等信息，避免同一项出现两次。
            if !ready {
                fields.push((String::from("版本"), conn.info.clone()));
            }
            fields.push((String::from("地址"), address));
            fields.push((String::from("用户"), cfg.user.clone()));
            fields.push((String::from("数据库"), cfg.database.clone()));
            fields.push((
                String::from("只读"),
                String::from(if cfg.read_only { "是" } else { "否" }),
            ));
            fields.push((String::from("库 / 空间"), conn.schemas.len().to_string()));
            fields.push((String::from("已加载对象"), tables.to_string()));
            fields
        };
        self.server_info = Some(ServerInfoView {
            conn: conn_id,
            loading: ready,
            fields,
            error: None,
        });
        self.pending_dialog = Some("server-info");
        if ready {
            self.connections[index].send(Request::ServerInfo);
        }
    }

    fn drop_column(&mut self, conn_id: u64, schema: String, table: String, column: String) {
        let kind = match self
            .connections
            .iter()
            .find(|c| c.cfg.id == conn_id)
            .map(|c| c.cfg.kind)
        {
            Some(kind) => kind,
            None => return,
        };
        let sql = format!(
            "ALTER TABLE {} DROP COLUMN {}",
            db::object_name(kind, &schema, &table),
            db::quote_ident(kind, &column)
        );
        self.run_ddl(conn_id, sql, Some(schema), Some(table));
    }

    pub fn export_to(&mut self, path: &std::path::Path) {
        let Some((id, format)) = self.export_target else {
            return;
        };
        let Some(tab) = self.tabs.iter().find(|t| t.id == id) else {
            self.export_target = None;
            return;
        };
        let Some(result) = &tab.result else {
            self.export_target = None;
            self.export_rows = None;
            return;
        };
        let selected = self.export_rows.take();
        let filtered = selected.as_ref().map(|rows| QueryResult {
            columns: result.columns.clone(),
            rows: rows
                .iter()
                .filter_map(|row| result.rows.get(*row).cloned())
                .collect(),
            affected_rows: None,
            elapsed_ms: result.elapsed_ms,
            truncated: false,
            notice: None,
        });
        let result = filtered.as_ref().unwrap_or(result);
        let count = result.rows.len();
        let outcome = match format {
            ExportFormat::Csv => write_csv(path, result),
            ExportFormat::Json => write_json(path, result),
            ExportFormat::Sql => write_sql(path, &tab.title, result),
        };
        match outcome {
            Ok(()) if selected.is_some() => {
                self.status = format!(
                    "已导出选中 {count} 行到 {}",
                    path.display()
                );
            }
            Ok(()) => self.status = format!("已导出 {} 到 {}", format.label(), path.display()),
            Err(message) => self.status = format!("导出失败：{message}"),
        }
        self.export_target = None;
    }

    // ---------------------------------------------------------------- 导入 / 复制

    /// 从 CSV / JSON / SQL 文件导入数据。
    pub fn import_file(&mut self, path: &std::path::Path) {
        let Some(tab_id) = self.import_target.take() else {
            return;
        };
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        let conn_id = tab.conn;
        let object = tab.object.clone();
        let title = tab.title.clone();
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let size = std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
        // SQL / JSON 需要整份读进内存，先挡住超大文件；CSV 走流式解析。
        if extension != "csv" && size > MAX_TEXT_IMPORT {
            self.status = format!(
                "文件 {:.1} MB 超过 {} MB 上限，请拆分后再导入",
                size as f64 / 1024.0 / 1024.0,
                MAX_TEXT_IMPORT / 1024 / 1024
            );
            return;
        }
        if extension == "sql" {
            let text = match std::fs::read_to_string(path) {
                Ok(text) => text,
                Err(error) => {
                    self.status = format!("读取文件失败：{error}");
                    return;
                }
            };
            let text = text.trim_start_matches('\u{feff}');
            self.new_query_tab(conn_id, text.to_string());
            self.status = format!("已把 {} 打开到查询标签页", path.display());
            return;
        }
        let Some(conn_id) = conn_id else {
            self.status = String::from("请先连接目标数据库");
            return;
        };
        let Some((schema, table)) = object else {
            self.status = String::from("请在表数据标签页导入数据");
            return;
        };
        if self.conn_read_only(Some(conn_id)) {
            self.status = String::from("只读连接不能导入数据");
            return;
        }
        let kind = self
            .connections
            .iter()
            .find(|c| c.cfg.id == conn_id)
            .map(|c| c.cfg.kind);
        let Some(kind) = kind else {
            self.status = String::from("该数据库不支持文件导入");
            return;
        };
        let types: HashMap<String, String> = self
            .connections
            .iter()
            .find(|c| c.cfg.id == conn_id)
            .and_then(|conn| conn.columns.get(&(schema.clone(), table.clone())))
            .map(|columns| {
                columns
                    .iter()
                    .map(|column| (column.name.clone(), column.data_type.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let (header, data) = if extension == "json" {
            let text = match std::fs::read_to_string(path) {
                Ok(text) => text,
                Err(error) => {
                    self.status = format!("读取文件失败：{error}");
                    return;
                }
            };
            match json_table(text.trim_start_matches('\u{feff}')) {
                Some(pair) => pair,
                None => {
                    self.status = String::from("JSON 需要是对象数组，例如 [{\"id\": 1}]");
                    return;
                }
            }
        } else {
            match read_csv_rows(path) {
                Ok(pair) => pair,
                Err(message) => {
                    self.status = message;
                    return;
                }
            }
        };
        if data.is_empty() {
            self.status = String::from("CSV 至少需要表头行和一行数据");
            return;
        }
        let column_types: Vec<String> = header
            .iter()
            .map(|name| types.get(name).cloned().unwrap_or_default())
            .collect();
        let mut sqls = Vec::with_capacity(data.len());
        for row in &data {
            let cells: Vec<Option<String>> = header
                .iter()
                .enumerate()
                .map(|(index, _)| row.get(index).cloned().filter(|value| !value.is_empty()))
                .collect();
            sqls.push(db::insert_row_sql(
                kind,
                &schema,
                &table,
                &header,
                &column_types,
                &cells,
            ));
        }
        self.start_transfer(format!("导入 {title}"), conn_id, sqls);
    }

    /// 把一批语句交给指定连接执行，并记录进度。
    fn start_transfer(&mut self, title: String, conn_id: u64, sqls: Vec<String>) {
        if sqls.is_empty() {
            self.status = format!("{title}：没有需要执行的语句");
            return;
        }
        let id = self.next_transfer;
        self.next_transfer += 1;
        let total = sqls.len();
        self.transfers.push(Transfer {
            id,
            title: title.clone(),
            total,
            done: 0,
            errors: Vec::new(),
            finished: false,
        });
        self.status = format!("{title}：0/{total}");
        if let Some(state) = self.connections.iter_mut().find(|c| c.cfg.id == conn_id) {
            state.send(Request::Batch { id, sqls });
        }
    }

    /// 开始跨连接复制：先读源表全部数据。
    pub fn start_copy(&mut self) {
        let Some(dialog) = self.copy.clone() else {
            return;
        };
        let Some(target) = self
            .connections
            .iter()
            .find(|c| c.cfg.id == dialog.target && c.status.is_ready())
        else {
            if let Some(copy) = &mut self.copy {
                copy.error = Some(String::from("请选择一个已连接的目标连接"));
            }
            return;
        };
        if target.cfg.read_only {
            if let Some(copy) = &mut self.copy {
                copy.error = Some(String::from("目标连接是只读连接"));
            }
            return;
        }
        let target_name = dialog.target_name.trim();
        if target_name.is_empty() {
            if let Some(copy) = &mut self.copy {
                copy.error = Some(String::from("请填写目标表名"));
            }
            return;
        }
        let Some(source) = self
            .connections
            .iter()
            .find(|c| c.cfg.id == dialog.conn && c.status.is_ready())
        else {
            if let Some(copy) = &mut self.copy {
                copy.error = Some(String::from("源连接已断开"));
            }
            return;
        };
        let source_kind = source.cfg.kind;
        let columns = source
            .columns
            .get(&(dialog.schema.clone(), dialog.table.clone()))
            .cloned()
            .unwrap_or_default();
        let create = if dialog.create_table {
            let mut translated = columns.clone();
            for column in &mut translated {
                column.data_type = dialect_type(target.cfg.kind, &column.data_type);
            }
            Some(db::compose_ddl(
                target.cfg.kind,
                &dialog.schema,
                target_name,
                &translated,
            ))
        } else {
            None
        };
        let id = self.next_transfer;
        self.next_transfer += 1;
        self.transfers.push(Transfer {
            id,
            title: format!("复制 {} → {}", dialog.table, target_name),
            total: 0,
            done: 0,
            errors: Vec::new(),
            finished: false,
        });
        self.copy_jobs.push(CopyJob {
            id,
            target: dialog.target,
            schema: dialog.schema.clone(),
            table: target_name.to_string(),
            create,
            columns,
        });
        let sql = format!(
            "SELECT * FROM {}",
            db::object_name(source_kind, &dialog.schema, &dialog.table)
        );
        if let Some(state) = self.connections.iter_mut().find(|c| c.cfg.id == dialog.conn) {
            state.send(Request::FetchRows { id, sql });
        }
        self.status = String::from("正在读取源表数据…");
    }

    /// 源表数据到了以后，拼出目标库的建表与插入语句。
    fn apply_copy_rows(&mut self, id: u64, result: QueryResult) {
        let Some(index) = self.copy_jobs.iter().position(|job| job.id == id) else {
            return;
        };
        let job = self.copy_jobs.remove(index);
        let Some(kind) = self
            .connections
            .iter()
            .find(|c| c.cfg.id == job.target)
            .map(|c| c.cfg.kind)
        else {
            return;
        };
        let names: Vec<String> = result
            .columns
            .iter()
            .map(|column| column.name.clone())
            .collect();
        let mut types: Vec<String> = Vec::with_capacity(names.len());
        for name in &names {
            let data_type = job
                .columns
                .iter()
                .find(|column| &column.name == name)
                .map(|column| dialect_type(kind, &column.data_type))
                .unwrap_or_default();
            types.push(data_type);
        }
        let mut sqls = Vec::new();
        if let Some(ddl) = job.create {
            sqls.push(ddl);
        }
        for row in &result.rows {
            sqls.push(db::insert_row_sql(
                kind,
                &job.schema,
                &job.table,
                &names,
                &types,
                row,
            ));
        }
        self.start_transfer(format!("复制 {}", job.table), job.target, sqls);
    }

    // ---------------------------------------------------------------- 动作

    pub fn apply(&mut self, action: Action, ui: &mut Ui<'_>) {
        match action {
            Action::NewConnection => {
                let id = self.alloc_conn();
                self.dialog.editing = None;
                self.dialog.draft = ConnectionConfig::new(id);
                self.dialog.error = None;
                self.dialog.test_result = None;
                self.dialog.testing = false;
                ui.open_dialog("connection");
            }
            Action::NewConnectionInGroup(group) => {
                let id = self.alloc_conn();
                self.dialog.editing = None;
                self.dialog.draft = ConnectionConfig::new(id);
                self.dialog.draft.group = group;
                self.dialog.error = None;
                self.dialog.test_result = None;
                self.dialog.testing = false;
                ui.open_dialog("connection");
            }
            Action::NewGroup(parent) => {
                self.new_group(parent);
                ui.open_dialog("group");
            }
            Action::RenameGroup(id) => {
                self.rename_group(id);
                ui.open_dialog("group");
            }
            Action::SaveGroup => self.save_group(),
            Action::AskDeleteGroup(id) => self.confirm = Some(Confirm::DeleteGroup(id)),
            Action::EditConnection(id) => {
                let Some(conn) = self.connections.iter().find(|c| c.cfg.id == id) else {
                    return;
                };
                let mut draft = conn.cfg.clone();
                load_keyring_password(&mut draft);
                self.dialog.editing = Some(id);
                self.dialog.draft = draft;
                self.dialog.error = None;
                self.dialog.test_result = None;
                self.dialog.testing = false;
                ui.open_dialog("connection");
            }
            Action::TestConnection => {
                if self.dialog.testing {
                    return;
                }
                let mut cfg = self.dialog.draft.clone();
                load_keyring_password(&mut cfg);
                if cfg.name.trim().is_empty() {
                    cfg.name = String::from("测试连接");
                }
                if !cfg.kind.is_file() && cfg.port == 0 {
                    cfg.port = cfg.kind.default_port();
                }
                self.test_conn = Some(Worker::spawn(cfg, ui.waker()));
                self.dialog.testing = true;
                self.dialog.test_result = None;
            }
            Action::SaveConnection { connect } => self.save_connection(connect, ui),
            Action::Connect(id) => self.connect(id, ui.waker()),
            Action::Disconnect(id) => self.disconnect(id),
            Action::AskDeleteConnection(id) => self.confirm = Some(Confirm::DeleteConnection(id)),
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
            Action::NewQueryTab(conn) => {
                self.new_query_tab(conn, String::new());
            }
            Action::CloseTab(id) => self.close_tab(id),
            Action::CloseOtherTabs(id) => self.close_other_tabs(id),
            Action::CloseTabsAfter(id) => self.close_tabs_after(id),
            Action::CloseAllTabs => self.close_all_tabs(),
            Action::RunTab(id) => self.run_tab(id),
            Action::RunSql(id, sql) => self.run_tab_selection(id, sql),
            Action::CancelTab(id) => self.cancel_tab(id),
            Action::FormatSql(id) => {
                if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) {
                    if tab.sql.trim().is_empty() {
                        self.status = String::from("没有可格式化的 SQL");
                    } else {
                        tab.sql = format_sql(&tab.sql);
                        self.status = String::from("SQL 已格式化");
                    }
                }
            }
            Action::ExplainTab(id) => self.explain_tab(id),
            Action::ShowRowDetail(tab_id, row) => {
                let Some(tab) = self.tabs.iter().find(|tab| tab.id == tab_id) else {
                    return;
                };
                let Some(result) = tab.result.as_ref() else {
                    return;
                };
                let Some(values) = result.rows.get(row).cloned() else {
                    return;
                };
                let header = result
                    .columns
                    .iter()
                    .map(|column| column.name.as_str())
                    .collect::<Vec<_>>()
                    .join("\t");
                let line = values
                    .iter()
                    .map(|value| value.clone().unwrap_or_default())
                    .collect::<Vec<_>>()
                    .join("\t");
                self.row_detail = Some(RowDetail {
                    row,
                    columns: result
                        .columns
                        .iter()
                        .map(|column| column.name.clone())
                        .collect(),
                    values,
                    tsv: format!("{header}\n{line}"),
                });
                ui.open_dialog("row-detail");
            }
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
                self.export_target = Some((id, ExportFormat::Csv));
                ui.show_file_dialog(
                    "export",
                    cpui::FileDialog::save_file()
                        .title("导出为 CSV")
                        .file_name(name)
                        .filter("CSV", &["csv"]),
                );
            }
            Action::ExportTabAs(id, format) => {
                let title = self
                    .tabs
                    .iter()
                    .find(|t| t.id == id)
                    .map(|t| t.title.clone())
                    .unwrap_or_else(|| String::from("result"));
                let name = format!("{}.{}", sanitize_filename(&title), format.extension());
                self.export_target = Some((id, format));
                ui.show_file_dialog(
                    "export",
                    cpui::FileDialog::save_file()
                        .title(format!("导出为 {}", format.label()))
                        .file_name(name)
                        .filter(format.label(), &[format.extension()]),
                );
            }
            Action::ExportRowsAs(id, rows, format) => {
                let title = self
                    .tabs
                    .iter()
                    .find(|t| t.id == id)
                    .map(|t| t.title.clone())
                    .unwrap_or_else(|| String::from("result"));
                let name = format!(
                    "{}-selected.{}",
                    sanitize_filename(&title),
                    format.extension()
                );
                self.export_target = Some((id, format));
                self.export_rows = Some(rows);
                ui.show_file_dialog(
                    "export",
                    cpui::FileDialog::save_file()
                        .title(format!("导出选中行为 {}", format.label()))
                        .file_name(name)
                        .filter(format.label(), &[format.extension()]),
                );
            }
            Action::ImportTab(id) => {
                self.import_target = Some(id);
                ui.show_file_dialog(
                    "import",
                    cpui::FileDialog::open_file()
                        .title("导入数据")
                        .filter("CSV / JSON / SQL", &["csv", "json", "sql"]),
                );
            }
            Action::CopyTable(conn, schema, table) => {
                let target = self
                    .connections
                    .iter()
                    .find(|c| c.cfg.id != conn && c.status.is_ready())
                    .map(|c| c.cfg.id)
                    .or_else(|| {
                        self.connections
                            .iter()
                            .find(|c| c.cfg.id != conn)
                            .map(|c| c.cfg.id)
                    });
                self.copy = Some(CopyDialog {
                    conn,
                    schema,
                    table: table.clone(),
                    target: target.unwrap_or(0),
                    target_name: table,
                    create_table: true,
                    error: None,
                });
                ui.open_dialog("copy");
            }
            Action::StartCopy => self.start_copy(),
            Action::MoveConnection(conn, group) => self.move_connection(conn, group),
            Action::MoveConnectionBeside(conn, target, after) => {
                self.reorder_connection(conn, target, after)
            }
            Action::MoveConnectionUp(conn) => self.move_connection_step(conn, true),
            Action::MoveConnectionDown(conn) => self.move_connection_step(conn, false),
            Action::AskDropDatabase(conn, database) => {
                self.confirm = Some(Confirm::DropDatabase { conn, database });
            }
            Action::DuplicateConnection(conn) => self.duplicate_connection(conn),
            Action::NewDatabase(conn) => {
                let kind = self
                    .connections
                    .iter()
                    .find(|c| c.cfg.id == conn)
                    .map(|c| c.cfg.kind);
                let Some(kind) = kind else {
                    return;
                };
                let file = if kind.is_file() {
                    self.connections
                        .iter()
                        .find(|c| c.cfg.id == conn)
                        .map(|c| {
                            let dir = std::path::Path::new(&c.cfg.database)
                                .parent()
                                .map(|dir| dir.to_path_buf())
                                .unwrap_or_default();
                            dir.join(format!("new.{}", if kind == DbKind::DuckDb { "duckdb" } else { "db" }))
                                .display()
                                .to_string()
                        })
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                self.create_db = Some(CreateDbDraft {
                    conn,
                    name: String::new(),
                    file,
                    error: None,
                });
                ui.open_dialog("create-db");
            }
            Action::CreateDatabase => self.create_database(ui.waker()),
            Action::OpenConnExport => {
                self.conn_export = Some(ConnExportDraft {
                    selected: self
                        .connections
                        .iter()
                        .map(|c| (c.cfg.id, true))
                        .collect(),
                    include_password: true,
                    error: None,
                });
                ui.open_dialog("conn-export");
            }
            Action::ExportConnections => {
                self.conn_export_target = true;
                ui.show_file_dialog(
                    "conn-export-file",
                    cpui::FileDialog::save_file()
                        .title("导出连接")
                        .file_name("rustdb-connections.json")
                        .filter("JSON", &["json"]),
                );
            }
            Action::ImportConnections => {
                self.conn_import_target = true;
                ui.show_file_dialog(
                    "conn-import-file",
                    cpui::FileDialog::open_file()
                        .title("导入连接")
                        .filter("JSON", &["json"]),
                );
            }
            Action::ToggleTransfers => self.transfer_open = !self.transfer_open,
            Action::Quit => {
                self.persist();
                ui.quit();
            }
            Action::NewSqlFolder => {
                self.sidebar_tab = SidebarTab::Sql;
                self.sql_draft = Some(SqlDraft {
                    id: None,
                    folder: None,
                    name: String::from("新建文件夹"),
                    sql: String::new(),
                    folder_only: true,
                    error: None,
                });
                ui.open_dialog("sql");
            }
            Action::NewSqlSnippet => {
                self.sidebar_tab = SidebarTab::Sql;
                self.sql_draft = Some(SqlDraft {
                    id: None,
                    folder: None,
                    name: String::from("未命名 SQL"),
                    sql: String::new(),
                    folder_only: false,
                    error: None,
                });
                ui.open_dialog("sql");
            }
            Action::SaveCurrentSql(id) => {
                let Some(tab) = self.tabs.iter().find(|tab| tab.id == id) else {
                    return;
                };
                self.sql_draft = Some(SqlDraft {
                    id: None,
                    folder: None,
                    name: tab.title.clone(),
                    sql: tab.sql.clone(),
                    folder_only: false,
                    error: None,
                });
                ui.open_dialog("sql");
            }
            Action::OpenSnippet(id) => {
                if let Some(snippet) = self.sql_snippets.iter().find(|item| item.id == id) {
                    let (name, sql) = (snippet.name.clone(), snippet.sql.clone());
                    self.new_query_tab(None, sql);
                    self.status = format!("已打开「{name}」");
                }
            }
            Action::DeleteSnippet(id) => {
                self.sql_snippets.retain(|item| item.id != id);
                self.persist();
                self.status = String::from("已从 SQL 库删除");
            }
            Action::SaveSqlDraft => {
                if self.save_sql_draft() {
                    ui.close_dialog("sql");
                }
            }
            Action::GenerateSelect(id, schema, table) => self.generate_select(id, schema, table),
            Action::CopyText(text) => {
                ui.copy_text(text);
                ui.toast("已复制到剪贴板");
            }
            Action::ToggleInspector => self.show_inspector = !self.show_inspector,
            Action::ToggleDebugLog => {
                self.debug_log = !self.debug_log;
                match logging::set_enabled(self.debug_log) {
                    Ok(()) if self.debug_log => {
                        self.status = format!("调试日志已开启：{}", logging::path().display());
                    }
                    Ok(()) => self.status = String::from("调试日志已关闭"),
                    Err(message) => {
                        self.debug_log = false;
                        self.status = format!("开启调试日志失败：{message}");
                    }
                }
                self.persist();
            }
            Action::OpenDebugLogDir => {
                let dir = logging::path()
                    .parent()
                    .map(|path| path.to_path_buf())
                    .unwrap_or_else(|| std::path::PathBuf::from("."));
                if let Err(error) = std::fs::create_dir_all(&dir) {
                    self.status = format!("无法创建日志目录 {}：{error}", dir.display());
                    return;
                }
                open_external(&dir);
            }
            Action::SetAppearance(dark) => {
                self.appearance = match dark {
                    Some(true) => Appearance::Dark,
                    Some(false) => Appearance::Light,
                    None => Appearance::System,
                };
                ui.set_appearance(self.appearance);
            }
            Action::ToggleHistory => {
                self.history_open = true;
                self.sidebar_tab = SidebarTab::Sql;
            }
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
            Action::SetSidebarTab(tab) => {
                self.sidebar_tab = tab;
                if tab == SidebarTab::Sql {
                    self.sql_library_open = true;
                }
            }
            Action::OpenGithub => open_project_page(),
            Action::ShowServerInfo(id) | Action::RefreshServerInfo(id) => {
                self.open_server_info(id);
            }
            Action::EditRow(tab, row) => {
                self.row_edit = None;
                self.open_row_editor(tab, row, false);
                if self.row_editor.is_some() {
                    ui.open_dialog("row-editor");
                }
            }
            Action::BeginRowEdit(tab, row) => self.begin_row_edit(tab, row),
            Action::CommitCell { tab, row, column } => self.commit_cell(tab, row, column),
            Action::SaveTab(tab) => self.save_tab(tab),
            Action::CancelRowEdit => self.cancel_row_edit(),
            Action::InsertRow(tab) => {
                self.open_row_editor(tab, 0, true);
                if self.row_editor.is_some() {
                    ui.open_dialog("row-editor");
                }
            }
            Action::DuplicateRow(tab, row) => {
                self.duplicate_row(tab, row);
                if self.row_editor.is_some() {
                    ui.open_dialog("row-editor");
                }
            }
            Action::SubmitRow => self.submit_row_editor(),
            Action::AskDeleteRows(tab) => self.confirm = Some(Confirm::DeleteRows(tab)),
            Action::Confirmed(confirm) => self.confirm_action(confirm),
            Action::NewTable(conn, schema) => {
                self.designer = Some(TableDesigner {
                    conn,
                    schema,
                    name: String::new(),
                    table: None,
                    comment: String::new(),
                    original_comment: String::new(),
                    columns: vec![ColumnDraft::new(0)],
                    original: Vec::new(),
                    error: None,
                    notice: None,
                });
                ui.open_dialog("table-designer");
            }
            Action::OpenTableDesigner(conn, schema, table) => {
                self.open_table_designer(conn, schema, table);
                if self.designer.is_some() {
                    ui.open_dialog("table-designer");
                }
            }
            Action::SaveTableDesigner => self.save_table_designer(),
            Action::SaveNewTable => self.save_new_table(),
            Action::AskDropTable(conn, schema, table) => {
                self.confirm = Some(Confirm::DropTable {
                    conn,
                    schema,
                    table,
                });
            }
            Action::AskTruncateTable(conn, schema, table) => {
                self.confirm = Some(Confirm::TruncateTable {
                    conn,
                    schema,
                    table,
                });
            }
            Action::AskDropColumn(conn, schema, table, column) => {
                self.confirm = Some(Confirm::DropColumn {
                    conn,
                    schema,
                    table,
                    column,
                });
            }
            Action::OpenAddColumn(conn, schema, table) => {
                self.column_editor = Some(ColumnEditor {
                    conn,
                    schema,
                    table,
                    draft: ColumnDraft::new(0),
                    error: None,
                });
                ui.open_dialog("add-column");
            }
            Action::SaveAddColumn => self.save_add_column(),
            Action::OpenRenameTable(conn, schema, table) => {
                self.rename = Some(RenameTable {
                    conn,
                    schema,
                    table: table.clone(),
                    name: table,
                    error: None,
                });
                ui.open_dialog("rename-table");
            }
            Action::SaveRenameTable => self.save_rename_table(),
            Action::ShowDdl(conn, schema, table) => {
                let view = self
                    .connections
                    .iter()
                    .find(|c| c.cfg.id == conn)
                    .and_then(|c| c.tables.get(&schema))
                    .and_then(|tables| tables.iter().find(|entry| entry.name == table))
                    .is_some_and(|entry| entry.is_view);
                if let Some(state) = self.connections.iter_mut().find(|c| c.cfg.id == conn) {
                    if state.status.is_ready() {
                        state.send(Request::Ddl {
                            schema,
                            table,
                            view,
                        });
                        self.status = String::from("正在读取建表语句…");
                    } else {
                        self.status = String::from("连接尚未就绪");
                    }
                }
            }
            Action::ShowIndexes(conn, schema, table) => {
                self.index_dialog = Some(IndexDialog {
                    conn,
                    schema: schema.clone(),
                    table: table.clone(),
                    loading: true,
                    indexes: Vec::new(),
                    foreign_keys: Vec::new(),
                    name: String::new(),
                    columns: String::new(),
                    unique: false,
                    fk_name: String::new(),
                    fk_columns: String::new(),
                    fk_ref_table: String::new(),
                    fk_ref_columns: String::new(),
                    error: None,
                });
                self.load_indexes(conn, schema, table);
                ui.open_dialog("indexes");
            }
            Action::ReloadIndexes => {
                if let Some((conn, schema, table)) = self
                    .index_dialog
                    .as_ref()
                    .map(|dialog| (dialog.conn, dialog.schema.clone(), dialog.table.clone()))
                {
                    self.load_indexes(conn, schema, table);
                }
            }
            Action::CreateIndex => self.create_index(),
            Action::AskDropIndex(conn, schema, table, name) => {
                self.confirm = Some(Confirm::DropIndex {
                    conn,
                    schema,
                    table,
                    name,
                });
            }
            Action::CreateForeignKey => self.create_foreign_key(),
            Action::AskDropForeignKey(conn, schema, table, name) => {
                self.confirm = Some(Confirm::DropForeignKey {
                    conn,
                    schema,
                    table,
                    name,
                });
            }
            Action::BeginTransaction(conn) => self.run_transaction(conn, TxAction::Begin),
            Action::CommitTransaction(conn) => self.run_transaction(conn, TxAction::Commit),
            Action::RollbackTransaction(conn) => self.run_transaction(conn, TxAction::Rollback),
            Action::NewView(conn, schema) => {
                self.view_draft = Some(ViewDraft {
                    conn,
                    schema,
                    original: None,
                    name: String::new(),
                    sql: String::new(),
                    error: None,
                });
                ui.open_dialog("view-editor");
            }
            Action::OpenViewEditor(conn, schema, view) => self.open_view_editor(conn, schema, view),
            Action::SaveView => self.save_view(),
            Action::AskDropView(conn, schema, view) => {
                self.confirm = Some(Confirm::DropView { conn, schema, view });
            }
            Action::ExportSchemaScript(conn, schema) => self.export_schema_script(conn, schema),
        }
    }

    /// 确认对话框通过后执行对应的破坏性操作。
    pub fn confirm_action(&mut self, confirm: Confirm) {
        match confirm {
            Confirm::DeleteConnection(id) => self.remove_connection(id),
            Confirm::DeleteGroup(id) => self.delete_group(id),
            Confirm::DropTable {
                conn,
                schema,
                table,
            } => self.drop_table(conn, schema, table),
            Confirm::TruncateTable {
                conn,
                schema,
                table,
            } => self.truncate_table(conn, schema, table),
            Confirm::DropColumn {
                conn,
                schema,
                table,
                column,
            } => self.drop_column(conn, schema, table, column),
            Confirm::DropIndex {
                conn,
                schema,
                table,
                name,
            } => self.drop_index(conn, schema, table, name),
            Confirm::DropForeignKey {
                conn,
                schema,
                table,
                name,
            } => self.drop_foreign_key(conn, schema, table, name),
            Confirm::DropView {
                conn,
                schema,
                view,
            } => self.drop_view(conn, schema, view),
            Confirm::DeleteRows(tab) => self.delete_rows(tab),
            Confirm::DropDatabase { conn, database } => self.drop_database(conn, database),
        }
    }

    fn save_connection(&mut self, connect: bool, ui: &mut Ui<'_>) {
        let mut draft = self.dialog.draft.clone();
        draft.name = draft.name.trim().to_string();
        if draft.name.is_empty() {
            self.dialog.error = Some(String::from("请填写连接名称"));
            return;
        }
        if draft.kind.is_file() {
            if draft.database.trim().is_empty() {
                self.dialog.error = Some(format!(
                    "请选择 {} 数据库文件",
                    draft.kind.label()
                ));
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
        let previous_keyring = self
            .connections
            .iter()
            .find(|c| c.cfg.id == draft.id)
            .is_some_and(|c| c.cfg.keyring);
        let mut keyring_fallback = false;
        if !draft.save_password {
            draft.keyring = false;
            if previous_keyring {
                storage::keyring_delete(draft.id);
            }
        } else if draft.keyring {
            if !draft.password.is_empty() {
                if !storage::keyring_store(draft.id, &draft.password) {
                    draft.keyring = false;
                    keyring_fallback = true;
                }
            } else if !previous_keyring {
                draft.keyring = false;
            }
        } else if previous_keyring {
            storage::keyring_delete(draft.id);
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
        self.status = if keyring_fallback {
            String::from("连接已保存，但系统密钥环不可用，密码改为明文保存")
        } else {
            String::from("连接已保存")
        };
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

/// SQL 词法片段，格式化时只关心这几类。
#[derive(Clone, Debug, PartialEq)]
enum SqlToken {
    Word(String),
    Literal(String),
    Comment(String),
    Punct(char),
    Op(String),
}

/// 把 SQL 拆成单词、字符串、注释和符号，空白全部丢弃。
fn tokenize_sql(sql: &str) -> Vec<SqlToken> {
    let chars: Vec<char> = sql.chars().collect();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        if ch.is_whitespace() {
            index += 1;
            continue;
        }
        if ch == '-' && chars.get(index + 1) == Some(&'-') || ch == '#' {
            let start = index;
            while index < chars.len() && chars[index] != '\n' {
                index += 1;
            }
            tokens.push(SqlToken::Comment(chars[start..index].iter().collect()));
            continue;
        }
        if ch == '/' && chars.get(index + 1) == Some(&'*') {
            let start = index;
            index += 2;
            while index < chars.len() {
                if chars[index] == '*' && chars.get(index + 1) == Some(&'/') {
                    index += 2;
                    break;
                }
                index += 1;
            }
            tokens.push(SqlToken::Comment(chars[start..index].iter().collect()));
            continue;
        }
        if matches!(ch, '\'' | '"' | '`' | '[') {
            let close = if ch == '[' { ']' } else { ch };
            let start = index;
            index += 1;
            while index < chars.len() {
                if chars[index] == close {
                    if chars.get(index + 1) == Some(&close) {
                        index += 2;
                        continue;
                    }
                    index += 1;
                    break;
                }
                if ch != '[' && chars[index] == '\\' && index + 1 < chars.len() {
                    index += 2;
                    continue;
                }
                index += 1;
            }
            tokens.push(SqlToken::Literal(chars[start..index].iter().collect()));
            continue;
        }
        if ch.is_alphanumeric() || ch == '_' || ch == '$' {
            let start = index;
            while index < chars.len()
                && (chars[index].is_alphanumeric() || chars[index] == '_' || chars[index] == '$')
            {
                index += 1;
            }
            tokens.push(SqlToken::Word(chars[start..index].iter().collect()));
            continue;
        }
        if matches!(
            ch,
            '<' | '>' | '=' | '!' | '~' | '+' | '-' | '*' | '/' | '%' | '|' | '&' | '^'
        ) {
            let start = index;
            while index < chars.len()
                && matches!(
                    chars[index],
                    '<' | '>' | '=' | '!' | '~' | '+' | '-' | '*' | '/' | '%' | '|' | '&' | '^'
                )
            {
                index += 1;
            }
            tokens.push(SqlToken::Op(chars[start..index].iter().collect()));
            continue;
        }
        tokens.push(SqlToken::Punct(ch));
        index += 1;
    }
    tokens
}

const SQL_CLAUSES: &[&str] = &[
    "SELECT", "FROM", "WHERE", "GROUP", "ORDER", "HAVING", "LIMIT", "OFFSET", "UNION",
    "EXCEPT", "INTERSECT", "RETURNING", "VALUES", "WITH", "INSERT", "UPDATE", "DELETE",
    "CREATE", "ALTER", "DROP", "TRUNCATE", "MERGE", "EXPLAIN", "SHOW", "DESCRIBE", "CALL",
    "GRANT", "REVOKE", "SET",
];

const SQL_KEYWORDS: &[&str] = &[
    "SELECT", "FROM", "WHERE", "GROUP", "ORDER", "BY", "HAVING", "LIMIT", "OFFSET", "UNION",
    "ALL", "EXCEPT", "INTERSECT", "RETURNING", "VALUES", "WITH", "INSERT", "INTO", "UPDATE",
    "DELETE", "CREATE", "ALTER", "DROP", "TRUNCATE", "MERGE", "EXPLAIN", "SHOW", "DESCRIBE",
    "CALL", "GRANT", "REVOKE", "SET", "TABLE", "VIEW", "INDEX", "JOIN", "LEFT", "RIGHT",
    "INNER", "FULL", "OUTER", "CROSS", "ON", "AS", "AND", "OR", "NOT", "NULL", "IS", "IN",
    "EXISTS", "BETWEEN", "LIKE", "ILIKE", "CASE", "WHEN", "THEN", "ELSE", "END", "DISTINCT",
    "ASC", "DESC", "TRUE", "FALSE", "PRIMARY", "KEY", "FOREIGN", "REFERENCES", "UNIQUE",
    "DEFAULT", "CHECK", "CONSTRAINT", "ADD", "COLUMN", "RENAME", "TO", "OVER", "PARTITION",
    "WINDOW", "USING", "NATURAL",
];

fn trim_space(out: &mut String) {
    while out.ends_with(' ') {
        out.pop();
    }
}

fn push_space(out: &mut String) {
    if let Some(last) = out.chars().last()
        && !last.is_whitespace()
        && !matches!(last, '(' | '.' | ':' | '@' | '?')
    {
        out.push(' ');
    }
}

fn indent_newline(out: &mut String, level: usize) {
    trim_space(out);
    if out.is_empty() {
        return;
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    for _ in 0..level {
        out.push_str("  ");
    }
}

/// 简单 SQL 美化：关键字大写、主要子句换行、SELECT 列表逐行。
pub fn format_sql(sql: &str) -> String {
    let tokens = tokenize_sql(sql);
    let mut out = String::new();
    let mut depth: i32 = 0;
    let mut clause = String::new();
    let mut prev_word: Option<String> = None;
    let mut index = 0;
    while index < tokens.len() {
        let next_upper = tokens.get(index + 1).and_then(|token| match token {
            SqlToken::Word(word) => Some(word.to_uppercase()),
            _ => None,
        });
        match &tokens[index] {
            SqlToken::Word(word) => {
                let upper = word.to_uppercase();
                let keyword = SQL_KEYWORDS.contains(&upper.as_str());
                let qualifier = matches!(
                    upper.as_str(),
                    "LEFT" | "RIGHT" | "INNER" | "FULL" | "CROSS"
                ) && matches!(next_upper.as_deref(), Some("JOIN") | Some("OUTER"));
                let outer = upper == "OUTER"
                    && matches!(prev_word.as_deref(), Some("LEFT" | "RIGHT" | "FULL"));
                let join = upper == "JOIN"
                    && matches!(
                        prev_word.as_deref(),
                        Some("LEFT" | "RIGHT" | "INNER" | "FULL" | "OUTER" | "CROSS")
                    );
                let list_clause = matches!(upper.as_str(), "GROUP" | "ORDER")
                    && next_upper.as_deref() != Some("BY");
                let start = depth == 0
                    && !outer
                    && !join
                    && ((SQL_CLAUSES.contains(&upper.as_str()) && !list_clause) || qualifier);
                if start {
                    indent_newline(&mut out, 0);
                    clause = upper.clone();
                } else {
                    push_space(&mut out);
                }
                if keyword {
                    out.push_str(&upper);
                } else {
                    out.push_str(word);
                }
                prev_word = Some(upper);
            }
            SqlToken::Literal(text) => {
                push_space(&mut out);
                out.push_str(text);
                prev_word = None;
            }
            SqlToken::Comment(text) => {
                if text.starts_with("--") || text.starts_with('#') {
                    push_space(&mut out);
                    out.push_str(text);
                    out.push('\n');
                } else {
                    push_space(&mut out);
                    out.push_str(text);
                    push_space(&mut out);
                }
                prev_word = None;
            }
            SqlToken::Op(op) => {
                push_space(&mut out);
                out.push_str(op);
                push_space(&mut out);
                prev_word = None;
            }
            SqlToken::Punct(ch) => match ch {
                ',' => {
                    trim_space(&mut out);
                    out.push(',');
                    if depth == 0 && matches!(clause.as_str(), "SELECT" | "GROUP" | "ORDER") {
                        indent_newline(&mut out, 1);
                    } else if tokens.get(index + 1) != Some(&SqlToken::Punct(')')) {
                        out.push(' ');
                    }
                    prev_word = None;
                }
                '(' => {
                    let spaced = matches!(
                        prev_word.as_deref(),
                        Some(
                            "IN" | "VALUES" | "EXISTS" | "OVER" | "PARTITION" | "AS" | "NOT"
                                | "AND" | "OR" | "ON" | "BY" | "FROM" | "WHERE" | "SELECT"
                                | "RETURNING" | "SET"
                        )
                    );
                    if spaced {
                        push_space(&mut out);
                    }
                    out.push('(');
                    depth += 1;
                    prev_word = None;
                }
                ')' => {
                    trim_space(&mut out);
                    out.push(')');
                    depth = (depth - 1).max(0);
                    prev_word = None;
                }
                ';' => {
                    trim_space(&mut out);
                    out.push(';');
                    clause.clear();
                    depth = 0;
                    if index + 1 < tokens.len() {
                        out.push_str("\n\n");
                    }
                    prev_word = None;
                }
                '.' => {
                    trim_space(&mut out);
                    out.push('.');
                    prev_word = None;
                }
                _ => {
                    out.push(*ch);
                    prev_word = None;
                }
            },
        }
        index += 1;
    }
    out.trim_end().to_string()
}

/// 连接配置里只存了密钥环标记时，从系统密钥环补齐密码。
fn load_keyring_password(cfg: &mut ConnectionConfig) {
    if cfg.save_password && cfg.keyring && cfg.password.is_empty() {
        match storage::keyring_load(cfg.id) {
            Some(password) => cfg.password = password,
            None => cfg.keyring = false,
        }
    }
}

/// 只读连接允许执行的语句：查询类。
fn is_query_sql(sql: &str) -> bool {
    let text = sql.trim();
    if text.is_empty() {
        return false;
    }
    let mut seen = false;
    for statement in text.split(';') {
        let first = first_keyword(statement);
        if first.is_empty() {
            continue;
        }
        seen = true;
        if !matches!(
            first.as_str(),
            "select" | "with" | "show" | "describe" | "desc" | "explain" | "pragma" | "values" | "table"
        ) {
            return false;
        }
    }
    seen
}

/// 跳过语句开头的注释与空白，取出第一个关键字。
fn first_keyword(statement: &str) -> String {
    let mut rest = statement.trim_start();
    loop {
        if let Some(tail) = rest.strip_prefix("--") {
            match tail.find('\n') {
                Some(index) => rest = tail[index + 1..].trim_start(),
                None => return String::new(),
            }
        } else if let Some(tail) = rest.strip_prefix("/*") {
            match tail.find("*/") {
                Some(index) => rest = tail[index + 2..].trim_start(),
                None => return String::new(),
            }
        } else {
            break;
        }
    }
    rest.split(|ch: char| ch.is_whitespace() || ch == '(')
        .find(|word| !word.is_empty())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// 结果集里某个单元格的值。
fn row_value(result: &QueryResult, row: usize, column: &str) -> Option<Option<String>> {
    let index = result.columns.iter().position(|item| item.name == column)?;
    Some(result.rows.get(row)?.get(index)?.clone())
}

/// 行内编辑缓冲对应的最终值；清空后的可空列写回 NULL。
fn cell_value(edit: &RowEdit, column: usize) -> Option<String> {
    if edit.nulls.get(column).copied().unwrap_or(false) {
        return None;
    }
    let text = edit.values.get(column).cloned().unwrap_or_default();
    if text.is_empty() && edit.columns.get(column).is_some_and(|info| info.nullable) {
        None
    } else {
        Some(text)
    }
}

/// 用主键定位一行的 WHERE 条件。
fn where_clause(kind: DbKind, identity: &[(String, String, Option<String>)]) -> String {
    if identity.is_empty() {
        return String::from("1 = 1");
    }
    identity
        .iter()
        .map(|(name, data_type, value)| {
            let column = db::quote_ident(kind, name);
            match value {
                Some(value) => format!("{column} = {}", sql_literal(data_type, Some(value))),
                None => format!("{column} IS NULL"),
            }
        })
        .collect::<Vec<_>>()
        .join(" AND ")
}

/// 数据库是否支持原生表和字段备注。
pub fn supports_comments(kind: DbKind) -> bool {
    kind.driver() != DbDriver::Sqlite
}

/// 数据库是否支持显式事务。
pub fn supports_transactions(kind: DbKind) -> bool {
    kind.driver() != DbDriver::ClickHouse
}

/// 数据库是否支持通过 ALTER TABLE 增删外键。
pub fn supports_foreign_keys(kind: DbKind) -> bool {
    matches!(
        kind.driver(),
        DbDriver::MySql | DbDriver::Postgres | DbDriver::SqlServer
    )
}

/// 逗号分隔的名称列表。
fn split_names(text: &str) -> Vec<String> {
    text.split(',')
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
        .collect()
}

/// 生成新建或修改视图的语句。
pub fn view_statements(
    kind: DbKind,
    schema: &str,
    name: &str,
    original: Option<&str>,
    select: &str,
) -> Result<Vec<String>, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(String::from("请填写视图名称"));
    }
    let select = select.trim().trim_end_matches(';').trim();
    if select.is_empty() {
        return Err(String::from("请填写视图的 SELECT 定义"));
    }
    let object = db::object_name(kind, schema, name);
    let mut statements = Vec::new();
    match original.map(str::trim).filter(|old| !old.is_empty()) {
        // 视图改名时先删掉旧的，再按新名字建。
        Some(old) if old != name => {
            statements.push(format!(
                "DROP VIEW {}",
                db::object_name(kind, schema, old)
            ));
            statements.push(format!("CREATE VIEW {object} AS\n{select}"));
        }
        Some(_) => match kind.driver() {
            // SQLite 不能在原视图上直接替换定义。
            DbDriver::Sqlite => {
                statements.push(format!("DROP VIEW IF EXISTS {object}"));
                statements.push(format!("CREATE VIEW {object} AS\n{select}"));
            }
            DbDriver::SqlServer => {
                statements.push(format!("CREATE OR ALTER VIEW {object} AS\n{select}"));
            }
            _ => statements.push(format!("CREATE OR REPLACE VIEW {object} AS\n{select}")),
        },
        None => statements.push(format!("CREATE VIEW {object} AS\n{select}")),
    }
    Ok(statements)
}

/// 删除视图。
pub fn drop_view_sql(kind: DbKind, schema: &str, view: &str) -> Result<String, String> {
    let view = view.trim();
    if view.is_empty() {
        return Err(String::from("视图名称为空"));
    }
    Ok(format!("DROP VIEW {}", db::object_name(kind, schema, view)))
}

/// 生成创建外键的语句。
pub fn create_foreign_key_sql(
    kind: DbKind,
    schema: &str,
    table: &str,
    name: &str,
    columns: &[String],
    ref_table: &str,
    ref_columns: &[String],
) -> Result<String, String> {
    if !supports_foreign_keys(kind) {
        return Err(String::from(
            "SQLite / DuckDB / ClickHouse 不支持用 ALTER TABLE 新增外键",
        ));
    }
    let name = name.trim();
    if name.is_empty() {
        return Err(String::from("请填写外键名称"));
    }
    let ref_table = ref_table.trim();
    if ref_table.is_empty() {
        return Err(String::from("请填写引用的表"));
    }
    if columns.is_empty() || ref_columns.is_empty() {
        return Err(String::from("请填写本表列与引用列，多个列用逗号分隔"));
    }
    if columns.len() != ref_columns.len() {
        return Err(String::from("本表列与引用列的数量必须一致"));
    }
    let quoted_columns = columns
        .iter()
        .map(|column| db::quote_ident(kind, column.trim()))
        .collect::<Vec<_>>()
        .join(", ");
    let quoted_refs = ref_columns
        .iter()
        .map(|column| db::quote_ident(kind, column.trim()))
        .collect::<Vec<_>>()
        .join(", ");
    Ok(format!(
        "ALTER TABLE {} ADD CONSTRAINT {} FOREIGN KEY ({quoted_columns}) \
         REFERENCES {} ({quoted_refs})",
        db::object_name(kind, schema, table),
        db::quote_ident(kind, name),
        db::object_name(kind, schema, ref_table)
    ))
}

/// 生成删除外键的语句。
pub fn drop_foreign_key_sql(
    kind: DbKind,
    schema: &str,
    table: &str,
    name: &str,
) -> Result<String, String> {
    if !supports_foreign_keys(kind) {
        return Err(String::from(
            "SQLite / DuckDB / ClickHouse 不支持删除外键约束",
        ));
    }
    let name = name.trim();
    if name.is_empty() {
        return Err(String::from("外键名称为空"));
    }
    let object = db::object_name(kind, schema, table);
    let quoted = db::quote_ident(kind, name);
    Ok(match kind.driver() {
        DbDriver::MySql => format!("ALTER TABLE {object} DROP FOREIGN KEY {quoted}"),
        _ => format!("ALTER TABLE {object} DROP CONSTRAINT {quoted}"),
    })
}

fn inline_comments(kind: DbKind) -> bool {
    matches!(kind.driver(), DbDriver::MySql | DbDriver::ClickHouse)
}

fn append_inline_column_comment(kind: DbKind, sql: &mut String, comment: &str) {
    if inline_comments(kind) && !comment.trim().is_empty() {
        sql.push_str(&format!(" COMMENT {}", db::sql_str(comment.trim())));
    }
}

/// 生成建表及备注语句。执行与界面预览共用同一套逻辑。
pub fn create_table_statements(
    kind: DbKind,
    schema: &str,
    name: &str,
    table_comment: &str,
    columns: &[ColumnDraft],
) -> Result<Vec<String>, String> {
    let name = name.trim();
    let mut statements = vec![create_table_sql(
        kind,
        schema,
        name,
        table_comment,
        columns,
    )?];
    if !inline_comments(kind) {
        if let Some(sql) = table_comment_sql(kind, schema, name, "", table_comment) {
            statements.push(sql);
        }
        for column in columns {
            if let Some(sql) = column_comment_sql(
                kind,
                schema,
                name,
                column.name.trim(),
                None,
                &column.comment,
            ) {
                statements.push(sql);
            }
        }
    }
    Ok(statements)
}

/// 生成建表语句；MySQL / ClickHouse 的备注直接写在 CREATE TABLE 中。
pub fn create_table_sql(
    kind: DbKind,
    schema: &str,
    name: &str,
    table_comment: &str,
    columns: &[ColumnDraft],
) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(String::from("请填写表名"));
    }
    if columns.is_empty() {
        return Err(String::from("至少要有一列"));
    }
    let mut parts = Vec::with_capacity(columns.len() + 1);
    let mut seen = std::collections::HashSet::new();
    let primary_count = columns.iter().filter(|column| column.primary_key).count();
    for column in columns {
        let column_name = column.name.trim();
        if column_name.is_empty() {
            return Err(String::from("列名不能为空"));
        }
        if !seen.insert(column_name.to_lowercase()) {
            return Err(format!("列名「{column_name}」重复"));
        }
        if column.data_type.trim().is_empty() {
            return Err(format!("列「{column_name}」缺少类型"));
        }
        let mut part = format!(
            "{} {}",
            db::quote_ident(kind, column_name),
            dialect_type(kind, column.data_type.trim())
        );
        // 单列主键保留行内写法；多列主键在末尾生成表级约束。
        if column.primary_key && primary_count == 1 {
            part.push_str(" PRIMARY KEY");
        }
        // 主键必须非空，SQLite 的复合主键也不会自动补上这一限制。
        if column.not_null || column.primary_key {
            part.push_str(" NOT NULL");
        }
        if !column.default.trim().is_empty() {
            part.push_str(&format!(" DEFAULT {}", column.default.trim()));
        }
        append_inline_column_comment(kind, &mut part, &column.comment);
        parts.push(part);
    }
    if primary_count > 1 {
        let primary_columns = columns
            .iter()
            .filter(|column| column.primary_key)
            .map(|column| db::quote_ident(kind, column.name.trim()))
            .collect::<Vec<_>>()
            .join(", ");
        parts.push(format!("PRIMARY KEY ({primary_columns})"));
    }
    let object = db::object_name(kind, schema, name);
    let mut sql = format!(
        "CREATE TABLE {object} (\n    {}\n)",
        parts.join(",\n    ")
    );
    if !table_comment.trim().is_empty() {
        match kind.driver() {
            DbDriver::MySql => sql.push_str(&format!(
                " COMMENT = {}",
                db::sql_str(table_comment.trim())
            )),
            DbDriver::ClickHouse => {
                sql.push_str(&format!(" COMMENT {}", db::sql_str(table_comment.trim())))
            }
            _ => {}
        }
    }
    Ok(sql)
}

/// 已有表的备注变更；空备注表示清除。
fn table_comment_sql(
    kind: DbKind,
    schema: &str,
    table: &str,
    original: &str,
    comment: &str,
) -> Option<String> {
    let original = original.trim();
    let comment = comment.trim();
    if original == comment {
        return None;
    }
    let object = db::object_name(kind, schema, table);
    match kind.driver() {
        DbDriver::Sqlite => None,
        DbDriver::MySql => Some(format!(
            "ALTER TABLE {object} COMMENT = {}",
            db::sql_str(comment)
        )),
        DbDriver::ClickHouse => Some(format!(
            "ALTER TABLE {object} MODIFY COMMENT {}",
            db::sql_str(comment)
        )),
        DbDriver::Postgres | DbDriver::DuckDb => Some(format!(
            "COMMENT ON TABLE {object} IS {}",
            if comment.is_empty() {
                String::from("NULL")
            } else {
                db::sql_str(comment)
            }
        )),
        DbDriver::SqlServer => {
            sqlserver_extended_property_sql(schema, table, None, original, comment)
        }
    }
}

/// 新增或已有字段的备注变更；MySQL 由 MODIFY COLUMN 统一处理。
fn column_comment_sql(
    kind: DbKind,
    schema: &str,
    table: &str,
    column: &str,
    original: Option<&str>,
    comment: &str,
) -> Option<String> {
    let original = original.unwrap_or("").trim();
    let comment = comment.trim();
    if original == comment {
        return None;
    }
    let object = db::object_name(kind, schema, table);
    let column_name = db::quote_ident(kind, column);
    match kind.driver() {
        DbDriver::Sqlite | DbDriver::MySql => None,
        DbDriver::ClickHouse => Some(format!(
            "ALTER TABLE {object} COMMENT COLUMN {column_name} {}",
            db::sql_str(comment)
        )),
        DbDriver::Postgres | DbDriver::DuckDb => Some(format!(
            "COMMENT ON COLUMN {object}.{column_name} IS {}",
            if comment.is_empty() {
                String::from("NULL")
            } else {
                db::sql_str(comment)
            }
        )),
        DbDriver::SqlServer => sqlserver_extended_property_sql(
            schema,
            table,
            Some(column),
            original,
            comment,
        ),
    }
}

/// SQL Server 使用 MS_Description 扩展属性保存备注。
fn sqlserver_extended_property_sql(
    schema: &str,
    table: &str,
    column: Option<&str>,
    original: &str,
    comment: &str,
) -> Option<String> {
    let operation = if comment.is_empty() {
        "drop"
    } else if original.is_empty() {
        "add"
    } else {
        "update"
    };
    let database = db::quote_ident(DbKind::SqlServer, schema);
    let mut sql = format!(
        "EXEC {database}.sys.sp_{operation}extendedproperty @name = N'MS_Description'"
    );
    if operation != "drop" {
        sql.push_str(&format!(", @value = N{}", db::sql_str(comment)));
    }
    sql.push_str(&format!(
        ", @level0type = N'SCHEMA', @level0name = N'dbo', @level1type = N'TABLE', @level1name = N{}",
        db::sql_str(table)
    ));
    if let Some(column) = column {
        sql.push_str(&format!(
            ", @level2type = N'COLUMN', @level2name = N{}",
            db::sql_str(column)
        ));
    }
    Some(sql)
}

/// 生成创建索引的语句。
pub fn create_index_sql(
    kind: DbKind,
    schema: &str,
    table: &str,
    name: &str,
    columns: &[String],
    unique: bool,
) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(String::from("请填写索引名称"));
    }
    if columns.is_empty() {
        return Err(String::from("请填写要索引的列，多个列用逗号分隔"));
    }
    if columns.iter().any(|column| column.trim().is_empty()) {
        return Err(String::from("索引列不能为空"));
    }
    if kind.driver() == DbDriver::ClickHouse {
        return Err(String::from(
            "ClickHouse 的索引需要指定类型与粒度，请在 SQL 编辑器里手动创建",
        ));
    }
    let prefix = if unique {
        "CREATE UNIQUE INDEX"
    } else {
        "CREATE INDEX"
    };
    let columns: Vec<String> = columns
        .iter()
        .map(|column| db::quote_ident(kind, column.trim()))
        .collect();
    Ok(format!(
        "{prefix} {} ON {} ({})",
        db::quote_ident(kind, name),
        db::object_name(kind, schema, table),
        columns.join(", ")
    ))
}

/// 生成删除索引的语句。
pub fn drop_index_sql(
    kind: DbKind,
    schema: &str,
    table: &str,
    name: &str,
) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(String::from("索引名称为空"));
    }
    let quoted = db::quote_ident(kind, name);
    Ok(match kind.driver() {
        DbDriver::MySql => format!(
            "ALTER TABLE {} DROP INDEX {quoted}",
            db::object_name(kind, schema, table)
        ),
        DbDriver::SqlServer => format!(
            "DROP INDEX {quoted} ON {}",
            db::object_name(kind, schema, table)
        ),
        DbDriver::ClickHouse => format!(
            "ALTER TABLE {} DROP INDEX {quoted}",
            db::object_name(kind, schema, table)
        ),
        DbDriver::Postgres | DbDriver::DuckDb
            if !schema.is_empty() && !(kind.is_file() && schema == "main") =>
        {
            format!("DROP INDEX {}.{quoted}", db::quote_ident(kind, schema))
        }
        _ => format!("DROP INDEX {quoted}"),
    })
}

/// 添加一列的 ALTER 语句。
fn add_column_sql(kind: DbKind, object: &str, draft: &ColumnDraft) -> String {
    let mut sql = format!(
        "ALTER TABLE {object} ADD COLUMN {} {}",
        db::quote_ident(kind, draft.name.trim()),
        dialect_type(kind, &draft.data_type)
    );
    if draft.not_null {
        sql.push_str(" NOT NULL");
    }
    if !draft.default.trim().is_empty() {
        sql.push_str(&format!(" DEFAULT {}", draft.default.trim()));
    }
    append_inline_column_comment(kind, &mut sql, &draft.comment);
    sql
}

/// 把文本值写成 SQL 字面量，NULL 保持为 NULL。
fn sql_literal(data_type: &str, value: Option<&str>) -> String {
    let Some(value) = value else {
        return String::from("NULL");
    };
    let kind = data_type.to_ascii_lowercase();
    if kind.contains("bool") {
        match value.trim().to_ascii_lowercase().as_str() {
            "t" | "true" | "1" => return String::from("TRUE"),
            "f" | "false" | "0" => return String::from("FALSE"),
            _ => {}
        }
    }
    if is_numeric_type(&kind) {
        let trimmed = value.trim();
        if !trimmed.is_empty() && trimmed.parse::<f64>().is_ok() {
            return trimmed.to_string();
        }
    }
    db::sql_str(value)
}

fn is_numeric_type(data_type: &str) -> bool {
    let data_type = data_type.to_ascii_lowercase();
    [
        "int", "real", "double", "float", "decimal", "numeric", "serial",
    ]
    .iter()
    .any(|needle| data_type.contains(needle))
}

fn is_integer_type(data_type: &str) -> bool {
    let data_type = data_type.to_ascii_lowercase();
    data_type.contains("int") || data_type.contains("serial")
}

/// 各数据库对列类型的等价写法。
fn dialect_type(kind: DbKind, data_type: &str) -> String {
    match (kind.driver(), data_type) {
        (DbDriver::Postgres, "DOUBLE") => String::from("DOUBLE PRECISION"),
        (DbDriver::Postgres, "BLOB") => String::from("BYTEA"),
        (DbDriver::Sqlite, "BOOLEAN") => String::from("INTEGER"),
        (DbDriver::Postgres, "DATETIME") => String::from("TIMESTAMP"),
        (DbDriver::MySql, "BOOLEAN") => String::from("TINYINT(1)"),
        _ => data_type.to_string(),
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

/// 导出为 JSON 数组，每个对象使用列名做键。逐行写出，避免整表常驻内存。
fn write_json(path: &std::path::Path, result: &QueryResult) -> Result<(), String> {
    use std::io::Write;
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut writer = std::io::BufWriter::new(file);
    writer.write_all(b"[\n").map_err(|e| e.to_string())?;
    for (index, row) in result.rows.iter().enumerate() {
        if index > 0 {
            writer.write_all(b",\n").map_err(|e| e.to_string())?;
        }
        let mut object = serde_json::Map::new();
        for (column_index, column) in result.columns.iter().enumerate() {
            let value = row
                .get(column_index)
                .and_then(|cell| cell.as_deref())
                .map(|cell| serde_json::Value::String(cell.to_string()))
                .unwrap_or(serde_json::Value::Null);
            object.insert(column.name.clone(), value);
        }
        let text = serde_json::to_string(&serde_json::Value::Object(object))
            .map_err(|e| e.to_string())?;
        writer.write_all(b"  ").map_err(|e| e.to_string())?;
        writer
            .write_all(text.as_bytes())
            .map_err(|e| e.to_string())?;
    }
    if result.rows.is_empty() {
        writer.write_all(b"]\n").map_err(|e| e.to_string())?;
    } else {
        writer.write_all(b"\n]\n").map_err(|e| e.to_string())?;
    }
    writer.flush().map_err(|e| e.to_string())
}

/// 导出为 INSERT 语句，方便搬到别的库执行。
fn write_sql(
    path: &std::path::Path,
    table: &str,
    result: &QueryResult,
) -> Result<(), String> {
    use std::io::Write;
    let columns: Vec<String> = result
        .columns
        .iter()
        .map(|column| format!("\"{}\"", column.name.replace('"', "\"\"")))
        .collect();
    let mut file = std::io::BufWriter::new(
        std::fs::File::create(path).map_err(|error| error.to_string())?,
    );
    writeln!(file, "-- 由 RustDB Studio 导出").map_err(|e| e.to_string())?;
    for row in &result.rows {
        let values: Vec<String> = row
            .iter()
            .map(|cell| match cell {
                None => String::from("NULL"),
                Some(text) => format!("'{}'", text.replace('\'', "''")),
            })
            .collect();
        writeln!(
            file,
            "INSERT INTO \"{}\" ({}) VALUES ({});",
            table.replace('"', "\"\""),
            columns.join(", "),
            values.join(", ")
        )
        .map_err(|e| e.to_string())?;
    }
    file.flush().map_err(|e| e.to_string())
}

/// SQL / JSON 导入需要整份读入内存，超过这个大小直接拒绝，避免 OOM。
const MAX_TEXT_IMPORT: u64 = 64 * 1024 * 1024;
/// 单次导入的最大数据行数。
const MAX_IMPORT_ROWS: usize = 50_000;

/// 边读边解析的 CSV 读取器，支持引号、转义引号与字段内换行。
///
/// 内部按 64KB 块读取，未解析完的字节留在缓冲区里，跨块的状态也保留，
/// 因此不会把整份文件读进内存。
struct CsvReader<R: std::io::Read> {
    reader: R,
    buffer: Vec<u8>,
    offset: usize,
    row: Vec<String>,
    field: Vec<u8>,
    quoted: bool,
    after_quote: bool,
    started: bool,
}

impl<R: std::io::Read> CsvReader<R> {
    fn new(reader: R) -> CsvReader<R> {
        CsvReader {
            reader,
            buffer: Vec::new(),
            offset: 0,
            row: Vec::new(),
            field: Vec::new(),
            quoted: false,
            after_quote: false,
            started: false,
        }
    }

    fn next_row(&mut self) -> std::io::Result<Option<Vec<String>>> {
        loop {
            if self.offset >= self.buffer.len() {
                let mut chunk = [0u8; 64 * 1024];
                let read = self.reader.read(&mut chunk)?;
                if read == 0 {
                    if !self.started {
                        return Ok(None);
                    }
                    self.finish_field();
                    self.started = false;
                    return Ok(Some(std::mem::take(&mut self.row)));
                }
                self.buffer.clear();
                self.buffer.extend_from_slice(&chunk[..read]);
                self.offset = 0;
            }
            let byte = self.buffer[self.offset];
            self.offset += 1;
            self.started = true;
            if self.quoted && self.after_quote {
                if byte == b'"' {
                    // "" 表示一个字面引号
                    self.field.push(b'"');
                    self.after_quote = false;
                    continue;
                }
                // 引号结束，当前字节回到普通状态处理（例如逗号或换行）
                self.quoted = false;
                self.after_quote = false;
            } else if self.quoted {
                if byte == b'"' {
                    self.after_quote = true;
                } else {
                    self.field.push(byte);
                }
                continue;
            }
            match byte {
                b'"' if self.field.is_empty() => self.quoted = true,
                b',' => self.finish_field(),
                b'\r' => {}
                b'\n' => {
                    self.finish_field();
                    self.started = false;
                    return Ok(Some(std::mem::take(&mut self.row)));
                }
                other => self.field.push(other),
            }
        }
    }

    fn finish_field(&mut self) {
        let field = std::mem::take(&mut self.field);
        self.row
            .push(String::from_utf8_lossy(&field).into_owned());
    }
}

/// 流式读取 CSV 文件，只保留表头和数据行，不再把整份文本读进内存。
fn read_csv_rows(
    path: &std::path::Path,
) -> Result<(Vec<String>, Vec<Vec<String>>), String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file =
        std::fs::File::open(path).map_err(|error| format!("读取文件失败：{error}"))?;
    // 跳过 UTF-8 BOM
    let mut head = [0u8; 3];
    let read = file.read(&mut head).map_err(|error| error.to_string())?;
    if !(read == 3 && head == [0xEF, 0xBB, 0xBF]) {
        file.seek(SeekFrom::Start(0))
            .map_err(|error| error.to_string())?;
    }
    let mut reader = CsvReader::new(std::io::BufReader::new(file));
    let mut header: Option<Vec<String>> = None;
    let mut rows: Vec<Vec<String>> = Vec::new();
    while let Some(row) = reader
        .next_row()
        .map_err(|error| format!("读取文件失败：{error}"))?
    {
        if row.iter().all(|cell| cell.trim().is_empty()) {
            continue;
        }
        if header.is_none() {
            header = Some(row);
            continue;
        }
        rows.push(row);
        if rows.len() > MAX_IMPORT_ROWS {
            return Err(format!("数据行超过 {MAX_IMPORT_ROWS} 行，请拆分后再导入"));
        }
    }
    let header = header.ok_or_else(|| String::from("CSV 至少需要表头行和一行数据"))?;
    if rows.is_empty() {
        return Err(String::from("CSV 至少需要表头行和一行数据"));
    }
    Ok((header, rows))
}

/// 把 JSON 对象数组转成表头 + 数据行。
fn json_table(text: &str) -> Option<(Vec<String>, Vec<Vec<String>>)> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let array = value.as_array()?;
    let mut header: Vec<String> = Vec::new();
    for item in array {
        if let Some(object) = item.as_object() {
            for key in object.keys() {
                if !header.contains(key) {
                    header.push(key.clone());
                }
            }
        }
    }
    if header.is_empty() {
        return None;
    }
    let rows = array
        .iter()
        .map(|item| {
            header
                .iter()
                .map(|key| {
                    item.get(key)
                        .map(json_cell_text)
                        .flatten()
                        .unwrap_or_default()
                })
                .collect()
        })
        .collect();
    Some((header, rows))
}

fn json_cell_text(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::Null => None,
        serde_json::Value::String(text) => Some(text.clone()),
        other => Some(other.to_string()),
    }
}

#[cfg(test)]
mod designer_tests {
    use super::{
        column_comment_sql, create_table_sql, create_table_statements, table_comment_sql,
    };
    use crate::model::{ColumnDraft, DbKind};

    fn column(name: &str, primary_key: bool, not_null: bool) -> ColumnDraft {
        ColumnDraft {
            name: name.to_string(),
            data_type: String::from("BIGINT"),
            custom_type: false,
            primary_key,
            not_null,
            default: String::new(),
            comment: String::new(),
            original_name: None,
        }
    }

    #[test]
    fn composite_primary_key_uses_one_table_constraint() {
        let sql = create_table_sql(
            DbKind::Postgres,
            "public",
            "memberships",
            "",
            &[
                column("tenant_id", true, false),
                column("user_id", true, false),
                column("role", false, true),
            ],
        )
        .unwrap();
        assert_eq!(
            sql,
            "CREATE TABLE \"public\".\"memberships\" (\n    \"tenant_id\" BIGINT NOT NULL,\n    \"user_id\" BIGINT NOT NULL,\n    \"role\" BIGINT NOT NULL,\n    PRIMARY KEY (\"tenant_id\", \"user_id\")\n)"
        );
        assert_eq!(sql.matches("PRIMARY KEY").count(), 1);
    }

    #[test]
    fn single_primary_key_stays_inline() {
        let sql = create_table_sql(
            DbKind::Sqlite,
            "main",
            "notes",
            "",
            &[column("id", true, false), column("folder_id", false, false)],
        )
        .unwrap();
        assert!(sql.contains("\"id\" BIGINT PRIMARY KEY NOT NULL"));
        assert_eq!(sql.matches("PRIMARY KEY").count(), 1);
    }

    #[test]
    fn duplicate_column_names_are_rejected() {
        let error = create_table_sql(
            DbKind::Sqlite,
            "main",
            "bad_table",
            "",
            &[column("id", true, false), column("ID", false, false)],
        )
        .unwrap_err();
        assert!(error.contains("重复"));
    }

    #[test]
    fn sqlite_composite_primary_key_is_enforced() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        let sql = create_table_sql(
            DbKind::Sqlite,
            "main",
            "memberships",
            "",
            &[
                column("tenant_id", true, false),
                column("user_id", true, false),
            ],
        )
        .unwrap();
        conn.execute_batch(&sql).unwrap();
        conn.execute("INSERT INTO memberships VALUES (1, 1)", [])
            .unwrap();
        assert!(conn.execute("INSERT INTO memberships VALUES (1, 1)", []).is_err());
        conn.execute("INSERT INTO memberships VALUES (1, 2)", [])
            .unwrap();
        assert!(conn.execute("INSERT INTO memberships VALUES (1, NULL)", []).is_err());
    }

    #[test]
    fn mysql_create_inlines_and_escapes_comments() {
        let mut id = column("tenant_id", true, false);
        id.comment = String::from("租户's");
        let statements = create_table_statements(
            DbKind::MySql,
            "app",
            "memberships",
            "成员's",
            &[id],
        )
        .unwrap();
        assert_eq!(statements.len(), 1);
        assert!(statements[0].contains("`tenant_id` BIGINT PRIMARY KEY NOT NULL COMMENT '租户''s'"));
        assert!(statements[0].ends_with("COMMENT = '成员''s'"));
    }

    #[test]
    fn postgres_create_adds_table_and_column_comments() {
        let mut id = column("tenant_id", true, false);
        id.comment = String::from("租户'编号");
        let statements = create_table_statements(
            DbKind::Postgres,
            "public",
            "memberships",
            "成员'表",
            &[id, column("role", false, true)],
        )
        .unwrap();
        assert_eq!(statements.len(), 3);
        assert_eq!(
            statements[1],
            "COMMENT ON TABLE \"public\".\"memberships\" IS '成员''表'"
        );
        assert_eq!(
            statements[2],
            "COMMENT ON COLUMN \"public\".\"memberships\".\"tenant_id\" IS '租户''编号'"
        );
    }

    #[test]
    fn comments_can_be_updated_and_cleared() {
        assert_eq!(
            table_comment_sql(DbKind::Postgres, "public", "notes", "旧备注", "").unwrap(),
            "COMMENT ON TABLE \"public\".\"notes\" IS NULL"
        );
        assert_eq!(
            column_comment_sql(
                DbKind::ClickHouse,
                "app",
                "notes",
                "id",
                Some("旧备注"),
                "",
            )
            .unwrap(),
            "ALTER TABLE `app`.`notes` COMMENT COLUMN `id` ''"
        );
        let added = table_comment_sql(DbKind::SqlServer, "app", "notes", "", "表备注").unwrap();
        assert!(added.contains("sp_addextendedproperty"));
        assert!(added.contains("@value = N'表备注'"));
        let updated = column_comment_sql(
            DbKind::SqlServer,
            "app",
            "notes",
            "id",
            Some("旧备注"),
            "新备注",
        )
        .unwrap();
        assert!(updated.contains("sp_updateextendedproperty"));
        assert!(updated.contains("@level2name = N'id'"));
        let dropped = table_comment_sql(DbKind::SqlServer, "app", "notes", "旧备注", "").unwrap();
        assert!(dropped.contains("sp_dropextendedproperty"));
        assert!(!dropped.contains("@value"));
    }

    #[test]
    fn duckdb_comments_round_trip_and_clear() {
        let mut id = column("id", true, false);
        id.comment = String::from("字段备注");
        let statements =
            create_table_statements(DbKind::DuckDb, "main", "documented", "表备注", &[id])
                .unwrap();
        let conn = duckdb::Connection::open_in_memory().unwrap();
        for sql in statements {
            conn.execute_batch(&sql).unwrap();
        }
        let table_comment: String = conn
            .query_row(
                "SELECT comment FROM duckdb_tables() WHERE schema_name = 'main' AND table_name = 'documented'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let column_comment: String = conn
            .query_row(
                "SELECT comment FROM duckdb_columns() WHERE schema_name = 'main' AND table_name = 'documented' AND column_name = 'id'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(table_comment, "表备注");
        assert_eq!(column_comment, "字段备注");

        conn.execute_batch(
            &table_comment_sql(DbKind::DuckDb, "main", "documented", "表备注", "").unwrap(),
        )
        .unwrap();
        conn.execute_batch(
            &column_comment_sql(
                DbKind::DuckDb,
                "main",
                "documented",
                "id",
                Some("字段备注"),
                "",
            )
            .unwrap(),
        )
        .unwrap();
        let remaining: String = conn
            .query_row(
                "SELECT COALESCE(comment, '') FROM duckdb_tables() WHERE schema_name = 'main' AND table_name = 'documented'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let remaining_column: String = conn
            .query_row(
                "SELECT COALESCE(comment, '') FROM duckdb_columns() WHERE schema_name = 'main' AND table_name = 'documented' AND column_name = 'id'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(remaining.is_empty());
        assert!(remaining_column.is_empty());
    }
}

#[cfg(test)]
mod extra_ddl_tests {
    use super::{
        create_foreign_key_sql, drop_foreign_key_sql, drop_view_sql, supports_transactions,
        view_statements,
    };
    use crate::model::DbKind;

    #[test]
    fn view_statements_follow_dialect() {
        let create =
            view_statements(DbKind::Postgres, "public", "v_top", None, "SELECT * FROM t;")
                .unwrap();
        assert_eq!(
            create,
            vec![String::from("CREATE VIEW \"public\".\"v_top\" AS\nSELECT * FROM t")]
        );

        let replace =
            view_statements(DbKind::MySql, "app", "v_top", Some("v_top"), "SELECT 1").unwrap();
        assert_eq!(
            replace,
            vec![String::from(
                "CREATE OR REPLACE VIEW `app`.`v_top` AS\nSELECT 1"
            )]
        );

        let sqlite =
            view_statements(DbKind::Sqlite, "main", "v_top", Some("v_top"), "SELECT 1").unwrap();
        assert_eq!(sqlite.len(), 2);
        assert_eq!(sqlite[0], "DROP VIEW IF EXISTS \"v_top\"");
        assert!(sqlite[1].starts_with("CREATE VIEW \"v_top\" AS"));

        let renamed =
            view_statements(DbKind::Postgres, "public", "v_new", Some("v_old"), "SELECT 1")
                .unwrap();
        assert_eq!(renamed[0], "DROP VIEW \"public\".\"v_old\"");
        assert!(renamed[1].starts_with("CREATE VIEW \"public\".\"v_new\""));

        assert!(view_statements(DbKind::Postgres, "public", "v", None, "  ").is_err());
        assert!(view_statements(DbKind::Postgres, "public", "  ", None, "SELECT 1").is_err());
    }

    #[test]
    fn drop_view_uses_qualified_name() {
        assert_eq!(
            drop_view_sql(DbKind::SqlServer, "app", "v_top").unwrap(),
            "DROP VIEW [app].dbo.[v_top]"
        );
    }

    #[test]
    fn foreign_key_sql_matches_dialect_and_rejects_unsupported() {
        let columns = vec![String::from("pid")];
        let refs = vec![String::from("id")];
        let mysql = create_foreign_key_sql(
            DbKind::MySql,
            "app",
            "child",
            "fk_child",
            &columns,
            "parent",
            &refs,
        )
        .unwrap();
        assert_eq!(
            mysql,
            "ALTER TABLE `app`.`child` ADD CONSTRAINT `fk_child` \
             FOREIGN KEY (`pid`) REFERENCES `app`.`parent` (`id`)"
        );
        assert_eq!(
            drop_foreign_key_sql(DbKind::MySql, "app", "child", "fk_child").unwrap(),
            "ALTER TABLE `app`.`child` DROP FOREIGN KEY `fk_child`"
        );
        assert_eq!(
            drop_foreign_key_sql(DbKind::Postgres, "public", "child", "fk_child").unwrap(),
            "ALTER TABLE \"public\".\"child\" DROP CONSTRAINT \"fk_child\""
        );
        assert!(
            create_foreign_key_sql(
                DbKind::Sqlite,
                "main",
                "child",
                "fk_child",
                &columns,
                "parent",
                &refs
            )
            .is_err()
        );
        assert!(drop_foreign_key_sql(DbKind::DuckDb, "main", "child", "fk_child").is_err());
        assert!(!supports_transactions(DbKind::ClickHouse));
        assert!(supports_transactions(DbKind::Sqlite));
    }
}

#[cfg(test)]
mod format_tests {
    use super::format_sql;

    #[test]
    fn formats_clauses_and_keeps_literals() {
        let out = format_sql(
            "select id,name from users where name='a,b' and id>=1 order by id desc;",
        );
        assert_eq!(
            out,
            "SELECT id,\n  name\nFROM users\nWHERE name = 'a,b' AND id >= 1\nORDER BY id DESC;"
        );
    }

    #[test]
    fn keeps_comments_and_is_stable() {
        let sql = "select 1 -- note\nfrom t";
        let once = format_sql(sql);
        assert!(once.contains("-- note"));
        assert_eq!(format_sql(&once), once);
    }

    #[test]
    fn formats_join_and_parentheses() {
        let out = format_sql(
            "select count(*) from a left outer join b on a.id=b.id where x in (1,2);",
        );
        assert_eq!(
            out,
            "SELECT count(*)\nFROM a\nLEFT OUTER JOIN b ON a.id = b.id\nWHERE x IN (1, 2);"
        );
    }
}

#[cfg(test)]
mod csv_tests {
    use super::CsvReader;

    fn rows(text: &str) -> Vec<Vec<String>> {
        let mut reader = CsvReader::new(std::io::Cursor::new(text.as_bytes().to_vec()));
        let mut rows = Vec::new();
        while let Some(row) = reader.next_row().unwrap() {
            rows.push(row);
        }
        rows
    }

    #[test]
    fn plain_rows() {
        assert_eq!(rows("a,b\n1,2\n"), vec![vec!["a", "b"], vec!["1", "2"]]);
    }

    #[test]
    fn quoted_fields() {
        assert_eq!(
            rows("a,b\n\"x,y\",\"he said \"\"hi\"\"\"\n"),
            vec![vec!["a", "b"], vec!["x,y", "he said \"hi\""]]
        );
    }

    #[test]
    fn newline_inside_field() {
        assert_eq!(
            rows("a,b\n\"line1\nline2\",z\n"),
            vec![vec!["a", "b"], vec!["line1\nline2", "z"]]
        );
    }

    #[test]
    fn crlf_and_no_trailing_newline() {
        assert_eq!(rows("a,b\r\n1,2"), vec![vec!["a", "b"], vec!["1", "2"]]);
    }

    #[test]
    fn field_across_chunk_boundary() {
        let long = "x".repeat(70_000);
        let text = format!("a,b\n\"{long}\",2\n");
        let parsed = rows(&text);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[1][0].len(), 70_000);
        assert_eq!(parsed[1][1], "2");
    }

    #[test]
    fn json_export_is_valid() {
        use crate::model::{QueryResult, ResultColumn};
        let result = QueryResult {
            columns: vec![
                ResultColumn {
                    name: String::from("id"),
                },
                ResultColumn {
                    name: String::from("name"),
                },
            ],
            rows: vec![
                vec![Some(String::from("1")), None],
                vec![Some(String::from("2")), Some(String::from("张三"))],
            ],
            affected_rows: None,
            elapsed_ms: 0,
            truncated: false,
            notice: None,
        };
        let path = std::env::temp_dir().join("rustdb_json_export_test.json");
        super::write_json(&path, &result).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value[0]["id"], "1");
        assert!(value[0]["name"].is_null());
        assert_eq!(value[1]["name"], "张三");
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn json_export_empty_rows() {
        use crate::model::{QueryResult, ResultColumn};
        let result = QueryResult {
            columns: vec![ResultColumn {
                name: String::from("id"),
            }],
            rows: Vec::new(),
            affected_rows: None,
            elapsed_ms: 0,
            truncated: false,
            notice: None,
        };
        let path = std::env::temp_dir().join("rustdb_json_export_empty.json");
        super::write_json(&path, &result).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value.as_array().map(Vec::len), Some(0));
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn create_index_quotes_identifiers() {
        use crate::model::DbKind;
        let sql = super::create_index_sql(
            DbKind::Postgres,
            "public",
            "users",
            "idx_email",
            &[String::from("email")],
            true,
        )
        .unwrap();
        assert_eq!(
            sql,
            "CREATE UNIQUE INDEX \"idx_email\" ON \"public\".\"users\" (\"email\")"
        );
    }

    #[test]
    fn drop_index_uses_dialect() {
        use crate::model::DbKind;
        assert_eq!(
            super::drop_index_sql(DbKind::MySql, "app", "users", "idx_email").unwrap(),
            "ALTER TABLE `app`.`users` DROP INDEX `idx_email`"
        );
        assert_eq!(
            super::drop_index_sql(DbKind::Sqlite, "main", "users", "idx_email").unwrap(),
            "DROP INDEX \"idx_email\""
        );
    }

    #[test]
    fn clickhouse_index_create_is_rejected() {
        use crate::model::DbKind;
        assert!(
            super::create_index_sql(
                DbKind::ClickHouse,
                "default",
                "events",
                "idx",
                &[String::from("id")],
                false,
            )
            .is_err()
        );
    }
}

