//! 界面布局与组件。

use std::collections::{BTreeSet, HashSet};
use std::time::Duration;

use cpui::{
    Align, Appearance, FileDialog, IconName, Key, KeyCode, Place, Shortcut, Sort, Style, TableColumn,
    Ui,
};

use crate::app::{ConnDialog, ConnState, Studio};
use crate::model::*;

pub fn render(app: &mut Studio, ui: &mut Ui<'_>) {
    app.poll_events();
    app.enforce_timeouts();
    app.ensure_selection_metadata();

    if let Some(key) = app.pending_dialog.take() {
        ui.open_dialog(key);
    }

    if app.export_target.is_some() {
        if let Some(path) = ui
            .file_dialog_result("export")
            .and_then(|paths| paths.first())
            .cloned()
        {
            app.export_to(&path);
        } else if ui.file_dialog_outcome("export").is_some() {
            app.export_target = None;
            app.export_rows = None;
        }
    }

    if app.import_target.is_some() {
        if let Some(path) = ui
            .file_dialog_result("import")
            .and_then(|paths| paths.first())
            .cloned()
        {
            app.import_file(&path);
        } else if ui.file_dialog_outcome("import").is_some() {
            app.import_target = None;
        }
    }

    if app.conn_export_target {
        if let Some(path) = ui
            .file_dialog_result("conn-export-file")
            .and_then(|paths| paths.first())
            .cloned()
        {
            app.export_connections(&path);
        } else if ui.file_dialog_outcome("conn-export-file").is_some() {
            app.conn_export_target = false;
        }
    }

    if app.conn_import_target {
        if let Some(path) = ui
            .file_dialog_result("conn-import-file")
            .and_then(|paths| paths.first())
            .cloned()
        {
            app.import_connections(&path);
        } else if ui.file_dialog_outcome("conn-import-file").is_some() {
            app.conn_import_target = false;
        }
    }

    if app.schema_script.is_some()
        && let Some(path) = ui
            .file_dialog_result("schema-script-file")
            .and_then(|paths| paths.first())
            .cloned()
    {
        app.save_schema_script(&path);
    }

    let mut actions = Vec::new();
    shortcuts(ui, app, &mut actions);

    {
        let Studio {
            connections,
            tabs,
            active_tab,
            selected,
            expanded,
            filter,
            sidebar_width,
            inspector_width,
            show_inspector,
            debug_log,
            editor_height,
            dialog,
            groups,
            confirm,
            row_editor,
            row_edit,
            completion,
            completion_kick,
            designer,
            column_editor,
            rename,
            index_dialog,
            view_draft,
            schema_script,
            row_detail,
            group_edit,
            ddl,
            status,
            history,
            history_open,
            history_filter,
            sql_filter,
            appearance,
            copy,
            transfers,
            transfer_open,
            sql_folders,
            sql_snippets,
            sql_library_open,
            sql_draft,
            sidebar_tab,
            conn_export,
            create_db,
            server_info,
            ..
        } = app;

        ui.column().w_fill().h_fill().children(|ui| {
            title_bar(
                ui,
                connections,
                tabs,
                active_tab,
                show_inspector,
                appearance,
                *debug_log,
                &mut actions,
            );
            ui.separator();
            ui.resizable(sidebar_width)
                .min(200.0)
                .max(460.0)
                .min_rest(420.0)
                .first(|ui| {
                    sidebar(
                        ui,
                        connections,
                        groups,
                        selected,
                        expanded,
                        filter,
                        sql_folders,
                        sql_snippets,
                        sql_library_open,
                        history,
                        history_open,
                        history_filter,
                        sql_filter,
                        sidebar_tab,
                        &mut actions,
                    )
                })
                .second(|ui| {
                    workspace(
                        ui,
                        connections,
                        groups,
                        tabs,
                        active_tab,
                        selected,
                        show_inspector,
                        inspector_width,
                        editor_height,
                        row_edit,
                        completion,
                        completion_kick,
                        &mut actions,
                    )
                });
            status_bar(ui, status, connections, tabs, active_tab, &mut actions);
        });

        connection_dialog(ui, dialog, groups, &mut actions);
        confirm_dialog(ui, connections, confirm, &mut actions);
        row_editor_dialog(ui, row_editor, &mut actions);
        designer_dialog(ui, designer, connections, &mut actions);
        add_column_dialog(ui, column_editor, connections, &mut actions);
        rename_dialog(ui, rename, &mut actions);
        indexes_dialog(ui, index_dialog, connections, &mut actions);
        view_editor_dialog(ui, view_draft, connections, &mut actions);
        schema_script_dialog(ui, schema_script, &mut actions);
        row_detail_dialog(ui, row_detail, &mut actions);
        group_dialog(ui, group_edit, groups, &mut actions);
        copy_dialog(ui, copy, connections, &mut actions);
        sql_dialog(ui, sql_draft, sql_folders, &mut actions);
        server_info_dialog(ui, server_info, connections, &mut actions);
        conn_export_dialog(ui, conn_export, connections, &mut actions);
        create_db_dialog(ui, create_db, connections, &mut actions);
        transfers_dialog(ui, transfers, transfer_open);
        ddl_dialog(ui, ddl);
        about_dialog(ui);
    }

    for action in actions {
        app.apply(action, ui);
    }
    app.auto_persist();
}

fn shortcuts(ui: &mut Ui<'_>, app: &Studio, actions: &mut Vec<Action>) {
    let active = app.active_tab;
    if command_enter(ui) {
        if let Some(id) = active {
            // 查询标签页由编辑器自己处理 Ctrl+Enter（支持只跑选中），这里只管表数据页。
            if app
                .tabs
                .iter()
                .any(|tab| tab.id == id && tab.kind == TabKind::Table)
            {
                actions.push(Action::RunTab(id));
            }
        }
    }
    if ui.shortcut_pressed(Shortcut::command('t')) {
        actions.push(Action::NewQueryTab(
            app.selected.as_ref().and_then(NodeKey::connection),
        ));
    }
    if ui.shortcut_pressed(Shortcut::command('n')) {
        actions.push(Action::NewConnection);
    }
    if ui.shortcut_pressed(Shortcut::command('w')) {
        if let Some(id) = active {
            actions.push(Action::CloseTab(id));
        }
    }
    if ui.shortcut_pressed(Shortcut::new(cpui::Key::F5)) {
        if let Some(id) = active {
            actions.push(Action::RefreshTab(id));
        }
    }
    if ui.shortcut_pressed(Shortcut::command('s')) {
        if let Some(id) = active {
            actions.push(Action::SaveTab(id));
        }
    }
    if app.row_edit.is_some() && ui.shortcut_pressed(Shortcut::new(cpui::Key::Escape)) {
        actions.push(Action::CancelRowEdit);
    }
    if ui.shortcut_pressed(Shortcut::command('e').shift()) {
        if let Some(id) = active {
            actions.push(Action::ExportTab(id));
        }
    }
}

fn active_connection(active_tab: &Option<u64>, tabs: &[Tab]) -> Option<u64> {
    active_tab
        .and_then(|id| tabs.iter().find(|t| t.id == id))
        .and_then(|t| t.conn)
}

/// Ctrl+Enter 会被多行输入框当作普通 Enter 消费，这里直接读取原始快捷键。
fn command_enter(ui: &Ui<'_>) -> bool {
    ui.input().shortcuts.iter().any(|shortcut| {
        matches!(shortcut.key, KeyCode::Named(cpui::Key::Enter))
            && (shortcut.mods.ctrl || shortcut.mods.cmd)
    })
}


/// 自绘标题栏：窗口按钮、拖动区域与常用操作都在这一行，省掉系统标题栏。
fn title_bar(
    ui: &mut Ui<'_>,
    connections: &mut [ConnState],
    tabs: &mut [Tab],
    active_tab: &mut Option<u64>,
    show_inspector: &mut bool,
    appearance: &Appearance,
    debug_log: bool,
    actions: &mut Vec<Action>,
) {
    let t = ui.theme();
    let bg = t.background.mix(t.foreground, 0.03);
    let maximized = ui.window_maximized();
    ui.row()
        .w_fill()
        .h(42)
        .px(10)
        .gap(8)
        .items_center()
        .bg(bg)
        .drag_window()
        .children(|ui| {
            ui.icon(IconName::Database).size(16);
            ui.text("RustDB Studio").text_sm();
            if let Some(conn) = active_connection(active_tab, tabs)
                .and_then(|id| connections.iter().find(|c| c.cfg.id == id))
                .or_else(|| connections.first())
            {
                ui.text("·").muted().text_sm();
                ui.text(conn.cfg.name.clone()).muted().text_sm();
                match conn.status {
                    ConnStatus::Ready => {
                        ui.badge("已连接").success();
                    }
                    ConnStatus::Connecting => {
                        ui.spinner().size(11);
                    }
                    ConnStatus::Error(_) => {
                        ui.badge("连接失败").danger();
                    }
                    ConnStatus::Disconnected => {
                        ui.badge("未连接");
                    }
                }
                if conn.cfg.read_only {
                    ui.badge("只读").warning().icon(IconName::Lock);
                }
                if conn.in_transaction {
                    ui.badge("事务中").warning();
                }
            }
            ui.spacer();
            if ui
                .button("")
                .icon(IconName::Plus)
                .ghost()
                .small()
                .icon_only()
                .tooltip("新建连接")
                .clicked()
            {
                actions.push(Action::NewConnection);
            }
            if ui
                .button("")
                .icon(IconName::Terminal)
                .ghost()
                .small()
                .icon_only()
                .tooltip("新建查询")
                .clicked()
            {
                actions.push(Action::NewQueryTab(active_connection(active_tab, tabs)));
            }
            let mut mode = match appearance {
                Appearance::Light => 0u8,
                Appearance::Dark => 1,
                Appearance::System => 2,
            };
            let switched = ui.segmented(&mut mode).small().children(|ui| {
                ui.item(0u8, "浅色")
                    .icon(IconName::Sun)
                    .icon_only()
                    .tooltip("浅色主题");
                ui.item(1u8, "深色")
                    .icon(IconName::Moon)
                    .icon_only()
                    .tooltip("深色主题");
                ui.item(2u8, "跟随系统")
                    .icon(IconName::Monitor)
                    .icon_only()
                    .tooltip("跟随系统外观");
            });
            if switched {
                actions.push(Action::SetAppearance(match mode {
                    0 => Some(false),
                    1 => Some(true),
                    _ => None,
                }));
            }
            if ui
                .button("")
                .icon(IconName::PanelRight)
                .ghost()
                .small()
                .icon_only()
                .tooltip(if *show_inspector {
                    "隐藏属性面板"
                } else {
                    "显示属性面板"
                })
                .clicked()
            {
                actions.push(Action::ToggleInspector);
            }
            let settings = ui
                .button("")
                .icon(IconName::Settings)
                .ghost()
                .small()
                .icon_only()
                .tooltip("设置")
                .response();
            ui.dropdown_menu(&settings).children(|ui| {
                ui.menu_label("外观");
                if ui
                    .menu_item("浅色")
                    .checked(matches!(appearance, Appearance::Light))
                    .clicked()
                {
                    actions.push(Action::SetAppearance(Some(false)));
                }
                if ui
                    .menu_item("深色")
                    .checked(matches!(appearance, Appearance::Dark))
                    .clicked()
                {
                    actions.push(Action::SetAppearance(Some(true)));
                }
                if ui
                    .menu_item("跟随系统")
                    .checked(matches!(appearance, Appearance::System))
                    .clicked()
                {
                    actions.push(Action::SetAppearance(None));
                }
                ui.menu_separator();
                if ui
                    .menu_item("属性面板")
                    .checked(*show_inspector)
                    .clicked()
                {
                    actions.push(Action::ToggleInspector);
                }
                if ui.menu_item("任务面板").clicked() {
                    actions.push(Action::ToggleTransfers);
                }
                if ui.menu_item("SQL 库").clicked() {
                    actions.push(Action::SetSidebarTab(SidebarTab::Sql));
                }
                if ui.menu_item("SQL 历史").clicked() {
                    actions.push(Action::ToggleHistory);
                }
                ui.menu_separator();
                ui.menu_label("诊断");
                if ui.menu_item("调试日志").checked(debug_log).clicked() {
                    actions.push(Action::ToggleDebugLog);
                }
                if ui
                    .menu_item("打开日志目录")
                    .icon(IconName::Folder)
                    .clicked()
                {
                    actions.push(Action::OpenDebugLogDir);
                }
                ui.menu_separator();
                if ui.menu_item("导入连接…").clicked() {
                    actions.push(Action::ImportConnections);
                }
                if ui.menu_item("导出连接…").clicked() {
                    actions.push(Action::OpenConnExport);
                }
                ui.menu_separator();
                if ui.menu_item("关于 RustDB Studio").clicked() {
                    actions.push(Action::ShowAbout);
                }
                if ui
                    .menu_item("GitHub 仓库")
                    .icon(IconName::ExternalLink)
                    .clicked()
                {
                    actions.push(Action::OpenGithub);
                }
                ui.menu_separator();
                if ui.menu_item("退出").danger().clicked() {
                    actions.push(Action::Quit);
                }
            });
            ui.vertical_separator();
            if ui
                .button("")
                .icon(IconName::Minus)
                .ghost()
                .small()
                .icon_only()
                .tooltip("最小化")
                .clicked()
            {
                ui.minimize_window();
            }
            if ui
                .button("")
                .icon(if maximized {
                    IconName::WindowRestore
                } else {
                    IconName::WindowMaximize
                })
                .ghost()
                .small()
                .icon_only()
                .tooltip(if maximized { "还原" } else { "最大化" })
                .clicked()
            {
                ui.set_window_maximized(!maximized);
            }
            if ui
                .button("")
                .icon(IconName::Close)
                .ghost()
                .small()
                .icon_only()
                .tooltip("关闭")
                .clicked()
            {
                ui.request_close();
            }
        });
}

/// 拖动中的连接，放在拖拽载荷里。
struct DragConn(u64);

fn sidebar(
    ui: &mut Ui<'_>,
    connections: &mut [ConnState],
    groups: &[ConnGroup],
    selected: &mut Option<NodeKey>,
    expanded: &mut std::collections::BTreeSet<NodeKey>,
    filter: &mut String,
    sql_folders: &[SqlFolder],
    sql_snippets: &[SqlSnippet],
    sql_library_open: &mut bool,
    history: &[HistoryEntry],
    history_open: &mut bool,
    history_filter: &mut String,
    sql_filter: &mut String,
    sidebar_tab: &mut SidebarTab,
    actions: &mut Vec<Action>,
) {
    let t = ui.theme();
    let tint = t.background.mix(t.foreground, 0.025);
    ui.container(Style::column().w_fill().h_fill().bg(tint))
        .children(|ui| {
            ui.container(Style::row().w_fill().px(10).pt(8))
                .children(|ui| {
                    ui.segmented(sidebar_tab)
                        .small()
                        .w_fill()
                        .children(|group| {
                            group.item(SidebarTab::Objects, "对象");
                            group.item(SidebarTab::Sql, "SQL");
                        });
                });
            ui.row()
                .w_fill()
                .px(10)
                .py(6)
                .gap(4)
                .items_center()
                .children(|ui| match *sidebar_tab {
                    SidebarTab::Objects => {
                        if ui
                            .button("")
                            .icon(IconName::Plus)
                            .ghost()
                            .small()
                            .icon_only()
                            .tooltip("新建连接")
                            .clicked()
                        {
                            actions.push(Action::NewConnection);
                        }
                        if ui
                            .button("")
                            .icon(IconName::FolderPlus)
                            .ghost()
                            .small()
                            .icon_only()
                            .tooltip("新建目录")
                            .clicked()
                        {
                            let parent = match selected {
                                Some(NodeKey::Group(id)) => Some(*id),
                                _ => None,
                            };
                            actions.push(Action::NewGroup(parent));
                        }
                        if ui
                            .button("")
                            .icon(IconName::Refresh)
                            .ghost()
                            .small()
                            .icon_only()
                            .tooltip("刷新当前连接")
                            .clicked()
                        {
                            let id = selected
                                .as_ref()
                                .and_then(NodeKey::connection)
                                .or_else(|| connections.first().map(|c| c.cfg.id));
                            if let Some(id) = id {
                                actions.push(Action::RefreshConnection(id));
                            }
                        }
                        ui.spacer();
                        if ui
                            .button("")
                            .icon(IconName::DownloadLine)
                            .ghost()
                            .small()
                            .icon_only()
                            .tooltip("导入连接…")
                            .clicked()
                        {
                            actions.push(Action::ImportConnections);
                        }
                        if ui
                            .button("")
                            .icon(IconName::Download)
                            .ghost()
                            .small()
                            .icon_only()
                            .tooltip("导出连接…")
                            .clicked()
                        {
                            actions.push(Action::OpenConnExport);
                        }
                    }
                    SidebarTab::Sql => {
                        if ui
                            .button("")
                            .icon(IconName::Plus)
                            .ghost()
                            .small()
                            .icon_only()
                            .tooltip("新建 SQL 片段")
                            .clicked()
                        {
                            actions.push(Action::NewSqlSnippet);
                        }
                        if ui
                            .button("")
                            .icon(IconName::FolderPlus)
                            .ghost()
                            .small()
                            .icon_only()
                            .tooltip("新建 SQL 文件夹")
                            .clicked()
                        {
                            actions.push(Action::NewSqlFolder);
                        }
                        ui.spacer();
                    }
                });
            match *sidebar_tab {
                SidebarTab::Objects => {
                    ui.container(Style::row().w_fill().px(10).pb(8))
                        .children(|ui| {
                            ui.text_input(filter).placeholder("筛选表名…").w_fill();
                        });
                    ui.container(Style::column().w_fill().h_fill())
                        .children(|ui| {
                            tree_area(ui, connections, groups, selected, expanded, filter, actions)
                        });
                }
                SidebarTab::Sql => {
                    ui.scroll().fill().children(|ui| {
                        ui.collapsible(format_args!("SQL 库 ({})", sql_snippets.len()))
                            .open(sql_library_open)
                            .children(|ui| {
                                sql_library_block(
                                    ui,
                                    sql_folders,
                                    sql_snippets,
                                    sql_filter,
                                    actions,
                                )
                            });
                        ui.collapsible(format_args!("SQL 历史 ({})", history.len()))
                            .open(history_open)
                            .children(|ui| history_block(ui, history, history_filter, actions));
                    });
                }
            }
        });
}

fn tree_area(
    ui: &mut Ui<'_>,
    connections: &mut [ConnState],
    groups: &[ConnGroup],
    selected: &mut Option<NodeKey>,
    expanded: &mut std::collections::BTreeSet<NodeKey>,
    filter: &mut String,
    actions: &mut Vec<Action>,
) {
    if connections.is_empty() && groups.is_empty() {
        ui.empty("还没有数据库连接")
            .icon(IconName::Database)
            .description("新建一个连接，开始浏览数据库对象。")
            .children(|ui| {
                if ui.button("新建连接").primary().clicked() {
                    actions.push(Action::NewConnection);
                }
            });
    } else {
        ui.scroll().fill().children(|ui| {
            ui.tree(selected).expanded(expanded).children(|tree| {
                for group in groups.iter().filter(|group| group.parent.is_none()) {
                    group_node(tree, groups, connections, group.id, filter, actions, 0);
                }
                for conn in connections.iter_mut() {
                    if conn.cfg.group.is_none() {
                        connection_node(tree, conn, filter, actions);
                    }
                }
            });
            // 拖动连接时给一个落到根目录的区域。
            if ui.drag_payload::<DragConn>().is_some() {
                let (_, response) = ui
                    .container(Style::row().w_fill().px(10).py(8))
                    .children_with_response(|ui| {
                        ui.icon(IconName::Folder).size(14.0);
                        ui.text("放到这里移到根目录").text_sm().muted();
                    });
                let mut target = ui.drop_target::<DragConn>(&response);
                if let Some(DragConn(id)) = target.drop() {
                    actions.push(Action::MoveConnection(id, None));
                }
            }
        });
    }
}

/// 连接目录节点，递归渲染子目录与连接。
fn group_node(
    tree: &mut cpui::TreeUi<'_, '_, NodeKey>,
    groups: &[ConnGroup],
    connections: &mut [ConnState],
    id: u64,
    filter: &str,
    actions: &mut Vec<Action>,
    depth: usize,
) {
    if depth > 12 {
        return;
    }
    let Some(group) = groups.iter().find(|group| group.id == id) else {
        return;
    };
    let label = group.name.clone();
    let response = tree
        .item(NodeKey::Group(id), label)
        .icon(IconName::Folder)
        .children(|tree| {
            for child in groups.iter().filter(|child| child.parent == Some(id)) {
                group_node(
                    tree,
                    groups,
                    connections,
                    child.id,
                    filter,
                    actions,
                    depth + 1,
                );
            }
            for conn in connections.iter_mut() {
                if conn.cfg.group == Some(id) {
                    connection_node(tree, conn, filter, actions);
                }
            }
        });
    let mut target = tree.ui().drop_target::<DragConn>(&response);
    if let Some(DragConn(conn_id)) = target.drop() {
        actions.push(Action::MoveConnection(conn_id, Some(id)));
    }
    tree.ui().context_menu(&response).children(|ui| {
        if ui
            .menu_item("在此目录中新建连接…")
            .icon(IconName::Plus)
            .clicked()
        {
            actions.push(Action::NewConnectionInGroup(Some(id)));
        }
        if ui
            .menu_item("新建子目录…")
            .icon(IconName::FolderPlus)
            .clicked()
        {
            actions.push(Action::NewGroup(Some(id)));
        }
        ui.menu_separator();
        if ui.menu_item("重命名目录…").clicked() {
            actions.push(Action::RenameGroup(id));
        }
        if ui.menu_item("删除目录…").danger().clicked() {
            actions.push(Action::AskDeleteGroup(id));
        }
    });
}

fn connection_node(
    tree: &mut cpui::TreeUi<'_, '_, NodeKey>,
    conn: &mut ConnState,
    filter: &str,
    actions: &mut Vec<Action>,
) {
    let id = conn.cfg.id;
    let lock = if conn.cfg.read_only { " · 只读" } else { "" };
    let label = match &conn.status {
        ConnStatus::Disconnected => format!("{}{lock}", conn.cfg.name),
        ConnStatus::Connecting => format!("{} · 连接中…{lock}", conn.cfg.name),
        ConnStatus::Ready => format!("● {}{lock}", conn.cfg.name),
        ConnStatus::Error(_) => format!("{} · 连接失败{lock}", conn.cfg.name),
    };
    let item = tree
        .item(NodeKey::Connection(id), label)
        .icon(conn.cfg.kind.icon());
    // 没连上时保持叶子行，连接失败的原因在右侧属性面板与状态栏里看。
    let response = if conn.status.is_ready() {
        item.children(|tree| {
            if conn.schemas_loaded {
                if conn.schemas.is_empty() {
                    tree.item(
                        NodeKey::Schema(id, String::from("\u{1}empty")),
                        "（无对象）",
                    )
                    .show();
                } else {
                    for schema in conn.schemas.clone() {
                        schema_node(tree, conn, &schema, filter, actions);
                    }
                }
            } else if let Some(error) = conn.schemas_error.clone() {
                tree.item(
                    NodeKey::Schema(id, String::from("\u{1}error")),
                    format!("加载失败：{error}"),
                )
                .icon(IconName::Alert)
                .show();
            } else {
                conn.request_schemas();
                tree.item(NodeKey::Schema(id, String::from("\u{1}loading")), "加载中…")
                    .icon(IconName::Refresh)
                    .show();
            }
        })
    } else {
        item.show()
    };
    if response.submitted() {
        if conn.status.is_ready() {
            actions.push(Action::NewQueryTab(Some(id)));
        } else {
            actions.push(Action::Connect(id));
        }
    }
    // 按住连接节点拖动：放到目录换目录，放到另一条连接上调整顺序。
    tree.ui().drag_source(&response, || DragConn(id));
    let mut target = tree.ui().drop_target::<DragConn>(&response);
    let after = target
        .pointer_relative()
        .is_some_and(|(_, ry)| ry > 0.5);
    if let Some(DragConn(dragged)) = target.drop() {
        actions.push(Action::MoveConnectionBeside(dragged, id, after));
    }
    tree.ui().context_menu(&response).children(|ui| {
        if ui.menu_item("新建查询").icon(IconName::Terminal).clicked() {
            actions.push(Action::NewQueryTab(Some(id)));
        }
        if ui
            .menu_item("新建数据库…")
            .icon(IconName::Plus)
            .clicked()
        {
            actions.push(Action::NewDatabase(id));
        }
        let connected = conn.worker.is_some();
        if ui.menu_item("连接").disabled(connected).clicked() {
            actions.push(Action::Connect(id));
        }
        if ui.menu_item("断开").disabled(!connected).clicked() {
            actions.push(Action::Disconnect(id));
        }
        if ui.menu_item("刷新").icon(IconName::Refresh).clicked() {
            actions.push(Action::RefreshConnection(id));
        }
        ui.menu_separator();
        if ui
            .menu_item("状态与详情…")
            .icon(IconName::Info)
            .clicked()
        {
            actions.push(Action::ShowServerInfo(id));
        }
        ui.menu_separator();
        if ui.menu_item("上移").clicked() {
            actions.push(Action::MoveConnectionUp(id));
        }
        if ui.menu_item("下移").clicked() {
            actions.push(Action::MoveConnectionDown(id));
        }
        ui.menu_separator();
        if ui.menu_item("编辑连接…").clicked() {
            actions.push(Action::EditConnection(id));
        }
        if ui.menu_item("复制连接").icon(IconName::Copy).clicked() {
            actions.push(Action::DuplicateConnection(id));
        }
        if ui
            .menu_item("删除数据库…")
            .danger()
            .disabled(conn.cfg.database.is_empty())
            .clicked()
        {
            actions.push(Action::AskDropDatabase(id, conn.cfg.database.clone()));
        }
        if ui.menu_item("删除连接…").danger().clicked() {
            actions.push(Action::AskDeleteConnection(id));
        }
    });
}

fn schema_node(
    tree: &mut cpui::TreeUi<'_, '_, NodeKey>,
    conn: &mut ConnState,
    schema: &str,
    filter: &str,
    actions: &mut Vec<Action>,
) {
    let id = conn.cfg.id;
    let kind = conn.cfg.kind;
    let key = NodeKey::Schema(id, schema.to_string());
    let response = tree
        .item(key, schema.to_string())
        .icon(IconName::Layers)
        .children(|tree| {
            if let Some(tables) = conn.tables.get(schema).cloned() {
                let needle = filter.to_lowercase();
                let mut shown = 0;
                for table in &tables {
                    if !needle.is_empty() && !table.name.to_lowercase().contains(&needle) {
                        continue;
                    }
                    shown += 1;
                    table_node(tree, conn, schema, table, actions);
                }
                if shown == 0 {
                    tree.item(
                        NodeKey::Table {
                            conn: id,
                            schema: schema.to_string(),
                            table: String::from("\u{1}empty"),
                            view: false,
                        },
                        if tables.is_empty() {
                            "（没有表）"
                        } else {
                            "（无匹配）"
                        },
                    )
                    .show();
                }
            } else {
                conn.request_tables(schema);
                tree.item(
                    NodeKey::Table {
                        conn: id,
                        schema: schema.to_string(),
                        table: String::from("\u{1}loading"),
                        view: false,
                    },
                    "加载中…",
                )
                .icon(IconName::Refresh)
                .show();
            }
        });
    if response.submitted() {
        actions.push(Action::NewQueryTab(Some(id)));
    }
    tree.ui().context_menu(&response).children(|ui| {
        if ui.menu_item("新建表…").icon(IconName::Plus).clicked() {
            actions.push(Action::NewTable(id, schema.to_string()));
        }
        if ui.menu_item("新建视图…").icon(IconName::File).clicked() {
            actions.push(Action::NewView(id, schema.to_string()));
        }
        if ui.menu_item("刷新").icon(IconName::Refresh).clicked() {
            actions.push(Action::RefreshSchema(id, schema.to_string()));
        }
        if ui.menu_item("新建查询").clicked() {
            actions.push(Action::NewQueryTab(Some(id)));
        }
        ui.menu_separator();
        if ui
            .menu_item("导出结构脚本…")
            .icon(IconName::Download)
            .clicked()
        {
            actions.push(Action::ExportSchemaScript(id, schema.to_string()));
        }
        if matches!(kind.driver(), DbDriver::MySql | DbDriver::ClickHouse) {
            ui.menu_separator();
            if ui.menu_item("删除此数据库…").danger().clicked() {
                actions.push(Action::AskDropDatabase(id, schema.to_string()));
            }
        }
    });
}

fn table_node(
    tree: &mut cpui::TreeUi<'_, '_, NodeKey>,
    conn: &mut ConnState,
    schema: &str,
    table: &TableEntry,
    actions: &mut Vec<Action>,
) {
    let id = conn.cfg.id;
    let key = NodeKey::Table {
        conn: id,
        schema: schema.to_string(),
        table: table.name.clone(),
        view: table.is_view,
    };
    let response = tree
        .item(key, table.name.clone())
        .icon(if table.is_view {
            IconName::File
        } else {
            IconName::Table
        })
        .children(|tree| {
            let key = (schema.to_string(), table.name.clone());
            if let Some(columns) = conn.columns.get(&key).cloned() {
                if columns.is_empty() {
                    tree.item(
                        NodeKey::Column {
                            conn: id,
                            schema: schema.to_string(),
                            table: table.name.clone(),
                            column: String::from("\u{1}empty"),
                        },
                        "（没有列）",
                    )
                    .show();
                } else {
                    for column in &columns {
                        let column_name = column.name.clone();
                        let response = tree
                            .item(
                                NodeKey::Column {
                                    conn: id,
                                    schema: schema.to_string(),
                                    table: table.name.clone(),
                                    column: column.name.clone(),
                                },
                                format_args!("{}  {}", column.name, column.data_type),
                            )
                            .icon(if column.primary_key {
                                IconName::Key
                            } else {
                                IconName::Hash
                            })
                            .show();
                        tree.ui().context_menu(&response).children(|ui| {
                            if ui.menu_item("复制列名").icon(IconName::Copy).clicked() {
                                actions.push(Action::CopyText(column_name.clone()));
                            }
                            if !table.is_view {
                                ui.menu_separator();
                                if ui.menu_item("删除列…").danger().clicked() {
                                    actions.push(Action::AskDropColumn(
                                        id,
                                        schema.to_string(),
                                        table.name.clone(),
                                        column_name.clone(),
                                    ));
                                }
                            }
                        });
                    }
                }
            } else {
                conn.request_columns(schema, &table.name);
                tree.item(
                    NodeKey::Column {
                        conn: id,
                        schema: schema.to_string(),
                        table: table.name.clone(),
                        column: String::from("\u{1}loading"),
                    },
                    "加载中…",
                )
                .icon(IconName::Refresh)
                .show();
            }
        });
    if response.submitted() {
        actions.push(Action::OpenTable(
            id,
            schema.to_string(),
            table.name.clone(),
        ));
    }
    tree.ui().context_menu(&response).children(|ui| {
        if ui.menu_item("打开数据").icon(IconName::Table).clicked() {
            actions.push(Action::OpenTable(
                id,
                schema.to_string(),
                table.name.clone(),
            ));
        }
        if ui
            .menu_item("生成 SELECT")
            .icon(IconName::Terminal)
            .clicked()
        {
            actions.push(Action::GenerateSelect(
                id,
                schema.to_string(),
                table.name.clone(),
            ));
        }
        if ui.menu_item("复制名称").icon(IconName::Copy).clicked() {
            actions.push(Action::CopyText(table.name.clone()));
        }
        ui.menu_separator();
        if table.is_view {
            if ui
                .menu_item("编辑视图定义…")
                .icon(IconName::Edit)
                .clicked()
            {
                actions.push(Action::OpenViewEditor(
                    id,
                    schema.to_string(),
                    table.name.clone(),
                ));
            }
            if ui.menu_item("查看定义 SQL").clicked() {
                actions.push(Action::ShowDdl(id, schema.to_string(), table.name.clone()));
            }
            if ui.menu_item("刷新列").icon(IconName::Refresh).clicked() {
                actions.push(Action::RefreshTable(
                    id,
                    schema.to_string(),
                    table.name.clone(),
                ));
            }
            ui.menu_separator();
            if ui.menu_item("删除视图…").danger().clicked() {
                actions.push(Action::AskDropView(
                    id,
                    schema.to_string(),
                    table.name.clone(),
                ));
            }
            return;
        }
        if ui.menu_item("表设计器…").icon(IconName::Settings).clicked() {
            actions.push(Action::OpenTableDesigner(
                id,
                schema.to_string(),
                table.name.clone(),
            ));
        }
        if ui.menu_item("添加列…").clicked() {
            actions.push(Action::OpenAddColumn(
                id,
                schema.to_string(),
                table.name.clone(),
            ));
        }
        if ui.menu_item("重命名表…").clicked() {
            actions.push(Action::OpenRenameTable(
                id,
                schema.to_string(),
                table.name.clone(),
            ));
        }
        if ui.menu_item("清空表…").danger().clicked() {
            actions.push(Action::AskTruncateTable(
                id,
                schema.to_string(),
                table.name.clone(),
            ));
        }
        if ui.menu_item("删除表…").danger().clicked() {
            actions.push(Action::AskDropTable(
                id,
                schema.to_string(),
                table.name.clone(),
            ));
        }
        ui.menu_separator();
        if ui.menu_item("查看建表 SQL").clicked() {
            actions.push(Action::ShowDdl(id, schema.to_string(), table.name.clone()));
        }
        if ui.menu_item("刷新列").icon(IconName::Refresh).clicked() {
            actions.push(Action::RefreshTable(
                id,
                schema.to_string(),
                table.name.clone(),
            ));
        }
    });
}

fn history_block(
    ui: &mut Ui<'_>,
    history: &[HistoryEntry],
    filter: &mut String,
    actions: &mut Vec<Action>,
) {
    if history.is_empty() {
        ui.container(Style::default().w_fill().px(10).pb(8))
            .children(|ui| {
                ui.text("还没有执行过 SQL").muted().text_sm();
            });
        return;
    }
    ui.row().w_fill().px(10).pb(6).gap(4).items_center().children(|ui| {
        ui.text_input(filter)
            .placeholder("搜索历史 SQL…")
            .small()
            .w_fill();
        if ui
            .button("")
            .icon(IconName::Trash)
            .ghost()
            .small()
            .icon_only()
            .tooltip("清空历史")
            .clicked()
        {
            actions.push(Action::ClearHistory);
        }
    });
    let needle = filter.trim().to_lowercase();
    let visible: Vec<(usize, &HistoryEntry)> = history
        .iter()
        .enumerate()
        .filter(|(_, entry)| {
            needle.is_empty()
                || entry.sql.to_lowercase().contains(&needle)
                || entry.conn_name.to_lowercase().contains(&needle)
        })
        .collect();
    if visible.is_empty() {
        ui.container(Style::default().w_fill().px(10).pb(8))
            .children(|ui| {
                ui.text("没有匹配的历史记录").muted().text_sm();
            });
        return;
    }
    ui.scroll().w_fill().max_h(260).children(|ui| {
        for (index, entry) in visible {
            let first = entry.sql.lines().next().unwrap_or("").trim();
            let label = format!(
                "{} {}",
                if entry.ok { "✓" } else { "✗" },
                shorten(first, 42)
            );
            ui.container(Style::column().w_fill().py(3)).children(|ui| {
                if ui
                    .button(label)
                    .ghost()
                    .small()
                    .tooltip(entry.sql.clone())
                    .clicked()
                {
                    actions.push(Action::OpenHistory(index));
                }
                ui.text(format_args!(
                    "{} · {} ms",
                    entry.conn_name, entry.elapsed_ms
                ))
                .muted()
                .text_sm();
            });
        }
    });
}

fn sql_library_block(
    ui: &mut Ui<'_>,
    folders: &[SqlFolder],
    snippets: &[SqlSnippet],
    filter: &mut String,
    actions: &mut Vec<Action>,
) {
    ui.row().w_fill().px(10).pb(4).gap(4).children(|ui| {
        if ui
            .button("")
            .icon(IconName::Plus)
            .ghost()
            .small()
            .icon_only()
            .tooltip("新建 SQL 片段")
            .clicked()
        {
            actions.push(Action::NewSqlSnippet);
        }
        if ui
            .button("")
            .icon(IconName::FolderPlus)
            .ghost()
            .small()
            .icon_only()
            .tooltip("新建文件夹")
            .clicked()
        {
            actions.push(Action::NewSqlFolder);
        }
    });
    if snippets.is_empty() && folders.is_empty() {
        ui.container(Style::default().w_fill().px(10).pb(8))
            .children(|ui| {
                ui.text("把常用 SQL 保存到这里").muted().text_sm();
            });
        return;
    }
    ui.container(Style::row().w_fill().px(10).pb(6))
        .children(|ui| {
            ui.text_input(filter)
                .placeholder("搜索 SQL 片段…")
                .small()
                .w_fill();
        });
    let needle = filter.trim().to_lowercase();
    let hit = |text: &str| needle.is_empty() || text.to_lowercase().contains(&needle);
    let loose: Vec<&SqlSnippet> = snippets
        .iter()
        .filter(|item| item.folder.is_none() && (hit(&item.name) || hit(&item.sql)))
        .collect();
    let groups: Vec<(&SqlFolder, Vec<&SqlSnippet>)> = folders
        .iter()
        .filter_map(|folder| {
            let folder_hit = hit(&folder.name);
            let items: Vec<&SqlSnippet> = snippets
                .iter()
                .filter(|item| {
                    item.folder == Some(folder.id)
                        && (folder_hit || hit(&item.name) || hit(&item.sql))
                })
                .collect();
            (!items.is_empty() || folder_hit).then_some((folder, items))
        })
        .collect();
    if loose.is_empty() && groups.is_empty() {
        ui.container(Style::default().w_fill().px(10).pb(8))
            .children(|ui| {
                ui.text("没有匹配的 SQL 片段").muted().text_sm();
            });
        return;
    }
    ui.scroll().w_fill().max_h(220).children(|ui| {
        for snippet in loose {
            snippet_row(ui, snippet, actions);
        }
        for (folder, items) in groups {
            ui.container(Style::default().w_fill().px(10).pt(4)).children(|ui| {
                ui.text(format_args!("{} /", folder.name))
                    .muted()
                    .text_sm();
            });
            for snippet in items {
                snippet_row(ui, snippet, actions);
            }
        }
    });
}

fn snippet_row(ui: &mut Ui<'_>, snippet: &SqlSnippet, actions: &mut Vec<Action>) {
    ui.row().w_fill().px(10).gap(2).children(|ui| {
        if ui
            .button(snippet.name.clone())
            .ghost()
            .small()
            .icon(IconName::FileCode)
            .tooltip(snippet.sql.clone())
            .clicked()
        {
            actions.push(Action::OpenSnippet(snippet.id));
        }
        if ui
            .button("")
            .icon(IconName::Trash)
            .ghost()
            .small()
            .icon_only()
            .tooltip("从 SQL 库删除")
            .clicked()
        {
            actions.push(Action::DeleteSnippet(snippet.id));
        }
    });
}

fn sql_dialog(
    ui: &mut Ui<'_>,
    state: &mut Option<SqlDraft>,
    folders: &[SqlFolder],
    actions: &mut Vec<Action>,
) {
    let Some(draft) = state.as_mut() else {
        return;
    };
    let title = if draft.folder_only {
        "新建 SQL 文件夹"
    } else if draft.id.is_some() {
        "编辑 SQL 片段"
    } else {
        "保存到 SQL 库"
    };
    let _closed = ui.dialog("sql").title(title).children(|ui| {
        ui.column().w_fill().gap(8).children(|ui| {
            ui.form().children(|ui| {
                ui.field("名称").children(|ui| {
                    ui.text_input(&mut draft.name).w_fill();
                });
                ui.field("文件夹").children(|ui| {
                    let mut options: Vec<(Option<u64>, String)> =
                        vec![(None, String::from("（不分类）"))];
                    for folder in folders {
                        options.push((Some(folder.id), folder.name.clone()));
                    }
                    ui.select(&mut draft.folder, &options).w_fill();
                });
            });
            if !draft.folder_only {
                ui.field("SQL").children(|ui| {
                    ui.text_input(&mut draft.sql)
                        .multiline(8)
                        .mono()
                        .w_fill();
                });
            }
            if let Some(error) = &draft.error {
                ui.alert(error.clone()).danger();
            }
            ui.row().w_fill().justify_end().gap(8).children(|ui| {
                if ui.button("取消").clicked() {
                    ui.close_dialog("sql");
                }
                if ui.button("保存").primary().clicked() {
                    actions.push(Action::SaveSqlDraft);
                }
            });
        });
    });
    if ui.dialog_dismissed("sql") {
        *state = None;
    }
}

fn workspace(
    ui: &mut Ui<'_>,
    connections: &mut [ConnState],
    groups: &[ConnGroup],
    tabs: &mut [Tab],
    active_tab: &mut Option<u64>,
    selected: &mut Option<NodeKey>,
    show_inspector: &mut bool,
    inspector_width: &mut f32,
    editor_height: &mut f32,
    row_edit: &mut Option<RowEdit>,
    completion: &mut Option<Completion>,
    completion_kick: &mut bool,
    actions: &mut Vec<Action>,
) {
    if *show_inspector {
        ui.resizable(inspector_width)
            .size_second()
            .min(220.0)
            .max(520.0)
            .min_rest(460.0)
            .first(|ui| {
                main_area(
                    ui,
                    connections,
                    tabs,
                    active_tab,
                    editor_height,
                    row_edit,
                    completion,
                    completion_kick,
                    actions,
                )
            })
            .second(|ui| inspector(ui, connections, groups, selected, tabs, active_tab, actions));
    } else {
        main_area(
            ui,
            connections,
            tabs,
            active_tab,
            editor_height,
            row_edit,
            completion,
            completion_kick,
            actions,
        );
    }
}

fn main_area(
    ui: &mut Ui<'_>,
    connections: &mut [ConnState],
    tabs: &mut [Tab],
    active_tab: &mut Option<u64>,
    editor_height: &mut f32,
    row_edit: &mut Option<RowEdit>,
    completion: &mut Option<Completion>,
    completion_kick: &mut bool,
    actions: &mut Vec<Action>,
) {
    ui.column().w_fill().h_fill().children(|ui| {
        if tabs.is_empty() {
            welcome(ui, actions);
            return;
        }
        tab_bar(ui, tabs, active_tab, actions);
        let active = *active_tab;
        if let Some(tab) = tabs.iter_mut().find(|t| Some(t.id) == active) {
            tab_body(
                ui,
                tab,
                connections,
                editor_height,
                row_edit,
                completion,
                completion_kick,
                actions,
            );
        } else {
            welcome(ui, actions);
        }
    });
}

fn welcome(ui: &mut Ui<'_>, actions: &mut Vec<Action>) {
    ui.empty("RustDB Studio")
        .icon(IconName::Database)
        .description(
            "连接 SQLite、DuckDB、MySQL、MariaDB、TiDB、OceanBase、PostgreSQL、Kingbase、openGauss、GaussDB、SQL Server、ClickHouse，浏览对象树，编写并执行 SQL。",
        )
        .children(|ui| {
            ui.column().gap(10).children(|ui| {
                ui.row().gap(8).children(|ui| {
                    if ui
                        .button("新建连接")
                        .primary()
                        .icon(IconName::Plus)
                        .clicked()
                    {
                        actions.push(Action::NewConnection);
                    }
                    if ui
                        .button("新建查询")
                        .outline()
                        .icon(IconName::Terminal)
                        .clicked()
                    {
                        actions.push(Action::NewQueryTab(None));
                    }
                });
                ui.row().gap(5).items_center().children(|ui| {
                    ui.kbd("Ctrl+Enter");
                    ui.text("执行").muted().text_sm();
                    ui.kbd("Ctrl+T");
                    ui.text("新建查询").muted().text_sm();
                    ui.kbd("Ctrl+S");
                    ui.text("保存").muted().text_sm();
                    ui.kbd("F5");
                    ui.text("刷新").muted().text_sm();
                });
            });
        });
}

fn tab_bar(ui: &mut Ui<'_>, tabs: &[Tab], active_tab: &mut Option<u64>, actions: &mut Vec<Action>) {
    let list: Vec<(u64, String)> = tabs.iter().map(|t| (t.id, t.title.clone())).collect();
    let mut active = (*active_tab).unwrap_or(tabs[0].id);
    let mut closed = None;
    let response = ui.tabs(&mut active, &list).closable(&mut closed).response();
    // 标签栏上右键也能批量关闭。
    ui.context_menu(&response).children(|ui| {
        if ui.menu_item("关闭当前").clicked() {
            actions.push(Action::CloseTab(active));
        }
        if ui.menu_item("关闭其他").clicked() {
            actions.push(Action::CloseOtherTabs(active));
        }
        if ui.menu_item("关闭右侧").clicked() {
            actions.push(Action::CloseTabsAfter(active));
        }
        ui.menu_separator();
        if ui.menu_item("关闭全部").danger().clicked() {
            actions.push(Action::CloseAllTabs);
        }
    });
    *active_tab = Some(active);
    if let Some(id) = closed {
        actions.push(Action::CloseTab(id));
    }
}

fn tab_body(
    ui: &mut Ui<'_>,
    tab: &mut Tab,
    connections: &mut [ConnState],
    editor_height: &mut f32,
    row_edit: &mut Option<RowEdit>,
    completion: &mut Option<Completion>,
    completion_kick: &mut bool,
    actions: &mut Vec<Action>,
) {
    let kind = tab
        .conn
        .and_then(|id| connections.iter().find(|c| c.cfg.id == id))
        .map(|c| c.cfg.kind)
        .unwrap_or(DbKind::Sqlite);
    tab_toolbar(ui, tab, connections, actions);
    match tab.kind {
        TabKind::Query => {
            ui.resizable(editor_height)
                .vertical()
                .min(90.0)
                .max(720.0)
                .min_rest(140.0)
                .first(|ui| {
                    let conn = tab
                        .conn
                        .and_then(|id| connections.iter_mut().find(|c| c.cfg.id == id));
                    editor(ui, tab, conn, completion, completion_kick, actions)
                })
                .second(|ui| results(ui, tab, kind, row_edit, actions));
        }
        TabKind::Table => results(ui, tab, kind, row_edit, actions),
    }
}

fn tab_toolbar(
    ui: &mut Ui<'_>,
    tab: &mut Tab,
    connections: &mut [ConnState],
    actions: &mut Vec<Action>,
) {
    let id = tab.id;
    let read_only = tab
        .conn
        .and_then(|id| connections.iter().find(|c| c.cfg.id == id))
        .is_some_and(|c| c.cfg.read_only);
    let t = ui.theme();
    let bar_bg = if read_only {
        t.background.mix(t.warning, 0.14)
    } else {
        t.background
    };
    ui.row()
        .w_fill()
        .px(10)
        .py(6)
        .gap(8)
        .items_center()
        .bg(bar_bg)
        .children(|ui| {
            match tab.kind {
                TabKind::Query => {
                    let options: Vec<(Option<u64>, String)> = connections
                        .iter()
                        .map(|c| (Some(c.cfg.id), c.cfg.name.clone()))
                        .collect();
                    if options.is_empty() {
                        ui.text("无可用连接").muted().text_sm();
                    } else {
                        ui.container(Style::row().w(190)).children(|ui| {
                            ui.select(&mut tab.conn, &options).w_fill();
                        });
                    }
                    if ui
                        .button("执行")
                        .primary()
                        .small()
                        .icon(IconName::Play)
                        .disabled(tab.running)
                        .clicked()
                    {
                        actions.push(Action::RunTab(id));
                    }
                    if tab.running {
                        let can_cancel = tab
                            .conn
                            .and_then(|conn| connections.iter().find(|c| c.cfg.id == conn))
                            .and_then(|conn| conn.worker.as_ref())
                            .is_some_and(|worker| worker.can_cancel());
                        if can_cancel
                            && ui
                                .button(if tab.cancelling { "停止中…" } else { "停止" })
                                .small()
                                .outline()
                                .disabled(tab.cancelling)
                                .tooltip("中断这条正在执行的语句")
                                .clicked()
                        {
                            actions.push(Action::CancelTab(id));
                        }
                    }
                    if ui
                        .button("")
                        .icon(IconName::Format)
                        .ghost()
                        .small()
                        .icon_only()
                        .tooltip("格式化 SQL（Ctrl+Shift+F）")
                        .clicked()
                    {
                        actions.push(Action::FormatSql(id));
                    }
                    if ui
                        .button("")
                        .icon(IconName::ListTree)
                        .ghost()
                        .small()
                        .icon_only()
                        .tooltip("查看执行计划（EXPLAIN）")
                        .disabled(tab.running)
                        .clicked()
                    {
                        actions.push(Action::ExplainTab(id));
                    }
                    ui.text("上限").muted().text_sm();
                    ui.container(Style::row().w(92)).children(|ui| {
                        ui.select(
                            &mut tab.limit,
                            &[(100usize, "100"), (1000, "1,000"), (5000, "5,000")],
                        )
                        .w_fill();
                    });
                    ui.text("行").muted().text_sm();
                    if read_only {
                        ui.badge("只读连接").warning().icon(IconName::Lock);
                    }
                }
                TabKind::Table => {
                    if let Some((schema, table)) = &tab.object {
                        let (schema, table) = (schema.clone(), table.clone());
                        ui.icon(IconName::Table);
                        ui.breadcrumb().children(|ui| {
                            ui.item(schema);
                            ui.current(table);
                        });
                    }
                    if read_only {
                        ui.badge("只读连接").warning().icon(IconName::Lock);
                    }
                    if ui
                        .button("")
                        .icon(IconName::Refresh)
                        .ghost()
                        .small()
                        .icon_only()
                        .tooltip("刷新数据")
                        .disabled(tab.running)
                        .clicked()
                    {
                        actions.push(Action::RefreshTab(id));
                    }
                    if ui
                        .button("")
                        .icon(IconName::Plus)
                        .ghost()
                        .small()
                        .icon_only()
                        .tooltip("插入新行")
                        .disabled(tab.running || read_only)
                        .clicked()
                    {
                        actions.push(Action::InsertRow(id));
                    }
                    if ui
                        .button("")
                        .icon(IconName::Edit)
                        .ghost()
                        .small()
                        .icon_only()
                        .tooltip("行内编辑选中的行")
                        .disabled(tab.running || read_only || tab.selected_rows.is_empty())
                        .clicked()
                    {
                        if let Some(row) = tab.selected_rows.iter().next().copied() {
                            actions.push(Action::BeginRowEdit(id, row));
                        }
                    }
                    if ui
                        .button("")
                        .icon(IconName::Trash)
                        .ghost()
                        .small()
                        .icon_only()
                        .tooltip("删除选中的行")
                        .disabled(tab.running || read_only || tab.selected_rows.is_empty())
                        .clicked()
                    {
                        actions.push(Action::AskDeleteRows(id));
                    }
                    if ui
                        .button("")
                        .icon(IconName::Terminal)
                        .ghost()
                        .small()
                        .icon_only()
                        .tooltip("生成 SELECT 语句")
                        .clicked()
                    {
                        if let (Some(conn), Some((schema, table))) = (tab.conn, tab.object.clone())
                        {
                            actions.push(Action::GenerateSelect(conn, schema, table));
                        }
                    }
                    if ui
                        .button("")
                        .icon(IconName::Settings)
                        .ghost()
                        .small()
                        .icon_only()
                        .tooltip("表设计器：修改列结构")
                        .clicked()
                    {
                        if let (Some(conn), Some((schema, table))) = (tab.conn, tab.object.clone())
                        {
                            actions.push(Action::OpenTableDesigner(conn, schema, table));
                        }
                    }
                    if ui
                        .button("")
                        .icon(IconName::Key)
                        .ghost()
                        .small()
                        .icon_only()
                        .tooltip("索引与外键")
                        .clicked()
                    {
                        if let (Some(conn), Some((schema, table))) = (tab.conn, tab.object.clone())
                        {
                            actions.push(Action::ShowIndexes(conn, schema, table));
                        }
                    }
                }
            }
            ui.spacer();
            if tab.running {
                ui.spinner().size(13);
                ui.text("执行中…").muted().text_sm();
            }
            if let Some(result) = &tab.result {
                ui.text(format_args!("{} ms", result.elapsed_ms))
                    .muted()
                    .text_sm();
            }
            if tab.kind == TabKind::Table {
                if let (Some(conn), Some((schema, table))) = (tab.conn, tab.object.clone()) {
                    if ui
                        .button("导入")
                        .small()
                        .outline()
                        .icon(IconName::DownloadLine)
                        .tooltip("从 CSV / JSON 文件导入数据")
                        .clicked()
                    {
                        actions.push(Action::ImportTab(id));
                    }
                    if ui
                        .button("复制到")
                        .small()
                        .outline()
                        .icon(IconName::Copy)
                        .tooltip("把整张表复制到其他连接")
                        .clicked()
                    {
                        actions.push(Action::CopyTable(conn, schema, table));
                    }
                }
            }
            if tab.kind == TabKind::Query
                && ui
                    .button("")
                    .icon(IconName::Bookmark)
                    .ghost()
                    .small()
                    .icon_only()
                    .tooltip("保存当前 SQL 到库")
                    .clicked()
            {
                actions.push(Action::SaveCurrentSql(id));
            }
            if tab.result.is_some() {
                let export = ui
                    .button("导出")
                    .small()
                    .outline()
                    .icon(IconName::Download)
                    .tooltip("导出当前结果")
                    .response();
                ui.dropdown_menu(&export).children(|ui| {
                    for format in [ExportFormat::Csv, ExportFormat::Json, ExportFormat::Sql] {
                        if ui
                            .menu_item(format!("导出为 {}…", format.label()))
                            .clicked()
                        {
                            actions.push(Action::ExportTabAs(id, format));
                        }
                    }
                });
            } else {
                ui.button("导出")
                    .small()
                    .outline()
                    .icon(IconName::Download)
                    .disabled(true);
            }
            let more = ui
                .button("")
                .icon(IconName::More)
                .ghost()
                .small()
                .icon_only()
                .tooltip("批量关闭标签页")
                .response();
            ui.dropdown_menu(&more).children(|ui| {
                if ui.menu_item("关闭当前").clicked() {
                    actions.push(Action::CloseTab(id));
                }
                if ui.menu_item("关闭其他").clicked() {
                    actions.push(Action::CloseOtherTabs(id));
                }
                if ui.menu_item("关闭右侧").clicked() {
                    actions.push(Action::CloseTabsAfter(id));
                }
                ui.menu_separator();
                if ui.menu_item("关闭全部").danger().clicked() {
                    actions.push(Action::CloseAllTabs);
                }
            });
        });
}

/// 在文本里查找所有匹配位置，ASCII 字母不区分大小写。
fn find_matches(haystack: &str, needle: &str) -> Vec<usize> {
    if needle.is_empty() {
        return Vec::new();
    }
    let hay = haystack.as_bytes();
    let pat = needle.as_bytes();
    let mut out = Vec::new();
    let mut index = 0;
    while index + pat.len() <= hay.len() {
        if haystack.is_char_boundary(index)
            && hay[index..index + pat.len()].eq_ignore_ascii_case(pat)
        {
            out.push(index);
            index += pat.len();
        } else {
            index += 1;
        }
    }
    out
}

/// 把全部匹配替换成新文本。
fn replace_all_matches(text: &str, needle: &str, replacement: &str) -> String {
    let matches = find_matches(text, needle);
    if matches.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for at in matches {
        out.push_str(&text[last..at]);
        out.push_str(replacement);
        last = at + needle.len();
    }
    out.push_str(&text[last..]);
    out
}

fn editor(
    ui: &mut Ui<'_>,
    tab: &mut Tab,
    mut conn: Option<&mut ConnState>,
    completion: &mut Option<Completion>,
    kick: &mut bool,
    actions: &mut Vec<Action>,
) {
    let id = tab.id;
    let t = ui.theme();

    // 上一帧写回的补全文本，在这一帧补一次重绘请求，结果立刻显示。
    if std::mem::take(kick) {
        ui.request_repaint();
        // 布局在下一趟才落定，再排一帧。
        ui.request_repaint_after(Duration::from_millis(16));
    }

    // 补全弹层要先于输入框取走上下键、Enter、Tab 与 Esc，否则会被输入框消费掉。
    let mut accepted = false;
    let mut picked_by_click: Option<usize> = None;
    let mut accept: Option<String> = None;
    let run_shortcut = command_enter(ui);
    if let Some(state) = completion
        .as_mut()
        .filter(|c| c.tab == id && !c.items.is_empty())
    {
        if ui.take_key(Key::Escape) {
            state.suppressed = true;
            state.items.clear();
        } else {
            let count = state.items.len();
            if ui.take_key(Key::Down) {
                state.pick = (state.pick + 1) % count;
                ui.request_repaint_after(Duration::from_millis(16));
            }
            if ui.take_key(Key::Up) {
                state.pick = (state.pick + count - 1) % count;
                ui.request_repaint_after(Duration::from_millis(16));
            }
            if !run_shortcut && (ui.take_key(Key::Enter) || ui.take_key(Key::Tab)) {
                accept = state.items.get(state.pick).map(|(text, _)| text.clone());
            }
        }
    }

    // 编辑器内查找替换：Ctrl+F 打开，Esc 关闭。
    let mut focus_find = false;
    if ui.shortcut_pressed(Shortcut::command('f')) {
        tab.find_sql_open = true;
        focus_find = true;
    }
    if ui.shortcut_pressed(Shortcut::command('h')) {
        tab.find_sql_open = true;
        focus_find = true;
    }
    if tab.find_sql_open && ui.take_key(Key::Escape) {
        tab.find_sql_open = false;
    }
    let match_count = find_matches(&tab.sql, &tab.find_sql).len();
    let mut find_prev = false;
    let mut find_next = false;
    let mut replace_one = false;
    let mut replace_all = false;

    let placeholder = "在这里输入 SQL，Ctrl+Enter 执行；输入关键字、表名或字段名会有提示";
    let input = ui
        .container(
            Style::column()
                .w_fill()
                .h_fill()
                .bg(t.background)
                .px(10)
                .py(6),
        )
        .children(|ui| {
            if tab.find_sql_open {
                ui.container(Style::row().w_fill().pb(4).gap(6).items_center())
                    .children(|ui| {
                        ui.container(Style::row().w(190)).children(|ui| {
                            let response = ui
                                .text_input(&mut tab.find_sql)
                                .placeholder("查找")
                                .small()
                                .w_fill()
                                .response();
                            if focus_find {
                                ui.focus(&response);
                            }
                        });
                        ui.container(Style::row().w(160)).children(|ui| {
                            ui.text_input(&mut tab.replace_sql)
                                .placeholder("替换为")
                                .small()
                                .w_fill();
                        });
                        if ui
                            .button("")
                            .icon(IconName::ChevronUp)
                            .ghost()
                            .small()
                            .icon_only()
                            .tooltip("上一个")
                            .disabled(match_count == 0)
                            .clicked()
                        {
                            find_prev = true;
                        }
                        if ui
                            .button("")
                            .icon(IconName::ChevronDown)
                            .ghost()
                            .small()
                            .icon_only()
                            .tooltip("下一个")
                            .disabled(match_count == 0)
                            .clicked()
                        {
                            find_next = true;
                        }
                        ui.text(format!("{match_count} 处")).text_sm().muted();
                        if ui
                            .button("替换")
                            .small()
                            .outline()
                            .disabled(match_count == 0)
                            .clicked()
                        {
                            replace_one = true;
                        }
                        if ui
                            .button("全部替换")
                            .small()
                            .outline()
                            .disabled(match_count == 0)
                            .clicked()
                        {
                            replace_all = true;
                        }
                        ui.spacer();
                        if ui
                            .button("")
                            .icon(IconName::Close)
                            .ghost()
                            .small()
                            .icon_only()
                            .tooltip("关闭查找")
                            .clicked()
                        {
                            tab.find_sql_open = false;
                        }
                    });
            }
            ui.text_input(&mut tab.sql)
                .multiline(12)
                .mono()
                .no_wrap()
                .h_fill()
                .placeholder(placeholder)
                .response()
        });

    if tab.find_sql_open {
        let matches = find_matches(&tab.sql, &tab.find_sql);
        let needle_len = tab.find_sql.len();
        let ordered = ui
            .text_selection(&input)
            .map(|selection| {
                (
                    selection.caret.min(selection.anchor),
                    selection.caret.max(selection.anchor),
                )
            });
        let current = ordered.and_then(|(start, end)| {
            matches
                .iter()
                .position(|&at| at == start && at + needle_len == end)
        });
        if replace_all && !matches.is_empty() {
            let replaced = replace_all_matches(&tab.sql, &tab.find_sql, &tab.replace_sql);
            if replaced != tab.sql {
                ui.replace_text(&input, 0..tab.sql.len(), &replaced);
                ui.select_text(&input, 0..0);
                ui.request_repaint_after(Duration::from_millis(16));
            }
            *completion = None;
            return;
        }
        if replace_one && let Some(index) = current {
            let at = matches[index];
            ui.replace_text(&input, at..at + needle_len, &tab.replace_sql);
            let caret = at + tab.replace_sql.len();
            ui.select_text(&input, caret..caret);
            ui.request_repaint_after(Duration::from_millis(16));
            *completion = None;
            return;
        }
        if (find_prev || find_next || replace_one) && !matches.is_empty() {
            let caret = ordered.map_or(0, |(_, end)| end);
            let index = if find_prev {
                current.map_or(matches.len() - 1, |index| {
                    if index == 0 {
                        matches.len() - 1
                    } else {
                        index - 1
                    }
                })
            } else {
                current.map_or_else(
                    || matches.iter().position(|&at| at >= caret).unwrap_or(0),
                    |index| (index + 1) % matches.len(),
                )
            };
            let at = matches[index];
            ui.select_text(&input, at..at + needle_len);
            ui.request_repaint_after(Duration::from_millis(16));
            *completion = None;
            return;
        }
    }

    // Ctrl+Shift+F：格式化选区；没有选区时格式化整段。
    if ui.shortcut_pressed(Shortcut::command('f').shift())
        && completion.as_ref().is_none_or(|state| state.items.is_empty())
    {
        let range = ui
            .text_selection(&input)
            .filter(|selection| selection.caret != selection.anchor)
            .map(|selection| {
                let start = selection.caret.min(selection.anchor).min(tab.sql.len());
                let end = selection.caret.max(selection.anchor).min(tab.sql.len());
                start..end
            })
            .unwrap_or(0..tab.sql.len());
        let source = tab.sql[range.clone()].to_string();
        let formatted = crate::app::format_sql(&source);
        if formatted != source && !formatted.is_empty() {
            let caret = range.start + formatted.len();
            ui.replace_text(&input, range, &formatted);
            ui.select_text(&input, caret..caret);
            ui.request_repaint_after(Duration::from_millis(16));
            *completion = None;
            return;
        }
    }

    // 候选写回文本：走输入框自己的替换，光标跟上，并在下一帧补一次重绘。
    if let (Some(text), Some(state)) = (accept, completion.as_ref()) {
        let range = state.start..state.end.min(tab.sql.len());
        let caret = range.start + text.len();
        ui.replace_text(&input, range, &text);
        ui.select_text(&input, caret..caret);
        ui.request_repaint_after(Duration::from_millis(16));
        *kick = true;
        accepted = true;
    }
    if accepted {
        *completion = None;
    }

    let selection = ui.text_selection(&input).filter(|_| input.focused());

    // Ctrl+Enter：有选区时只执行选中的那段，没有选区执行整段。
    if run_shortcut && !accepted {
        let picked = ui
            .text_selection(&input)
            .filter(|sel| sel.caret != sel.anchor)
            .map(|sel| {
                let (start, end) = if sel.caret < sel.anchor {
                    (sel.caret, sel.anchor)
                } else {
                    (sel.anchor, sel.caret)
                };
                let (start, end) = (start.min(tab.sql.len()), end.min(tab.sql.len()));
                tab.sql[start..end].to_string()
            })
            .filter(|sql| !sql.trim().is_empty());
        match picked {
            Some(sql) => actions.push(Action::RunSql(id, sql)),
            None => actions.push(Action::RunTab(id)),
        }
    }

    match selection {
        Some(selection) if !accepted => {
            let caret = selection.caret;
            let text = &tab.sql[..caret];
            let (word_start, word) = word_at(text);
            let raw = word.rsplit('.').next().unwrap_or(word);
            let segment = raw.trim_start_matches(['"', '`']);
            let segment_start = caret - segment.len();
            let owner = (segment_start > word_start).then(|| &text[word_start..segment_start - 1]);
            let minimum = if owner.is_some() { 1 } else { 2 };
            let suppressed = completion.as_ref().is_some_and(|state| {
                state.tab == id
                    && state.suppressed
                    && state.word == word
                    && state.start == segment_start
            });
            let blank = selection.caret != selection.anchor
                || segment.len() < minimum
                || in_literal_or_comment(text, caret);
            let items = if blank || suppressed {
                Vec::new()
            } else {
                if let (Some(owner), Some(conn)) = (owner, conn.as_deref_mut()) {
                    load_columns(conn, owner);
                }
                sql_candidates(conn.as_deref(), segment, owner)
            };
            let pick = match completion.as_ref() {
                Some(state) if state.start == segment_start && state.word == word => {
                    state.pick.min(items.len().saturating_sub(1))
                }
                _ => 0,
            };
            *completion = Some(Completion {
                tab: id,
                start: segment_start,
                end: caret,
                word: word.to_string(),
                pick,
                items,
                suppressed,
            });

            // 在光标下方画出候选列表。
            if let Some(state) = completion.as_ref().filter(|c| !c.items.is_empty()) {
                let items = state.items.clone();
                let pick = state.pick;
                let at = Place::At(
                    selection.caret_rect.x,
                    selection.caret_rect.y + selection.caret_rect.h,
                );
                ui.overlay(at)
                    .w(300.0)
                    .rounded_md()
                    .bordered()
                    .shadow_md()
                    .bg_surface()
                    .p(4)
                    .gap(1)
                    .children(|ui| {
                        for (index, (text, detail)) in items.iter().enumerate() {
                            let label = format!("{text}    {detail}");
                            let button = ui.button(label);
                            let button = if index == pick {
                                button.primary().small()
                            } else {
                                button.ghost().small()
                            };
                            if button.clicked() {
                                picked_by_click = Some(index);
                            }
                        }
                    });
            }
        }
        _ => *completion = None,
    }

    if let Some(index) = picked_by_click {
        if let Some(state) = completion.as_ref() {
            if let Some((text, _)) = state.items.get(index).cloned() {
                let range = state.start..state.end.min(tab.sql.len());
                let caret = range.start + text.len();
                ui.replace_text(&input, range, &text);
                ui.select_text(&input, caret..caret);
                ui.request_repaint_after(Duration::from_millis(16));
                *kick = true;
            }
        }
        *completion = None;
    }
}

/// 光标前正在输入的词：由字母、数字、下划线和点组成。
fn word_at(text: &str) -> (usize, &str) {
    let mut start = text.len();
    for (index, ch) in text.char_indices().rev() {
        if ch.is_alphanumeric() || ch == '_' || ch == '.' || ch == '"' || ch == '`' {
            start = index;
        } else {
            break;
        }
    }
    (start, &text[start..])
}

/// 用到某张表的字段时，先把它的列读进来。
fn load_columns(conn: &mut ConnState, table: &str) {
    if conn.columns.keys().any(|(_, name)| name == table) {
        return;
    }
    let schema = conn
        .tables
        .iter()
        .find(|(_, tables)| tables.iter().any(|entry| entry.name == table))
        .map(|(schema, _)| schema.clone());
    if let Some(schema) = schema {
        conn.request_columns(&schema, table);
    }
}

/// 光标是否在字符串或注释里，那里不做补全。
fn in_literal_or_comment(text: &str, caret: usize) -> bool {
    let mut chars = text[..caret.min(text.len())].chars().peekable();
    let (mut quote, mut block, mut line) = (false, false, false);
    while let Some(ch) = chars.next() {
        if line {
            if ch == '\n' {
                line = false;
            }
        } else if block {
            if ch == '*' && chars.peek() == Some(&'/') {
                chars.next();
                block = false;
            }
        } else if quote {
            if ch == '\'' {
                if chars.peek() == Some(&'\'') {
                    chars.next();
                } else {
                    quote = false;
                }
            }
        } else if ch == '\'' {
            quote = true;
        } else if ch == '-' && chars.peek() == Some(&'-') {
            chars.next();
            line = true;
        } else if ch == '/' && chars.peek() == Some(&'*') {
            chars.next();
            block = true;
        }
    }
    quote || block || line
}

/// 常见关键字。
const SQL_KEYWORDS: &[&str] = &[
    "select",
    "from",
    "where",
    "and",
    "or",
    "not",
    "null",
    "is",
    "in",
    "like",
    "between",
    "exists",
    "as",
    "distinct",
    "group by",
    "order by",
    "having",
    "limit",
    "offset",
    "join",
    "left join",
    "right join",
    "inner join",
    "outer join",
    "on",
    "union",
    "union all",
    "all",
    "case",
    "when",
    "then",
    "else",
    "end",
    "insert into",
    "values",
    "update",
    "set",
    "delete from",
    "create table",
    "create view",
    "create index",
    "drop table",
    "drop view",
    "alter table",
    "add column",
    "primary key",
    "foreign key",
    "references",
    "unique",
    "default",
    "check",
    "auto_increment",
    "begin",
    "commit",
    "rollback",
    "transaction",
    "explain",
    "analyze",
    "with",
    "pragma",
    "desc",
    "describe",
    "show tables",
    "asc",
    "if",
];

/// 常用函数。
const SQL_FUNCTIONS: &[&str] = &[
    "count",
    "sum",
    "avg",
    "min",
    "max",
    "coalesce",
    "cast",
    "round",
    "length",
    "substr",
    "trim",
    "upper",
    "lower",
    "now",
    "date",
    "strftime",
    "ifnull",
    "nullif",
    "abs",
];

/// 按前缀整理候选：关键字与函数，连接里的 Schema、表、字段。
fn sql_candidates(
    conn: Option<&ConnState>,
    prefix: &str,
    owner: Option<&str>,
) -> Vec<(String, String)> {
    let needle = prefix.to_lowercase();
    let mut hits: Vec<(u8, String, String)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut push = |rank: u8, text: &str, detail: String| {
        let lower = text.to_lowercase();
        if !lower.starts_with(&needle) || lower == needle {
            return;
        }
        if !seen.insert(lower) {
            return;
        }
        hits.push((rank, text.to_string(), detail));
    };

    match owner {
        // 表名之后只提示该表的字段。
        Some(owner) => {
            if let Some(conn) = conn {
                for ((_, table), columns) in &conn.columns {
                    if table != owner {
                        continue;
                    }
                    for column in columns {
                        push(
                            2,
                            &column.name,
                            format!("{table} · {}", column.data_type),
                        );
                    }
                }
            }
        }
        None => {
            for keyword in SQL_KEYWORDS {
                push(0, keyword, String::from("关键字"));
            }
            for function in SQL_FUNCTIONS {
                push(0, function, String::from("函数"));
            }
            if let Some(conn) = conn {
                for schema in &conn.schemas {
                    push(1, schema, String::from("Schema"));
                }
                for (_schema, tables) in &conn.tables {
                    for table in tables {
                        let detail = if table.is_view { "视图" } else { "表" };
                        push(1, &table.name, String::from(detail));
                    }
                }
                for ((_schema, table), columns) in &conn.columns {
                    for column in columns {
                        push(2, &column.name, format!("{table} · {}", column.data_type));
                    }
                }
            }
        }
    }

    hits.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.len().cmp(&b.1.len()))
            .then(a.1.cmp(&b.1))
    });
    hits.truncate(8);
    hits.into_iter().map(|(_, text, detail)| (text, detail)).collect()
}

fn results(
    ui: &mut Ui<'_>,
    tab: &mut Tab,
    kind: DbKind,
    row_edit: &mut Option<RowEdit>,
    actions: &mut Vec<Action>,
) {
    let id = tab.id;
    let t = ui.theme();
    let editing = row_edit.as_ref().is_some_and(|edit| edit.tab == id);
    let matches = result_matches(tab);
    ui.column().w_fill().h_fill().children(|ui| {
        ui.row()
            .w_fill()
            .px(12)
            .py(5)
            .gap(10)
            .items_center()
            .bg(t.background.mix(t.foreground, 0.02))
            .children(|ui| {
                match &tab.result {
                    Some(result) => {
                        ui.text(format!("结果 · {} 行", result.rows.len()))
                            .text_sm()
                            .muted();
                        if let Some(affected) = result.affected_rows {
                            ui.badge(format_args!("影响 {affected} 行"));
                        }
                        if result.truncated {
                            ui.badge("已截断").warning();
                        }
                        if let Some(notice) = &result.notice {
                            ui.text(notice.clone()).text_sm().muted();
                        }
                    }
                    None => {
                        ui.text("结果").text_sm().muted();
                    }
                }
                if tab.kind == TabKind::Query
                    && tab
                        .result
                        .as_ref()
                        .is_some_and(|result| !result.columns.is_empty())
                {
                    ui.icon(IconName::Search);
                    ui.container(Style::row().w(160)).children(|ui| {
                        ui.text_input(&mut tab.find)
                            .placeholder("在结果中查找")
                            .small()
                            .clearable()
                            .w_fill();
                    });
                    if let Some(matches) = &matches {
                        ui.badge(format!("{} 行匹配", matches.len())).primary();
                    }
                }
                if editing {
                    ui.badge("行内编辑").primary();
                    if ui.button("保存").small().primary().clicked() {
                        actions.push(Action::SaveTab(id));
                    }
                    if ui.button("取消").small().outline().clicked() {
                        actions.push(Action::CancelRowEdit);
                    }
                }
                ui.spacer();
                if tab.kind == TabKind::Table {
                    ui.icon(IconName::Filter);
                    ui.container(Style::row().w(250)).children(|ui| {
                        if ui
                            .text_input(&mut tab.filter)
                            .placeholder("WHERE 条件，例如 age > 20")
                            .w_fill()
                            .submitted()
                        {
                            tab.page = 0;
                            actions.push(Action::RefreshTab(id));
                        }
                    });
                    if ui.button("应用筛选").small().outline().clicked() {
                        tab.page = 0;
                        actions.push(Action::RefreshTab(id));
                    }
                }
            });
        if let Some(error) = &tab.error {
            ui.container(Style::row().w_fill().px(12).py(4))
                .children(|ui| {
                    ui.alert(error.clone()).danger();
                });
        }
        let has_grid = tab
            .result
            .as_ref()
            .is_some_and(|result| !result.columns.is_empty());
        let has_result = tab.result.is_some();
        let affected = tab.result.as_ref().and_then(|result| result.affected_rows);
        if has_grid {
            grid(ui, tab, kind, row_edit, actions, matches.as_deref());
        } else if has_result {
            if let Some(affected) = affected {
                ui.container(Style::column().w_fill().h_fill().center())
                    .children(|ui| {
                        ui.text(format_args!("执行成功，影响 {affected} 行"))
                            .muted();
                    });
            } else {
                ui.empty("没有结果集").icon(IconName::Table);
            }
        } else if !tab.running && tab.error.is_none() {
            ui.empty("执行 SQL 查看结果")
                .icon(IconName::Table)
                .description("按 Ctrl+Enter 运行当前编辑器中的语句。");
        }
        if tab.kind == TabKind::Table {
            pagination(ui, tab, actions);
        }
    });
}

fn grid(
    ui: &mut Ui<'_>,
    tab: &mut Tab,
    _kind: DbKind,
    row_edit: &mut Option<RowEdit>,
    actions: &mut Vec<Action>,
    matches: Option<&[usize]>,
) {
    let id = tab.id;
    let is_table = tab.kind == TabKind::Table;
    let editing = row_edit
        .as_ref()
        .filter(|edit| edit.tab == id)
        .map(|edit| edit.row);
    let mut cell_commit: Option<(usize, usize)> = None;
    let mut sort: Option<Sort> = tab.sort;
    let mut selected = tab.selected_rows.clone();
    // 查找只影响显示：表格里的行号是可见位置，操作时再映射回真实行号。
    let row_of = |display: usize| matches.and_then(|list| list.get(display).copied()).unwrap_or(display);
    let display_of = |rows: &BTreeSet<usize>| -> BTreeSet<usize> {
        match matches {
            Some(list) => {
                let positions: std::collections::HashMap<usize, usize> =
                    list.iter().enumerate().map(|(place, &row)| (row, place)).collect();
                rows.iter()
                    .filter_map(|row| positions.get(row).copied())
                    .collect()
            }
            None => rows.clone(),
        }
    };
    selected = display_of(&selected);
    let sort_changed;
    let numeric;
    let activated;
    let hovered;
    let response;
    {
        let result = tab.result.as_ref().unwrap();
        numeric = (0..result.columns.len())
            .map(|index| {
                !result.rows.is_empty()
                    && result.rows.iter().all(|row| {
                        row.get(index)
                            .and_then(|value| value.as_deref())
                            .is_none_or(|text| text.trim().parse::<f64>().is_ok())
                    })
            })
            .collect::<Vec<bool>>();
        let mut columns: Vec<TableColumn<'_>> = Vec::with_capacity(result.columns.len() + 1);
        columns.push(TableColumn::new("#").w(58).align(Align::End));
        for (index, column) in result.columns.iter().enumerate() {
            let header = column.name.chars().count();
            let sample = result
                .rows
                .iter()
                .take(40)
                .filter_map(|row| row.get(index).and_then(|value| value.as_deref()))
                .map(|value| value.chars().count())
                .max()
                .unwrap_or(0);
            let width = ((header.max(sample) as f32) * 9.0 + 28.0).clamp(88.0, 300.0) as i32;
            columns.push(
                TableColumn::new(&column.name)
                    .w(width)
                    .resizable()
                    .sortable()
                    .align(if numeric[index] {
                        Align::End
                    } else {
                        Align::Start
                    }),
            );
        }
        let rows = matches.map_or(result.rows.len(), |list| list.len());
        let row_height = if editing.is_some() { 32.0 } else { 24.0 };
        let theme = ui.theme();
        let line = theme.border.mix(theme.background, 0.35);
        let table = ui
            .table(&columns, rows)
            .h_fill()
            .row_height(row_height)
            .sort(&mut sort)
            .selection(&mut selected)
            .show(|row, index| {
                let original = row_of(index);
                row.cell(|ui| {
                    grid_cell(ui, line, Align::End, |ui| {
                        ui.text(index + 1).muted().text_sm();
                    });
                });
                if let Some(values) = result.rows.get(original) {
                    if editing == Some(original) {
                        if let Some(edit) = row_edit.as_mut() {
                            for column in 0..result.columns.len() {
                                row.cell(|ui| {
                                    grid_cell(ui, line, Align::Start, |ui| {
                                        if inline_cell(ui, edit, column) {
                                            cell_commit = Some((original, column));
                                        }
                                    });
                                });
                            }
                            edit.fresh = false;
                            return;
                        }
                    }
                    for (index_cell, value) in values.iter().enumerate() {
                        let align = if numeric[index_cell] {
                            Align::End
                        } else {
                            Align::Start
                        };
                        row.cell(|ui| {
                            grid_cell(ui, line, align, |ui| match value {
                                Some(text) => {
                                    ui.text(text).mono().text_sm();
                                }
                                None => {
                                    ui.text("NULL").muted().text_sm();
                                }
                            });
                        });
                    }
                }
            });
        sort_changed = table.sort_changed();
        activated = table.activated();
        hovered = table.hovered();
        response = table.response();
    }
    tab.sort = sort;
    if response.secondary_clicked() {
        // 右键落在未选中的行上时，先切换选中，再弹菜单。
        if let Some(row) = hovered {
            selected.clear();
            selected.insert(row);
        }
    }
    tab.selected_rows = if matches.is_some() {
        selected.iter().filter_map(|&place| matches.and_then(|list| list.get(place).copied())).collect()
    } else {
        selected
    };
    if let Some((row, column)) = cell_commit {
        actions.push(Action::CommitCell {
            tab: id,
            row,
            column,
        });
    }
    if let Some(row) = activated {
        if is_table {
            actions.push(Action::BeginRowEdit(id, row_of(row)));
        } else {
            actions.push(Action::ShowRowDetail(id, row_of(row)));
        }
    }
    let first_selected = tab.selected_rows.iter().next().copied();
    let selected_rows = tab.selected_rows.clone();
    let total_rows = tab.result.as_ref().map_or(0, |result| result.rows.len());
    ui.context_menu(&response).children(|ui| {
        if ui
            .menu_item("复制该行")
            .icon(IconName::Copy)
            .disabled(first_selected.is_none())
            .clicked()
        {
            if let (Some(row), Some(result)) = (first_selected, tab.result.as_ref()) {
                actions.push(Action::CopyText(rows_tsv(result, &[row], false)));
            }
        }
        if ui
            .menu_item(format_args!("复制选中 {} 行（含表头）", selected_rows.len()))
            .icon(IconName::Copy)
            .disabled(selected_rows.is_empty())
            .clicked()
        {
            if let Some(result) = tab.result.as_ref() {
                let rows: Vec<usize> = selected_rows.iter().copied().collect();
                actions.push(Action::CopyText(rows_tsv(result, &rows, true)));
            }
        }
        if ui
            .menu_item(format_args!("复制全部 {total_rows} 行（含表头）"))
            .icon(IconName::Copy)
            .disabled(total_rows == 0)
            .clicked()
        {
            if let Some(result) = tab.result.as_ref() {
                let rows: Vec<usize> = (0..total_rows).collect();
                actions.push(Action::CopyText(rows_tsv(result, &rows, true)));
            }
        }
        ui.menu_separator();
        for format in [ExportFormat::Csv, ExportFormat::Json, ExportFormat::Sql] {
            if ui
                .menu_item(format_args!(
                    "导出选中 {} 行为 {}…",
                    selected_rows.len(),
                    format.label()
                ))
                .icon(IconName::Download)
                .disabled(selected_rows.is_empty())
                .clicked()
            {
                let rows: Vec<usize> = selected_rows.iter().copied().collect();
                actions.push(Action::ExportRowsAs(id, rows, format));
            }
        }
        ui.menu_separator();
        if ui
            .menu_item("查看行详情…")
            .icon(IconName::Eye)
            .disabled(first_selected.is_none())
            .clicked()
        {
            if let Some(row) = first_selected {
                actions.push(Action::ShowRowDetail(id, row));
            }
        }
        if ui
            .menu_item("行内编辑该行")
            .icon(IconName::Edit)
            .disabled(!is_table || first_selected.is_none())
            .clicked()
        {
            if let Some(row) = first_selected {
                actions.push(Action::BeginRowEdit(id, row));
            }
        }
        if ui
            .menu_item("弹窗编辑该行…")
            .icon(IconName::Edit)
            .disabled(!is_table || first_selected.is_none())
            .clicked()
        {
            if let Some(row) = first_selected {
                actions.push(Action::EditRow(id, row));
            }
        }
        if ui
            .menu_item("以此行新建")
            .icon(IconName::Copy)
            .disabled(!is_table || first_selected.is_none())
            .clicked()
        {
            if let Some(row) = first_selected {
                actions.push(Action::DuplicateRow(id, row));
            }
        }
        if ui
            .menu_item("插入新行")
            .icon(IconName::Plus)
            .disabled(!is_table)
            .clicked()
        {
            actions.push(Action::InsertRow(id));
        }
        ui.menu_separator();
        if ui
            .menu_item(format_args!("删除选中 {} 行", selected_rows.len()))
            .icon(IconName::Trash)
            .danger()
            .disabled(!is_table || selected_rows.is_empty())
            .clicked()
        {
            actions.push(Action::AskDeleteRows(id));
        }
        ui.menu_separator();
        if ui.menu_item("刷新").icon(IconName::Refresh).clicked() {
            actions.push(Action::RefreshTab(id));
        }
    });
    if sort_changed {
        if is_table {
            actions.push(Action::RefreshTab(id));
        } else if let Some(sort) = sort {
            if let Some(result) = tab.result.as_mut() {
                let column = sort.column.saturating_sub(1);
                if column < result.columns.len() {
                    let numeric = numeric.get(column).copied().unwrap_or(false);
                    result.rows.sort_by(|a, b| {
                        let left = a.get(column).cloned().flatten();
                        let right = b.get(column).cloned().flatten();
                        let ordering = if numeric {
                            let left = left.as_deref().and_then(|v| v.trim().parse::<f64>().ok());
                            let right = right.as_deref().and_then(|v| v.trim().parse::<f64>().ok());
                            left.partial_cmp(&right)
                                .unwrap_or(std::cmp::Ordering::Equal)
                        } else {
                            left.cmp(&right)
                        };
                        sort.order(ordering)
                    });
                }
            }
        }
    }
}

/// 结果里命中查找关键字的行号；关键字为空时返回 `None`。
fn result_matches(tab: &Tab) -> Option<Vec<usize>> {
    let needle = tab.find.trim().to_lowercase();
    if needle.is_empty() {
        return None;
    }
    let result = tab.result.as_ref()?;
    Some(
        result
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                row.iter().any(|value| {
                    value
                        .as_deref()
                        .is_some_and(|text| text.to_lowercase().contains(&needle))
                })
            })
            .map(|(index, _)| index)
            .collect(),
    )
}

/// 把若干行拼成 TSV，NULL 写成空字符串，便于直接粘进表格软件。
fn rows_tsv(result: &QueryResult, rows: &[usize], header: bool) -> String {
    let mut out = String::new();
    if header {
        let names: Vec<&str> = result
            .columns
            .iter()
            .map(|column| column.name.as_str())
            .collect();
        out.push_str(&names.join("\t"));
        out.push('\n');
    }
    for row in rows {
        let Some(values) = result.rows.get(*row) else {
            continue;
        };
        for (index, value) in values.iter().enumerate() {
            if index > 0 {
                out.push('\t');
            }
            if let Some(text) = value {
                out.push_str(&text.replace(['\t', '\n'], " "));
            }
        }
        out.push('\n');
    }
    out
}

/// 单元格内容，并在右侧和底部画出 1px 网格线。
fn grid_cell<'a>(
    ui: &mut Ui<'a>,
    line: cpui::Color,
    align: Align,
    content: impl FnOnce(&mut Ui<'a>),
) {
    let mut style = Style::row().w_fill().h_fill().items_center();
    if matches!(align, Align::End) {
        style = style.justify_end();
    }
    ui.container(style).children(|ui| {
        ui.container(
            Style::default()
                .absolute()
                .left(0.0)
                .right(0.0)
                .bottom(0.0)
                .h(1.0)
                .bg(line),
        );
        ui.container(
            Style::default()
                .absolute()
                .right(0.0)
                .top(0.0)
                .bottom(0.0)
                .w(1.0)
                .bg(line),
        );
        content(ui);
    });
}

/// 渲染行内编辑的一个单元格，返回这一格是否需要写回数据库。
fn inline_cell(ui: &mut Ui<'_>, edit: &mut RowEdit, column: usize) -> bool {
    let Some(info) = edit.columns.get(column).cloned() else {
        return false;
    };
    let Some(value) = edit.values.get_mut(column) else {
        return false;
    };
    if info.primary_key {
        // 主键不在这里改，避免改完后定位不到这一行。
        ui.text(value.clone()).mono().text_sm().muted();
        return false;
    }
    let data_type = info.data_type.to_ascii_lowercase();
    let autofocus = edit.fresh && column == 0;
    if data_type.contains("bool") {
        let mut on = parse_bool_text(value);
        let response = ui.switch(&mut on, "").response();
        if response.changed() {
            *value = if on {
                String::from("true")
            } else {
                String::from("false")
            };
            edit.nulls[column] = false;
            return true;
        }
        return false;
    }
    if is_integer_column(&data_type) {
        let mut number: i64 = value.trim().parse().unwrap_or(0);
        let response = ui
            .number_input(&mut number, i64::MIN..=i64::MAX)
            .small()
            .w_fill()
            .response();
        if response.changed() {
            *value = number.to_string();
            edit.nulls[column] = false;
            return true;
        }
        return false;
    }
    if data_type == "date" {
        let mut date = parse_date_text(value);
        let response = ui.date_picker(&mut date).w_fill().response();
        if response.changed() {
            if let Some(date) = date {
                *value = date.to_string();
                edit.nulls[column] = false;
                return true;
            }
        }
        return false;
    }
    let placeholder = if edit.nulls[column] {
        String::from("NULL")
    } else {
        String::new()
    };
    let input = ui
        .text_input(value)
        .small()
        .mono()
        .w_fill()
        .placeholder(placeholder);
    let input = if autofocus { input.autofocus() } else { input };
    let response = input.response();
    if response.changed() {
        edit.nulls[column] = false;
    }
    response.submitted() || response.lost_focus()
}

/// 整数类型的列用数字输入框。
fn is_integer_column(data_type: &str) -> bool {
    data_type.contains("int") || data_type.contains("serial")
}

fn parse_bool_text(text: &str) -> bool {
    matches!(
        text.trim().to_ascii_lowercase().as_str(),
        "t" | "true" | "1"
    )
}

/// 从 `2026-03-09` 或 `2026-03-09 12:00:00` 里取出日期。
fn parse_date_text(text: &str) -> Option<cpui::Date> {
    let mut parts = text.trim().splitn(3, '-');
    let year = parts.next()?.parse().ok()?;
    let month = parts.next()?.parse().ok()?;
    let day = parts
        .next()?
        .split(|ch: char| !ch.is_ascii_digit())
        .next()?
        .parse()
        .ok()?;
    cpui::Date::new(year, month, day)
}

fn pagination(ui: &mut Ui<'_>, tab: &mut Tab, actions: &mut Vec<Action>) {
    let id = tab.id;
    let rows = tab.result.as_ref().map(|r| r.rows.len()).unwrap_or(0);
    let page_size = tab.page_size;
    let total = tab.total;
    let pages = total.map(|total| total.div_ceil(page_size)).unwrap_or(0);
    let t = ui.theme();
    ui.row()
        .w_fill()
        .px(12)
        .py(5)
        .gap(10)
        .items_center()
        .bg(t.background.mix(t.foreground, 0.02))
        .children(|ui| {
            ui.text("每页").text_sm().muted();
            let resized = ui.container(Style::row().w(88)).children(|ui| {
                ui.select(
                    &mut tab.page_size,
                    &[(50usize, "50"), (100, "100"), (200, "200"), (500, "500")],
                )
                .w_fill()
                .changed()
            });
            if resized {
                tab.page = 0;
                actions.push(Action::RefreshTab(id));
            }
            ui.vertical_separator();
            let mut page = tab.page;
            let changed = ui.pagination(&mut page, pages.max(1)).simple().changed();
            if changed && !tab.running {
                tab.page = page;
                actions.push(Action::RefreshTab(id));
            }
            ui.spacer();
            if let Some(total) = total {
                ui.text(format_args!("共 {total} 行 · 本页 {rows} 行"))
                    .text_sm()
                    .muted();
            } else {
                ui.text(format_args!("本页 {rows} 行")).text_sm().muted();
            }
        });
}

fn inspector(
    ui: &mut Ui<'_>,
    connections: &mut [ConnState],
    groups: &[ConnGroup],
    selected: &mut Option<NodeKey>,
    tabs: &mut [Tab],
    active_tab: &mut Option<u64>,
    actions: &mut Vec<Action>,
) {
    let t = ui.theme();
    ui.container(Style::column().w_fill().h_fill().bg(t.background))
        .children(|ui| {
            ui.row()
                .w_fill()
                .px(12)
                .py(8)
                .items_center()
                .children(|ui| {
                    ui.text("属性").text_sm().muted();
                    ui.spacer();
                    if ui
                        .button("")
                        .icon(IconName::Close)
                        .ghost()
                        .small()
                        .icon_only()
                        .tooltip("隐藏属性面板")
                        .clicked()
                    {
                        actions.push(Action::ToggleInspector);
                    }
                });
            ui.separator();
            ui.scroll().fill().children(|ui| {
                ui.container(Style::default().w_fill().p(12))
                    .children(|ui| match selected.clone() {
                        Some(NodeKey::Table {
                            conn,
                            schema,
                            table,
                            ..
                        }) => table_inspector(ui, connections, conn, &schema, &table, actions),
                        Some(NodeKey::Column {
                            conn,
                            schema,
                            table,
                            column,
                        }) => column_inspector(ui, connections, conn, &schema, &table, &column),
                        Some(NodeKey::Connection(id)) | Some(NodeKey::Schema(id, _)) => {
                            connection_inspector(ui, connections, id, actions)
                        }
                        Some(NodeKey::Group(id)) => {
                            group_inspector(ui, groups, connections, id, actions)
                        }
                        None => {
                            let active = active_tab
                                .and_then(|id| tabs.iter().find(|t| t.id == id))
                                .and_then(|t| t.conn);
                            match active {
                                Some(id) => connection_inspector(ui, connections, id, actions),
                                None => {
                                    ui.text("没有选中的对象").muted();
                                    ui.text("在左侧选择连接或表，这里会显示详细信息。")
                                        .muted()
                                        .text_sm();
                                }
                            }
                        }
                    });
            });
        });
}

fn table_inspector(
    ui: &mut Ui<'_>,
    connections: &mut [ConnState],
    conn_id: u64,
    schema: &str,
    table: &str,
    actions: &mut Vec<Action>,
) {
    let Some(conn) = connections.iter_mut().find(|c| c.cfg.id == conn_id) else {
        return;
    };
    let table_comment = conn
        .tables
        .get(schema)
        .and_then(|tables| tables.iter().find(|entry| entry.name == table))
        .map(|entry| entry.comment.clone())
        .unwrap_or_default();
    ui.text(table.to_string());
    ui.text(format_args!("{} / {}", conn.cfg.kind.label(), schema))
        .muted()
        .text_sm();
    if !table_comment.is_empty() {
        ui.text(format_args!("备注：{table_comment}")).text_sm();
    }
    let read_only = conn.cfg.read_only;
    let is_view = conn
        .tables
        .get(schema)
        .and_then(|tables| tables.iter().find(|entry| entry.name == table))
        .is_some_and(|entry| entry.is_view);
    ui.container(Style::default().h(8));
    ui.row().gap(6).children(|ui| {
        if ui.button("打开数据").primary().small().clicked() {
            actions.push(Action::OpenTable(
                conn_id,
                schema.to_string(),
                table.to_string(),
            ));
        }
        if ui.button("生成 SELECT").small().outline().clicked() {
            actions.push(Action::GenerateSelect(
                conn_id,
                schema.to_string(),
                table.to_string(),
            ));
        }
    });
    ui.container(Style::default().h(6));
    if is_view {
        ui.row().gap(6).children(|ui| {
            if ui
                .button("编辑视图")
                .small()
                .outline()
                .disabled(read_only)
                .clicked()
            {
                actions.push(Action::OpenViewEditor(
                    conn_id,
                    schema.to_string(),
                    table.to_string(),
                ));
            }
            if ui.button("定义 SQL").small().outline().clicked() {
                actions.push(Action::ShowDdl(
                    conn_id,
                    schema.to_string(),
                    table.to_string(),
                ));
            }
        });
        ui.container(Style::default().h(6));
        ui.row().gap(6).children(|ui| {
            if ui
                .button("删除视图")
                .small()
                .danger()
                .disabled(read_only)
                .clicked()
            {
                actions.push(Action::AskDropView(
                    conn_id,
                    schema.to_string(),
                    table.to_string(),
                ));
            }
        });
    } else {
        ui.row().gap(6).children(|ui| {
            if ui
                .button("表设计器")
                .small()
                .outline()
                .disabled(read_only)
                .clicked()
            {
                actions.push(Action::OpenTableDesigner(
                    conn_id,
                    schema.to_string(),
                    table.to_string(),
                ));
            }
            if ui
                .button("添加列")
                .small()
                .outline()
                .disabled(read_only)
                .clicked()
            {
                actions.push(Action::OpenAddColumn(
                    conn_id,
                    schema.to_string(),
                    table.to_string(),
                ));
            }
            if ui
                .button("重命名")
                .small()
                .outline()
                .disabled(read_only)
                .clicked()
            {
                actions.push(Action::OpenRenameTable(
                    conn_id,
                    schema.to_string(),
                    table.to_string(),
                ));
            }
        });
        ui.container(Style::default().h(6));
        ui.row().gap(6).children(|ui| {
            if ui.button("建表 SQL").small().outline().clicked() {
                actions.push(Action::ShowDdl(
                    conn_id,
                    schema.to_string(),
                    table.to_string(),
                ));
            }
            if ui
                .button("索引")
                .small()
                .outline()
                .tooltip("查看索引与外键，管理索引")
                .clicked()
            {
                actions.push(Action::ShowIndexes(
                    conn_id,
                    schema.to_string(),
                    table.to_string(),
                ));
            }
            if ui
                .button("清空")
                .small()
                .outline()
                .disabled(read_only)
                .clicked()
            {
                actions.push(Action::AskTruncateTable(
                    conn_id,
                    schema.to_string(),
                    table.to_string(),
                ));
            }
            if ui
                .button("删除表")
                .small()
                .danger()
                .disabled(read_only)
                .clicked()
            {
                actions.push(Action::AskDropTable(
                    conn_id,
                    schema.to_string(),
                    table.to_string(),
                ));
            }
        });
    }
    ui.container(Style::default().h(8));
    ui.separator();
    ui.text("列").text_sm().muted();
    if conn.status.is_ready() {
        conn.request_columns(schema, table);
    }
    let key = (schema.to_string(), table.to_string());
    let columns = conn.columns.get(&key).cloned().unwrap_or_default();
    if columns.is_empty() {
        ui.text("正在读取列信息…").muted().text_sm();
    } else {
        for column in &columns {
            ui.container(Style::row().w_fill().py(4).gap(6).items_center())
                .children(|ui| {
                    ui.text(&column.name).mono().text_sm().w_fill();
                    ui.text(&column.data_type).muted().text_sm();
                    if column.primary_key {
                        ui.badge("PK").primary();
                    }
                    if !column.nullable {
                        ui.badge("NOT NULL");
                    }
                });
            if let Some(default) = &column.default {
                ui.text(format_args!("默认值 {default}")).muted().text_sm();
            }
            if !column.comment.is_empty() {
                ui.text(format_args!("备注 {}", column.comment))
                    .muted()
                    .text_sm();
            }
        }
    }
}

fn column_inspector(
    ui: &mut Ui<'_>,
    connections: &mut [ConnState],
    conn_id: u64,
    schema: &str,
    table: &str,
    column: &str,
) {
    let Some(conn) = connections.iter_mut().find(|c| c.cfg.id == conn_id) else {
        return;
    };
    conn.request_columns(schema, table);
    let key = (schema.to_string(), table.to_string());
    let info = conn
        .columns
        .get(&key)
        .and_then(|columns| columns.iter().find(|c| c.name == column))
        .cloned();
    ui.text(column.to_string());
    ui.text(format_args!("{} / {}", schema, table))
        .muted()
        .text_sm();
    ui.container(Style::default().h(8));
    ui.separator();
    match info {
        Some(info) => {
            ui.text(format_args!("类型：{}", info.data_type)).text_sm();
            ui.text(format_args!(
                "可空：{}",
                if info.nullable { "是" } else { "否" }
            ))
            .text_sm();
            ui.text(format_args!(
                "主键：{}",
                if info.primary_key { "是" } else { "否" }
            ))
            .text_sm();
            if let Some(default) = info.default {
                ui.text(format_args!("默认值：{default}")).text_sm();
            }
            if !info.comment.is_empty() {
                ui.text(format_args!("备注：{}", info.comment)).text_sm();
            }
            ui.container(Style::default().h(8));
            if ui.button("复制列名").small().outline().clicked() {
                // 直接复制，无需应用状态。
                ui.copy_text(column.to_string());
            }
        }
        None => {
            ui.text("正在读取列信息…").muted().text_sm();
        }
    }
}

fn group_inspector(
    ui: &mut Ui<'_>,
    groups: &[ConnGroup],
    connections: &[ConnState],
    id: u64,
    actions: &mut Vec<Action>,
) {
    let Some(group) = groups.iter().find(|group| group.id == id) else {
        ui.text("目录已删除").muted();
        return;
    };
    let conns = connections
        .iter()
        .filter(|conn| conn.cfg.group == Some(id))
        .count();
    let children = groups.iter().filter(|item| item.parent == Some(id)).count();
    ui.column().gap(8).children(|ui| {
        ui.row().gap(8).items_center().children(|ui| {
            ui.icon(IconName::Folder);
            ui.text(group.name.clone());
        });
        ui.text(group_path(groups, Some(id))).text_sm().muted();
        ui.row().gap(6).children(|ui| {
            ui.badge(format_args!("{conns} 个连接"));
            ui.badge(format_args!("{children} 个子目录"));
        });
        ui.container(Style::default().h(4));
        ui.row().gap(6).children(|ui| {
            if ui.button("新建连接").small().outline().clicked() {
                actions.push(Action::NewConnectionInGroup(Some(id)));
            }
            if ui.button("子目录").small().outline().clicked() {
                actions.push(Action::NewGroup(Some(id)));
            }
            if ui.button("重命名").small().outline().clicked() {
                actions.push(Action::RenameGroup(id));
            }
            if ui.button("删除").small().danger().clicked() {
                actions.push(Action::AskDeleteGroup(id));
            }
        });
    });
}

fn connection_inspector(
    ui: &mut Ui<'_>,
    connections: &mut [ConnState],
    conn_id: u64,
    actions: &mut Vec<Action>,
) {
    let Some(conn) = connections.iter().find(|c| c.cfg.id == conn_id) else {
        return;
    };
    let name = conn.cfg.name.clone();
    let kind = conn.cfg.kind;
    let summary = conn.cfg.summary();
    let status = conn.status.clone();
    let info = conn.info.clone();
    let schemas = conn.schemas.len();
    let table_count: usize = conn.tables.values().map(Vec::len).sum();
    let connected = conn.worker.is_some();
    let read_only = conn.cfg.read_only;
    ui.text(name);
    ui.row().gap(6).items_center().children(|ui| {
        ui.text(kind.label()).muted().text_sm();
        if read_only {
            ui.badge("只读连接").warning().icon(IconName::Lock);
        }
    });
    if read_only {
        ui.container(Style::default().h(6));
        ui.alert("该连接已开启只读，只能查询，不能改数据或表结构")
            .warning()
            .icon(IconName::Lock);
    }
    ui.container(Style::default().h(8));
    ui.text(summary).text_sm();
    ui.container(Style::default().h(6));
    match status {
        ConnStatus::Ready => {
            ui.badge("已连接").success();
        }
        ConnStatus::Connecting => {
            ui.badge("连接中…");
        }
        ConnStatus::Error(message) => {
            ui.alert(message).danger();
        }
        ConnStatus::Disconnected => {
            ui.badge("未连接");
        }
    }
    if !info.is_empty() {
        ui.text(format_args!("服务端版本：{info}"))
            .muted()
            .text_sm();
    }
    if schemas > 0 {
        if matches!(kind, DbKind::Sqlite) {
            ui.text(format_args!("表数：{table_count}"))
                .muted()
                .text_sm();
        } else if !conn.tables.is_empty() {
            ui.text(format_args!("已加载 {table_count} 张表"))
                .muted()
                .text_sm();
        }
    }
    if let Some(error) = &conn.schemas_error {
        ui.container(Style::default().h(8));
        ui.alert(format_args!("库 / Schema 列表加载失败：{error}"))
            .danger();
    }
    ui.container(Style::default().h(10));
    ui.row().gap(6).children(|ui| {
        if ui
            .button("连接")
            .primary()
            .small()
            .disabled(connected)
            .clicked()
        {
            actions.push(Action::Connect(conn_id));
        }
        if ui.button("断开").small().disabled(!connected).clicked() {
            actions.push(Action::Disconnect(conn_id));
        }
        if ui.button("编辑").small().outline().clicked() {
            actions.push(Action::EditConnection(conn_id));
        }
        if ui.button("刷新").small().outline().clicked() {
            actions.push(Action::RefreshConnection(conn_id));
        }
    });
    if connected && crate::app::supports_transactions(kind) {
        ui.container(Style::default().h(8));
        ui.separator();
        ui.row().gap(6).items_center().children(|ui| {
            ui.text("事务").text_sm().muted();
            if conn.in_transaction {
                ui.badge("进行中").warning();
                if ui.button("提交").small().primary().clicked() {
                    actions.push(Action::CommitTransaction(conn_id));
                }
                if ui.button("回滚").small().outline().clicked() {
                    actions.push(Action::RollbackTransaction(conn_id));
                }
            } else if ui
                .button("开启事务")
                .small()
                .outline()
                .disabled(read_only)
                .clicked()
            {
                actions.push(Action::BeginTransaction(conn_id));
            }
        });
    }
}

fn status_bar(
    ui: &mut Ui<'_>,
    status: &mut String,
    connections: &mut [ConnState],
    tabs: &mut [Tab],
    active_tab: &mut Option<u64>,
    actions: &mut Vec<Action>,
) {
    let t = ui.theme();
    let active = active_connection(active_tab, tabs)
        .and_then(|id| connections.iter().find(|c| c.cfg.id == id));
    ui.row()
        .w_fill()
        .px(12)
        .py(4)
        .gap(12)
        .items_center()
        .bg(t.background.mix(t.foreground, 0.03))
        .children(|ui| {
            ui.text(status.clone()).text_sm().muted();
            ui.spacer();
            if let Some(conn) = active {
                if conn.status.is_ready() && crate::app::supports_transactions(conn.cfg.kind) {
                    if conn.in_transaction {
                        ui.badge("事务中").warning();
                        if ui.button("提交").small().primary().clicked() {
                            actions.push(Action::CommitTransaction(conn.cfg.id));
                        }
                        if ui.button("回滚").small().outline().clicked() {
                            actions.push(Action::RollbackTransaction(conn.cfg.id));
                        }
                    } else if ui
                        .button("开启事务")
                        .small()
                        .outline()
                        .tooltip("在这条连接上执行 BEGIN，之后的修改需要手动提交")
                        .disabled(conn.cfg.read_only)
                        .clicked()
                    {
                        actions.push(Action::BeginTransaction(conn.cfg.id));
                    }
                    ui.vertical_separator();
                }
                if conn.cfg.read_only {
                    ui.badge("只读连接").warning().icon(IconName::Lock);
                }
                ui.text(conn.cfg.summary()).text_sm().muted();
            }
            ui.text(format_args!("RustDB Studio {}", env!("CARGO_PKG_VERSION")))
                .text_sm()
                .muted();
        });
}

fn connection_dialog(
    ui: &mut Ui<'_>,
    dialog: &mut ConnDialog,
    groups: &[ConnGroup],
    actions: &mut Vec<Action>,
) {
    let title = if dialog.editing.is_some() {
        "编辑连接"
    } else {
        "新建连接"
    };
    let closed = ui.dialog("connection").title(title).children(|ui| {
        ui.column().w_fill().gap(8).children(|ui| {
            ui.form().children(|ui| {
                ui.field("名称").children(|ui| {
                    ui.text_input(&mut dialog.draft.name)
                        .placeholder("例如：本地 SQLite")
                        .w_fill();
                });
                ui.field("类型").children(|ui| {
                    let kinds: Vec<(DbKind, &str)> = DbKind::ALL
                        .iter()
                        .map(|kind| (*kind, kind.label()))
                        .collect();
                    if ui.select(&mut dialog.draft.kind, &kinds).w_fill().changed() {
                        dialog.draft.port = dialog.draft.kind.default_port();
                    }
                });
                ui.field("目录").children(|ui| {
                    let mut options: Vec<(Option<u64>, String)> =
                        vec![(None, String::from("（根目录）"))];
                    for group in groups {
                        options.push((Some(group.id), group.name.clone()));
                    }
                    ui.select(&mut dialog.draft.group, &options).w_fill();
                });
                if dialog.draft.kind.is_file() {
                    let duck = dialog.draft.kind == DbKind::DuckDb;
                    let title = if duck {
                        "选择 DuckDB 数据库"
                    } else {
                        "选择 SQLite 数据库"
                    };
                    let extensions: &[&str] = if duck {
                        &["duckdb", "db"]
                    } else {
                        &["db", "sqlite", "sqlite3"]
                    };
                    ui.field("数据库文件")
                        .description("文件不存在时会自动创建")
                        .children(|ui| {
                            ui.row().w_fill().gap(6).children(|ui| {
                                ui.text_input(&mut dialog.draft.database)
                                    .placeholder("/home/user/data.db")
                                    .w_fill();
                                if ui.button("浏览…").clicked() {
                                    ui.show_file_dialog(
                                        "sqlite-file",
                                        FileDialog::open_file()
                                            .title(title)
                                            .filter(dialog.draft.kind.label(), extensions),
                                    );
                                }
                            });
                            if let Some(path) = ui
                                .file_dialog_result("sqlite-file")
                                .and_then(|paths| paths.first())
                            {
                                dialog.draft.database = path.display().to_string();
                            }
                        });
                } else {
                    let (db_label, db_placeholder, db_hint) = match dialog.draft.kind {
                        DbKind::ClickHouse => ("数据库", "default", "可选，留空使用 default"),
                        _ => ("数据库", "默认数据库", "可选，留空使用服务端默认库"),
                    };
                    ui.field("主机").children(|ui| {
                        ui.row().w_fill().gap(8).children(|ui| {
                            ui.text_input(&mut dialog.draft.host).w_fill();
                            ui.container(Style::row().w(110)).children(|ui| {
                                ui.number_input(&mut dialog.draft.port, 1..=65535).w_fill();
                            });
                        });
                    });
                    ui.field("用户名").children(|ui| {
                        ui.text_input(&mut dialog.draft.user)
                            .placeholder("root")
                            .w_fill();
                    });
                    ui.field("密码").children(|ui| {
                        ui.text_input(&mut dialog.draft.password)
                            .password()
                            .revealable()
                            .w_fill();
                    });
                    ui.field(db_label).description(db_hint).children(|ui| {
                        ui.text_input(&mut dialog.draft.database)
                            .placeholder(db_placeholder)
                            .w_fill();
                    });
                    ui.field("SSL")
                        .description("默认沿用驱动行为；优先：支持就加密；必须：握手失败即报错")
                        .children(|ui| {
                            let options: Vec<(SslMode, &str)> = SslMode::ALL
                                .iter()
                                .map(|mode| (*mode, mode.label()))
                                .collect();
                            ui.select(&mut dialog.draft.ssl_mode, &options).w_fill();
                        });
                    let socket_supported = matches!(
                        dialog.draft.kind,
                        DbKind::MySql
                            | DbKind::MariaDb
                            | DbKind::TiDb
                            | DbKind::OceanBase
                            | DbKind::Postgres
                            | DbKind::Kingbase
                            | DbKind::OpenGauss
                            | DbKind::GaussDb
                    );
                    if socket_supported {
                        ui.field("Unix Socket")
                            .description("可选，填写后优先走本地 socket")
                            .children(|ui| {
                                ui.text_input(&mut dialog.draft.socket)
                                    .placeholder("/var/run/mysqld/mysqld.sock")
                                    .w_fill();
                            });
                    }
                }
            });
            ui.row().w_fill().gap(10).items_center().children(|ui| {
                ui.switch(&mut dialog.draft.save_password, "保存密码到本地");
                if dialog.draft.save_password {
                    ui.switch(&mut dialog.draft.keyring, "存入系统密钥环");
                    ui.text("密钥环不可用时自动退回明文保存")
                        .text_sm()
                        .muted();
                }
            });
            if !dialog.draft.save_password {
                dialog.draft.keyring = false;
            }
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.switch(&mut dialog.draft.read_only, "只读连接");
                ui.text("开启后只能执行查询，不能改数据或表结构")
                    .text_sm()
                    .muted();
            });
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text("查询超时").text_sm().muted();
                ui.container(Style::row().w(128)).children(|ui| {
                    ui.number_input(&mut dialog.draft.timeout_secs, 0..=3600)
                        .w_fill();
                });
                ui.text("秒，0 表示不限；超时后自动中断")
                    .text_sm()
                    .muted();
            });
            if !dialog.draft.kind.is_file() {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text("连接超时").text_sm().muted();
                    ui.container(Style::row().w(128)).children(|ui| {
                        ui.number_input(&mut dialog.draft.connect_timeout_secs, 0..=600)
                            .w_fill();
                    });
                    ui.text("秒，0 表示使用驱动默认值")
                        .text_sm()
                        .muted();
                });
            }
            if dialog.testing {
                ui.alert("正在测试连接…").warning();
            }
            if let Some((ok, message)) = &dialog.test_result {
                if *ok {
                    ui.alert(format_args!("连接成功：{message}")).success();
                } else {
                    ui.alert(format_args!("连接失败：{message}")).danger();
                }
            }
            if let Some(error) = &dialog.error {
                ui.alert(error.clone()).danger();
            }
            ui.container(Style::default().h(6));
            ui.row().w_fill().justify_end().gap(8).children(|ui| {
                if ui
                    .button("测试连接")
                    .small()
                    .outline()
                    .disabled(dialog.testing)
                    .clicked()
                {
                    actions.push(Action::TestConnection);
                }
                ui.spacer();
                if ui.button("取消").clicked() {
                    ui.close_dialog("connection");
                }
                if ui.button("保存").clicked() {
                    actions.push(Action::SaveConnection { connect: false });
                }
                if ui.button("保存并连接").primary().clicked() {
                    actions.push(Action::SaveConnection { connect: true });
                }
            });
        });
    });
    let _ = closed;
}

fn confirm_dialog(
    ui: &mut Ui<'_>,
    connections: &mut [ConnState],
    confirm: &mut Option<Confirm>,
    actions: &mut Vec<Action>,
) {
    let Some(pending) = confirm.clone() else {
        return;
    };
    // alert_dialog 不会自己打开，需要先登记为打开状态。
    if !ui.is_dialog_open("confirm") {
        ui.open_dialog("confirm");
    }
    let (title, description) = match &pending {
        Confirm::DeleteConnection(id) => {
            let name = connections
                .iter()
                .find(|c| c.cfg.id == *id)
                .map(|c| c.cfg.name.clone())
                .unwrap_or_else(|| String::from("该连接"));
            (
                format!("删除连接「{name}」？"),
                String::from("连接配置与相关标签页会被移除，数据库本身不受影响。"),
            )
        }
        Confirm::DropTable { schema, table, .. } => (
            format!("删除表「{table}」？"),
            format!("表 {schema} / {table} 及其中的所有数据都会被永久删除。"),
        ),
        Confirm::TruncateTable { schema, table, .. } => (
            format!("清空表「{table}」？"),
            format!("表 {schema} / {table} 中的全部数据会被删除，表结构保留。"),
        ),
        Confirm::DropColumn { table, column, .. } => (
            format!("删除列「{column}」？"),
            format!("表 {table} 的该列及其数据会被永久删除。"),
        ),
        Confirm::DropIndex {
            table, name, ..
        } => (
            format!("删除索引「{name}」？"),
            format!("索引会从表 {table} 上移除，不影响表中的数据。"),
        ),
        Confirm::DropForeignKey {
            table, name, ..
        } => (
            format!("删除外键「{name}」？"),
            format!("外键约束会从表 {table} 上移除，已存储的数据不受影响。"),
        ),
        Confirm::DropView { schema, view, .. } => (
            format!("删除视图「{view}」？"),
            format!("视图 {schema} / {view} 会被永久删除，底层表的数据不受影响。"),
        ),
        Confirm::DeleteRows(_) => (
            String::from("删除选中的行？"),
            String::from("被删除的行无法恢复。"),
        ),
        Confirm::DropDatabase { database, .. } => (
            format!("删除数据库「{database}」？"),
            String::from("数据库及其中的所有表和数据都会被永久删除，无法恢复。"),
        ),
        Confirm::DeleteGroup(_) => (
            String::from("删除该目录？"),
            String::from("目录里的连接与子目录会移到上一级，连接本身不会被删除。"),
        ),
    };
    let confirmed = ui
        .alert_dialog("confirm", title)
        .description(description)
        .confirm("继续")
        .danger()
        .confirmed();
    if confirmed {
        actions.push(Action::Confirmed(pending));
        *confirm = None;
    } else if ui.dialog_dismissed("confirm") {
        *confirm = None;
    }
}

fn row_editor_dialog(ui: &mut Ui<'_>, editor: &mut Option<RowEditor>, actions: &mut Vec<Action>) {
    let Some(editor) = editor.as_mut() else {
        return;
    };
    let insert = editor.insert;
    let title = if insert {
        "插入新行"
    } else {
        "编辑这一行"
    };
    ui.dialog("row-editor").title(title).children(|ui| {
        ui.column().w_fill().gap(8).children(|ui| {
            ui.row().w_fill().gap(8).children(|ui| {
                ui.text("字段").text_sm().muted().w(140);
                ui.text("值").text_sm().muted().w_fill();
                ui.text("NULL").text_sm().muted().w(34);
                if insert {
                    ui.text("写入").text_sm().muted().w(34);
                }
            });
            let count = editor.columns.len();
            ui.scroll().w_fill().max_h(380).children(|ui| {
                for index in 0..count {
                    let name = editor.columns[index].name.clone();
                    let data_type = editor.columns[index].data_type.clone();
                    let primary = editor.columns[index].primary_key;
                    ui.row()
                        .w_fill()
                        .gap(8)
                        .py(2)
                        .items_center()
                        .children(|ui| {
                            ui.container(Style::row().w(140).gap(4).items_center())
                                .children(|ui| {
                                    ui.text(name).mono().text_sm();
                                    if primary {
                                        ui.badge("PK").primary();
                                    }
                                });
                            let mut is_null = editor.values[index].is_none();
                            if let Some(text) = editor.values[index].as_mut() {
                                ui.text_input(text).mono().placeholder(data_type).w_fill();
                            } else {
                                ui.container(Style::row().w_fill()).children(|ui| {
                                    ui.text("NULL").muted().text_sm();
                                });
                            }
                            ui.container(Style::row().w(34)).children(|ui| {
                                ui.checkbox(&mut is_null, "");
                            });
                            if is_null {
                                editor.values[index] = None;
                            } else if editor.values[index].is_none() {
                                editor.values[index] = Some(String::new());
                            }
                            if insert {
                                let mut include = editor.include[index];
                                ui.container(Style::row().w(34)).children(|ui| {
                                    ui.checkbox(&mut include, "");
                                });
                                editor.include[index] = include;
                            }
                        });
                }
            });
            if insert {
                ui.text("不勾选「写入」的字段使用数据库默认值；勾选 NULL 表示写入空值。")
                    .muted()
                    .text_sm();
            }
            if let Some(error) = &editor.error {
                ui.alert(error.clone()).danger();
            }
            ui.row().w_fill().justify_end().gap(8).children(|ui| {
                if ui.button("取消").clicked() {
                    ui.close_dialog("row-editor");
                }
                if ui.button("保存").primary().clicked() {
                    actions.push(Action::SubmitRow);
                }
            });
        });
    });
}

fn designer_dialog(
    ui: &mut Ui<'_>,
    designer: &mut Option<TableDesigner>,
    connections: &[ConnState],
    actions: &mut Vec<Action>,
) {
    let Some(designer) = designer.as_mut() else {
        return;
    };
    let editing = designer.table.clone();
    let is_new = editing.is_none();
    let title = if is_new { "新建表" } else { "表设计器" };
    let description = if is_new {
        format!("在 {} 中新建表，确认后立即执行建表语句", designer.schema)
    } else {
        format!("{} · 改动会翻译成 SQL 语句按顺序执行", designer.schema)
    };
    let kind = connections
        .iter()
        .find(|conn| conn.cfg.id == designer.conn)
        .map(|conn| conn.cfg.kind);
    let comments_supported = kind.is_some_and(crate::app::supports_comments);
    let types: Vec<(String, String)> = COLUMN_TYPES
        .iter()
        .map(|item| (item.to_string(), item.to_string()))
        .collect();
    let theme = ui.theme();
    let line = theme.border;
    let danger = theme.danger;

    // 逐列校验，供行内提示与底部统计共用。
    let names: Vec<String> = designer
        .columns
        .iter()
        .map(|column| column.name.trim().to_ascii_lowercase())
        .collect();
    let issues: Vec<Option<&'static str>> = names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            if name.is_empty() {
                Some("列名不能为空")
            } else if names.iter().filter(|other| *other == name).count() > 1 {
                Some("列名重复")
            } else if designer.columns[index].data_type.trim().is_empty() {
                Some("请填写类型")
            } else {
                None
            }
        })
        .collect();
    let issue_count = issues.iter().filter(|issue| issue.is_some()).count();
    let primary_count = designer
        .columns
        .iter()
        .filter(|column| column.primary_key)
        .count();
    let invalid = issue_count > 0
        || designer.columns.is_empty()
        || designer.name.trim().is_empty();
    let mut remove: Option<usize> = None;
    let mut add_column = false;

    ui.sheet("table-designer")
        .title(title)
        .description(description)
        .size(1040)
        .children(|ui| {
            ui.column().w_fill().h_fill().gap(10).children(|ui| {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text("表名").text_sm().muted();
                    ui.text_input(&mut designer.name)
                        .placeholder("表名")
                        .small()
                        .w_fill();
                    ui.badge(format!("模式 {}", designer.schema));
                });
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text("表备注").text_sm().muted();
                    if comments_supported {
                        ui.text_input(&mut designer.comment)
                            .placeholder("描述这张表的用途")
                            .small()
                            .w_fill();
                    } else {
                        ui.text("SQLite 不支持原生表备注").text_sm().muted();
                    }
                });
                if let Some(notice) = &designer.notice {
                    ui.alert(notice.clone()).warning();
                }
                ui.row().w_fill().gap(6).items_center().children(|ui| {
                    ui.text("列").text_sm().muted();
                    ui.badge(format!("{} 列", designer.columns.len()));
                    if primary_count > 1 {
                        ui.badge(format!("联合主键 · {primary_count} 列")).primary();
                    } else if primary_count == 1 {
                        ui.badge("主键 · 1 列").primary();
                    }
                    if issue_count > 0 {
                        ui.badge(format!("{issue_count} 处待修正")).danger();
                    }
                    ui.spacer();
                    if ui
                        .button("添加列")
                        .small()
                        .outline()
                        .icon(IconName::Plus)
                        .clicked()
                    {
                        add_column = true;
                    }
                });
                if designer.columns.is_empty() {
                    ui.container(
                        Style::column()
                            .w_fill()
                            .h_fill()
                            .items_center()
                            .justify_center()
                            .gap(6)
                            .border(1, line)
                            .rounded(8),
                    )
                    .children(|ui| {
                        ui.text("还没有列").muted();
                        ui.text("点上方「添加列」开始定义表结构")
                            .text_sm()
                            .muted();
                    });
                } else {
                    let columns = [
                        TableColumn::new("#").w(36).align(Align::End),
                        TableColumn::new("列名").w_fill(),
                        TableColumn::new("类型").w(190),
                        TableColumn::new("主键").w(46).align(Align::Center),
                        TableColumn::new("非空").w(46).align(Align::Center),
                        TableColumn::new("默认值").w(150),
                        TableColumn::new("字段备注").w(180),
                        TableColumn::new("").w(44),
                    ];
                    let rows = designer.columns.len();
                    ui.container(
                        Style::column()
                            .w_fill()
                            .h_fill()
                            .border(1, line)
                            .rounded(8)
                            .overflow_hidden(),
                    )
                    .children(|ui| {
                        ui.table(&columns, rows)
                            .h_fill()
                            .row_height(40.0)
                            .show(|row, index| {
                                row.cell(|ui| {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .h_fill()
                                            .items_center()
                                            .justify_end()
                                            .pr(6),
                                    )
                                    .children(|ui| match issues.get(index).copied().flatten() {
                                        Some(issue) => {
                                            ui.badge("!").danger().tooltip(issue);
                                        }
                                        None if !is_new
                                            && designer.columns[index].original_name.is_none() =>
                                        {
                                            ui.badge("新").primary().tooltip("新增列");
                                        }
                                        None => {
                                            ui.text(index + 1).text_sm().muted();
                                        }
                                    });
                                });
                                row.cell(|ui| {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .h_fill()
                                            .items_center()
                                            .px(6),
                                    )
                                    .children(|ui| {
                                        ui.text_input(&mut designer.columns[index].name)
                                            .placeholder("列名")
                                            .small()
                                            .w_fill();
                                    });
                                });
                                row.cell(|ui| {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .h_fill()
                                            .items_center()
                                            .px(4)
                                            .gap(2),
                                    )
                                    .children(|ui| {
                                        if designer.columns[index].custom_type {
                                            ui.text_input(
                                                &mut designer.columns[index].data_type,
                                            )
                                            .placeholder("如 VARCHAR(100)")
                                            .small()
                                            .mono()
                                            .w_fill();
                                            if ui
                                                .button("")
                                                .icon(IconName::ChevronDown)
                                                .ghost()
                                                .small()
                                                .icon_only()
                                                .tooltip("改用常用类型")
                                                .clicked()
                                            {
                                                designer.columns[index].custom_type = false;
                                                designer.columns[index].data_type =
                                                    String::from("TEXT");
                                            }
                                        } else {
                                            ui.select(
                                                &mut designer.columns[index].data_type,
                                                &types,
                                            )
                                            .small()
                                            .w_fill();
                                            if ui
                                                .button("")
                                                .icon(IconName::Edit)
                                                .ghost()
                                                .small()
                                                .icon_only()
                                                .tooltip("自定义类型")
                                                .clicked()
                                            {
                                                designer.columns[index].custom_type = true;
                                            }
                                        }
                                    });
                                });
                                row.cell(|ui| {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .h_fill()
                                            .items_center()
                                            .justify_center(),
                                    )
                                    .children(|ui| {
                                        if is_new {
                                            let changed = ui
                                                .checkbox(
                                                    &mut designer.columns[index].primary_key,
                                                    "",
                                                )
                                                .response()
                                                .changed();
                                            if changed
                                                && designer.columns[index].primary_key
                                            {
                                                // 主键可以多选组成联合主键，同时保证非空。
                                                designer.columns[index].not_null = true;
                                            }
                                        } else if designer.columns[index].primary_key {
                                            ui.badge("PK").primary();
                                        } else {
                                            ui.text("—").muted();
                                        }
                                    });
                                });
                                row.cell(|ui| {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .h_fill()
                                            .items_center()
                                            .justify_center(),
                                    )
                                    .children(|ui| {
                                        let primary_key = designer.columns[index].primary_key;
                                        ui.checkbox(
                                            &mut designer.columns[index].not_null,
                                            "",
                                        )
                                        .disabled(primary_key)
                                        .tooltip(if primary_key {
                                            "主键列必须非空"
                                        } else {
                                            "是否允许 NULL"
                                        });
                                    });
                                });
                                row.cell(|ui| {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .h_fill()
                                            .items_center()
                                            .px(4),
                                    )
                                    .children(|ui| {
                                        ui.text_input(&mut designer.columns[index].default)
                                            .placeholder("默认值")
                                            .small()
                                            .mono()
                                            .w_fill();
                                    });
                                });
                                row.cell(|ui| {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .h_fill()
                                            .items_center()
                                            .px(4),
                                    )
                                    .children(|ui| {
                                        if comments_supported {
                                            ui.text_input(&mut designer.columns[index].comment)
                                                .placeholder("字段备注")
                                                .small()
                                                .w_fill();
                                        } else {
                                            ui.text("—").muted();
                                        }
                                    });
                                });
                                row.cell(|ui| {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .h_fill()
                                            .items_center()
                                            .justify_center(),
                                    )
                                    .children(|ui| {
                                        if ui
                                            .button("")
                                            .icon(IconName::Trash)
                                            .ghost()
                                            .small()
                                            .icon_only()
                                            .tooltip("删除该列")
                                            .clicked()
                                        {
                                            remove = Some(index);
                                        }
                                    });
                                });
                            });
                    });
                }
                ui.text(if is_new {
                    "可勾选多个主键列组成联合主键，主键列会自动设为 NOT NULL"
                } else if comments_supported {
                    "表备注和字段备注可直接修改；已有表的主键仅展示"
                } else {
                    "已有表的主键仅展示，不在这里修改；新建表支持多列联合主键"
                })
                .text_sm()
                .muted();
                if is_new
                    && let Some(kind) = kind
                    && let Ok(statements) = crate::app::create_table_statements(
                        kind,
                        &designer.schema,
                        &designer.name,
                        &designer.comment,
                        &designer.columns,
                    )
                {
                    let sql = statements.join(";\n\n");
                    ui.collapsible("预览建表 SQL").children(|ui| {
                        ui.container(
                            Style::column()
                                .w_fill()
                                .p(10)
                                .gap(4)
                                .bg(theme.muted)
                                .rounded(6),
                        )
                        .children(|ui| {
                            ui.text(sql).mono().text_sm().selectable();
                        });
                    });
                }
                if let Some(error) = &designer.error {
                    ui.alert(error.clone()).danger();
                }
                ui.row().w_fill().items_center().gap(8).children(|ui| {
                    if issue_count > 0 {
                        ui.text(format!("{issue_count} 处需要修正"))
                            .text_sm()
                            .text_color(danger);
                    } else if designer.columns.is_empty() {
                        ui.text("还没有列").text_sm().muted();
                    } else {
                        ui.text(format!("共 {} 列", designer.columns.len()))
                            .text_sm()
                            .muted();
                    }
                    ui.spacer();
                    if ui.button("取消").outline().clicked() {
                        ui.close_dialog("table-designer");
                    }
                    if editing.is_some() {
                        if ui.button("保存修改").primary().disabled(invalid).clicked() {
                            actions.push(Action::SaveTableDesigner);
                        }
                    } else if ui
                        .button("创建表")
                        .primary()
                        .disabled(invalid)
                        .clicked()
                    {
                        actions.push(Action::SaveNewTable);
                    }
                });
            });
        });

    if let Some(index) = remove {
        if index < designer.columns.len() {
            designer.columns.remove(index);
        }
    }
    if add_column {
        let index = designer.columns.len();
        designer.columns.push(ColumnDraft::new(index));
    }
}

fn indexes_dialog(
    ui: &mut Ui<'_>,
    indexes: &mut Option<IndexDialog>,
    connections: &[ConnState],
    actions: &mut Vec<Action>,
) {
    let Some(dialog) = indexes.as_mut() else {
        return;
    };
    let read_only = connections
        .iter()
        .find(|conn| conn.cfg.id == dialog.conn)
        .is_some_and(|conn| conn.cfg.read_only);
    let clickhouse = connections
        .iter()
        .find(|conn| conn.cfg.id == dialog.conn)
        .is_some_and(|conn| conn.cfg.kind.driver() == DbDriver::ClickHouse);
    let fk_supported = connections
        .iter()
        .find(|conn| conn.cfg.id == dialog.conn)
        .is_some_and(|conn| crate::app::supports_foreign_keys(conn.cfg.kind));
    let title = format!("索引与外键 · {}", dialog.table);
    let description = format!(
        "{} / {} · 新建或删除索引与外键会立即执行",
        dialog.schema, dialog.table
    );
    let theme = ui.theme();
    let line = theme.border;
    let mut remove: Option<String> = None;
    let mut remove_fk: Option<String> = None;
    let mut reload = false;

    ui.sheet("indexes")
        .title(title)
        .description(description)
        .size(760)
        .children(|ui| {
            ui.column().w_fill().h_fill().gap(10).children(|ui| {
                ui.row().w_fill().gap(6).items_center().children(|ui| {
                    ui.text("索引").text_sm().muted();
                    ui.badge(format!("{} 个", dialog.indexes.len()));
                    if dialog.loading {
                        ui.spinner().size(12);
                    }
                    ui.spacer();
                    if ui
                        .button("刷新")
                        .small()
                        .outline()
                        .icon(IconName::Refresh)
                        .clicked()
                    {
                        reload = true;
                    }
                });
                if dialog.indexes.is_empty() {
                    ui.container(
                        Style::column()
                            .w_fill()
                            .py(12)
                            .items_center()
                            .border(1, line)
                            .rounded(8),
                    )
                    .children(|ui| {
                        ui.text(if dialog.loading {
                            "正在读取索引…"
                        } else {
                            "这张表没有索引"
                        })
                        .muted()
                        .text_sm();
                    });
                } else {
                    let columns = [
                        TableColumn::new("名称").w_fill(),
                        TableColumn::new("列").w(230),
                        TableColumn::new("属性").w(110),
                        TableColumn::new("").w(40),
                    ];
                    let rows = dialog.indexes.len();
                    ui.container(
                        Style::column()
                            .w_fill()
                            .border(1, line)
                            .rounded(8)
                            .overflow_hidden(),
                    )
                    .children(|ui| {
                        ui.table(&columns, rows)
                            .row_height(34.0)
                            .show(|row, index| {
                                let info = &dialog.indexes[index];
                                row.cell(|ui| {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .h_fill()
                                            .items_center()
                                            .px(8),
                                    )
                                    .children(|ui| {
                                        ui.text(&info.name).mono().text_sm();
                                    });
                                });
                                row.cell(|ui| {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .h_fill()
                                            .items_center()
                                            .px(8),
                                    )
                                    .children(|ui| {
                                        ui.text(info.columns.join(", ")).text_sm();
                                    });
                                });
                                row.cell(|ui| {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .h_fill()
                                            .items_center()
                                            .px(8)
                                            .gap(4),
                                    )
                                    .children(|ui| {
                                        if info.primary {
                                            ui.badge("主键").primary();
                                        } else if info.unique {
                                            ui.badge("唯一");
                                        } else if clickhouse {
                                            ui.badge("跳数");
                                        } else {
                                            ui.text("普通").text_sm().muted();
                                        }
                                    });
                                });
                                row.cell(|ui| {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .h_fill()
                                            .items_center()
                                            .justify_center(),
                                    )
                                    .children(|ui| {
                                        let removable = !info.primary
                                            && !info.name.starts_with("sqlite_autoindex");
                                        if ui
                                            .button("")
                                            .icon(IconName::Trash)
                                            .ghost()
                                            .small()
                                            .icon_only()
                                            .tooltip("删除索引")
                                            .disabled(read_only || !removable)
                                            .clicked()
                                        {
                                            remove = Some(info.name.clone());
                                        }
                                    });
                                });
                            });
                    });
                }
                if !dialog.foreign_keys.is_empty() {
                    ui.text("外键").text_sm().muted();
                    for fk in &dialog.foreign_keys {
                        ui.container(
                            Style::row()
                                .w_fill()
                                .py(5)
                                .px(8)
                                .gap(8)
                                .items_center()
                                .border(1, line)
                                .rounded(6),
                        )
                        .children(|ui| {
                            ui.badge("FK").primary();
                            ui.text(&fk.name).mono().text_sm();
                            ui.text(format!(
                                "{} → {}({})",
                                fk.columns.join(", "),
                                fk.ref_table,
                                fk.ref_columns.join(", ")
                            ))
                            .text_sm()
                            .muted();
                            ui.spacer();
                            if ui
                                .button("")
                                .icon(IconName::Trash)
                                .ghost()
                                .small()
                                .icon_only()
                                .tooltip(if fk_supported {
                                    "删除外键"
                                } else {
                                    "该数据库不支持用 ALTER TABLE 删除外键"
                                })
                                .disabled(read_only || !fk_supported)
                                .clicked()
                            {
                                remove_fk = Some(fk.name.clone());
                            }
                        });
                    }
                }
                ui.separator();
                ui.text("新建索引").text_sm().muted();
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.container(Style::row().w(190)).children(|ui| {
                        ui.text_input(&mut dialog.name)
                            .placeholder("索引名称")
                            .small()
                            .w_fill();
                    });
                    ui.text_input(&mut dialog.columns)
                        .placeholder("列名，多个用逗号分隔")
                        .small()
                        .w_fill();
                    ui.switch(&mut dialog.unique, "唯一");
                    if ui
                        .button("创建")
                        .primary()
                        .small()
                        .disabled(read_only || clickhouse)
                        .clicked()
                    {
                        actions.push(Action::CreateIndex);
                    }
                });
                if clickhouse {
                    ui.text("ClickHouse 的跳数索引需要指定类型与粒度，请在 SQL 编辑器里创建")
                        .text_sm()
                        .muted();
                }
                if read_only {
                    ui.text("这是只读连接，不能新建或删除索引与外键")
                        .text_sm()
                        .muted();
                }
                ui.separator();
                ui.text("新建外键").text_sm().muted();
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.container(Style::row().w(160)).children(|ui| {
                        ui.text_input(&mut dialog.fk_name)
                            .placeholder("外键名称")
                            .small()
                            .w_fill();
                    });
                    ui.text_input(&mut dialog.fk_columns)
                        .placeholder("本表列，逗号分隔")
                        .small()
                        .w_fill();
                    ui.text_input(&mut dialog.fk_ref_table)
                        .placeholder("引用表")
                        .small()
                        .w(140);
                    ui.text_input(&mut dialog.fk_ref_columns)
                        .placeholder("引用列，逗号分隔")
                        .small()
                        .w_fill();
                });
                ui.row().w_fill().items_center().gap(8).children(|ui| {
                    ui.text("例如 fk_child_parent · pid · parent · id")
                        .text_sm()
                        .muted();
                    ui.spacer();
                    if ui
                        .button("创建外键")
                        .primary()
                        .small()
                        .disabled(read_only || !fk_supported)
                        .clicked()
                    {
                        actions.push(Action::CreateForeignKey);
                    }
                });
                if !fk_supported {
                    ui.text("SQLite / DuckDB / ClickHouse 不支持用 ALTER TABLE 新增或删除外键")
                        .text_sm()
                        .muted();
                }
                if let Some(error) = &dialog.error {
                    ui.alert(error.clone()).danger();
                }
                ui.row().w_fill().items_center().gap(8).children(|ui| {
                    ui.text(format!(
                        "{} 个索引 · {} 个外键",
                        dialog.indexes.len(),
                        dialog.foreign_keys.len()
                    ))
                    .text_sm()
                    .muted();
                    ui.spacer();
                    if ui.button("关闭").outline().clicked() {
                        ui.close_dialog("indexes");
                    }
                });
            });
        });

    if let Some(name) = remove {
        actions.push(Action::AskDropIndex(
            dialog.conn,
            dialog.schema.clone(),
            dialog.table.clone(),
            name,
        ));
    }
    if let Some(name) = remove_fk {
        actions.push(Action::AskDropForeignKey(
            dialog.conn,
            dialog.schema.clone(),
            dialog.table.clone(),
            name,
        ));
    }
    if reload {
        actions.push(Action::ReloadIndexes);
    }
    if ui.dialog_dismissed("indexes") {
        *indexes = None;
    }
}

fn view_editor_dialog(
    ui: &mut Ui<'_>,
    draft_state: &mut Option<ViewDraft>,
    connections: &[ConnState],
    actions: &mut Vec<Action>,
) {
    let Some(draft) = draft_state.as_mut() else {
        return;
    };
    let connection = connections.iter().find(|conn| conn.cfg.id == draft.conn);
    let read_only = connection.is_some_and(|conn| conn.cfg.read_only);
    let editing = draft.original.is_some();
    let title = if editing { "编辑视图" } else { "新建视图" };
    let description = if editing {
        format!("{} / {} · 保存后会替换原有定义", draft.schema, draft.name)
    } else {
        format!("{} · 填写视图名称与 SELECT 定义", draft.schema)
    };
    ui.sheet("view-editor")
        .title(title)
        .description(description)
        .size(760)
        .children(|ui| {
            ui.column().w_fill().h_fill().gap(10).children(|ui| {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text("视图名").text_sm().muted();
                    ui.container(Style::row().w(280)).children(|ui| {
                        ui.text_input(&mut draft.name)
                            .placeholder("v_order_summary")
                            .w_fill();
                    });
                });
                ui.text("SELECT 定义").text_sm().muted();
                ui.textarea(&mut draft.sql)
                    .multiline(14)
                    .mono()
                    .w_fill();
                if let Some(error) = &draft.error {
                    ui.alert(error.clone()).danger();
                }
                if read_only {
                    ui.text("这是只读连接，不能新建或修改视图")
                        .text_sm()
                        .muted();
                }
                ui.row().w_fill().items_center().gap(8).children(|ui| {
                    ui.text("保存后会立即执行视图 DDL").text_sm().muted();
                    ui.spacer();
                    if ui.button("取消").outline().clicked() {
                        ui.close_dialog("view-editor");
                    }
                    if ui
                        .button(if editing { "保存修改" } else { "创建视图" })
                        .primary()
                        .disabled(read_only)
                        .clicked()
                    {
                        actions.push(Action::SaveView);
                    }
                });
            });
        });
    if ui.dialog_dismissed("view-editor") {
        *draft_state = None;
    }
}

fn schema_script_dialog(
    ui: &mut Ui<'_>,
    script: &mut Option<SchemaScriptView>,
    actions: &mut Vec<Action>,
) {
    let Some(view) = script.as_mut() else {
        return;
    };
    let title = format!("结构脚本 · {}", view.schema);
    ui.dialog("schema-script").title(title).children(|ui| {
        ui.column().w_fill().gap(8).children(|ui| {
            ui.text("包含这个架构下全部表与视图的建表语句，可直接保存为 .sql 文件")
                .text_sm()
                .muted();
            ui.textarea(&mut view.sql)
                .multiline(20)
                .mono()
                .read_only()
                .w_fill();
            ui.row().w_fill().items_center().gap(8).children(|ui| {
                ui.text(format!("{} 行", view.sql.lines().count()))
                    .text_sm()
                    .muted();
                ui.spacer();
                if ui
                    .button("复制")
                    .small()
                    .outline()
                    .icon(IconName::Copy)
                    .clicked()
                {
                    actions.push(Action::CopyText(view.sql.clone()));
                }
                if ui
                    .button("保存为文件…")
                    .small()
                    .primary()
                    .icon(IconName::Download)
                    .clicked()
                {
                    ui.show_file_dialog(
                        "schema-script-file",
                        FileDialog::save_file()
                            .title("保存结构脚本")
                            .file_name(format!("{}-schema.sql", view.schema))
                            .filter("SQL", &["sql"]),
                    );
                }
                if ui.button("关闭").small().outline().clicked() {
                    ui.close_dialog("schema-script");
                }
            });
        });
    });
    if ui.dialog_dismissed("schema-script") {
        *script = None;
    }
}

fn row_detail_dialog(
    ui: &mut Ui<'_>,
    detail: &mut Option<RowDetail>,
    actions: &mut Vec<Action>,
) {
    let Some(dialog) = detail.as_mut() else {
        return;
    };
    let title = format!("行详情 · 第 {} 行", dialog.row + 1);
    let description = format!("{} 列 · 双击结果行也可以打开", dialog.columns.len());
    ui.sheet("row-detail")
        .title(title)
        .description(description)
        .size(680)
        .children(|ui| {
            ui.column().w_fill().h_fill().gap(8).children(|ui| {
                ui.scroll().w_fill().max_h(500).children(|ui| {
                    ui.column().w_fill().gap(8).children(|ui| {
                        for (index, name) in dialog.columns.iter().enumerate() {
                            let value = dialog.values.get(index).cloned().flatten();
                            ui.container(Style::column().w_fill().gap(3)).children(|ui| {
                                ui.row().w_fill().items_center().gap(6).children(|ui| {
                                    ui.text(name).text_sm().muted();
                                    ui.spacer();
                                    if ui
                                        .button("")
                                        .icon(IconName::Copy)
                                        .ghost()
                                        .small()
                                        .icon_only()
                                        .tooltip("复制该值")
                                        .disabled(value.is_none())
                                        .clicked()
                                        && let Some(text) = &value
                                    {
                                        actions.push(Action::CopyText(text.clone()));
                                    }
                                });
                                let mut text = value.unwrap_or_else(|| String::from("NULL"));
                                ui.text_input(&mut text)
                                    .read_only()
                                    .multiline(2)
                                    .mono()
                                    .w_fill();
                            });
                        }
                    });
                });
                ui.row().w_fill().items_center().gap(8).children(|ui| {
                    if ui
                        .button("复制整行（含表头）")
                        .small()
                        .outline()
                        .icon(IconName::Copy)
                        .clicked()
                    {
                        actions.push(Action::CopyText(dialog.tsv.clone()));
                    }
                    ui.spacer();
                    if ui.button("关闭").outline().clicked() {
                        ui.close_dialog("row-detail");
                    }
                });
            });
        });
    if ui.dialog_dismissed("row-detail") {
        *detail = None;
    }
}

fn add_column_dialog(
    ui: &mut Ui<'_>,
    editor: &mut Option<ColumnEditor>,
    connections: &[ConnState],
    actions: &mut Vec<Action>,
) {
    let Some(editor) = editor.as_mut() else {
        return;
    };
    let comments_supported = connections
        .iter()
        .find(|conn| conn.cfg.id == editor.conn)
        .is_some_and(|conn| crate::app::supports_comments(conn.cfg.kind));
    let types: Vec<(String, String)> = COLUMN_TYPES
        .iter()
        .map(|item| (item.to_string(), item.to_string()))
        .collect();
    ui.dialog("add-column").title("添加列").children(|ui| {
        ui.column().w_fill().gap(8).children(|ui| {
            ui.text(format_args!("{} / {}", editor.schema, editor.table))
                .text_sm()
                .muted();
            ui.form().children(|ui| {
                ui.field("列名").children(|ui| {
                    ui.text_input(&mut editor.draft.name).w_fill();
                });
                ui.field("类型").children(|ui| {
                    ui.select(&mut editor.draft.data_type, &types).w_fill();
                });
                ui.field("默认值")
                    .description("留空表示没有默认值")
                    .children(|ui| {
                        ui.text_input(&mut editor.draft.default).w_fill();
                    });
                ui.field("字段备注").children(|ui| {
                    if comments_supported {
                        ui.text_input(&mut editor.draft.comment)
                            .placeholder("描述这个字段的含义")
                            .w_fill();
                    } else {
                        ui.text("SQLite 不支持原生字段备注").text_sm().muted();
                    }
                });
            });
            ui.switch(&mut editor.draft.not_null, "NOT NULL");
            if let Some(error) = &editor.error {
                ui.alert(error.clone()).danger();
            }
            ui.row().w_fill().justify_end().gap(8).children(|ui| {
                if ui.button("取消").clicked() {
                    ui.close_dialog("add-column");
                }
                if ui.button("添加").primary().clicked() {
                    actions.push(Action::SaveAddColumn);
                }
            });
        });
    });
}

fn rename_dialog(ui: &mut Ui<'_>, draft: &mut Option<RenameTable>, actions: &mut Vec<Action>) {
    let Some(draft) = draft.as_mut() else {
        return;
    };
    ui.dialog("rename-table").title("重命名表").children(|ui| {
        ui.column().w_fill().gap(8).children(|ui| {
            ui.text(format_args!("{} / {}", draft.schema, draft.table))
                .text_sm()
                .muted();
            ui.form().children(|ui| {
                ui.field("新表名").children(|ui| {
                    ui.text_input(&mut draft.name).w_fill();
                });
            });
            if let Some(error) = &draft.error {
                ui.alert(error.clone()).danger();
            }
            ui.row().w_fill().justify_end().gap(8).children(|ui| {
                if ui.button("取消").clicked() {
                    ui.close_dialog("rename-table");
                }
                if ui.button("重命名").primary().clicked() {
                    actions.push(Action::SaveRenameTable);
                }
            });
        });
    });
}

fn copy_dialog(
    ui: &mut Ui<'_>,
    copy: &mut Option<CopyDialog>,
    connections: &[ConnState],
    actions: &mut Vec<Action>,
) {
    let Some(draft) = copy.as_mut() else {
        return;
    };
    let _closed = ui.dialog("copy").title("复制表到其他连接").children(|ui| {
        ui.column().w_fill().gap(8).children(|ui| {
            ui.text(format_args!("源表：{} / {}", draft.schema, draft.table))
                .text_sm()
                .muted();
            ui.form().children(|ui| {
                ui.field("目标连接").children(|ui| {
                    let options: Vec<(u64, String)> = connections
                        .iter()
                        .filter(|conn| conn.cfg.id != draft.conn)
                        .map(|conn| {
                            let name = if conn.status.is_ready() {
                                conn.cfg.name.clone()
                            } else {
                                format!("{}（未连接）", conn.cfg.name)
                            };
                            (conn.cfg.id, name)
                        })
                        .collect();
                    if options.is_empty() {
                        ui.text("没有可用的其他连接").muted().text_sm();
                    } else {
                        ui.select(&mut draft.target, &options).w_fill();
                    }
                });
                ui.field("目标表名").children(|ui| {
                    ui.text_input(&mut draft.target_name).w_fill();
                });
                ui.field("建表").children(|ui| {
                    ui.checkbox(&mut draft.create_table, "先复制表结构");
                });
            });
            if let Some(error) = &draft.error {
                ui.alert(error.clone()).danger();
            }
            ui.row().w_fill().justify_end().gap(8).children(|ui| {
                if ui.button("取消").clicked() {
                    ui.close_dialog("copy");
                }
                if ui.button("开始复制").primary().clicked() {
                    actions.push(Action::StartCopy);
                }
            });
        });
    });
    if ui.dialog_dismissed("copy") {
        *copy = None;
    }
}

fn conn_export_dialog(
    ui: &mut Ui<'_>,
    draft: &mut Option<ConnExportDraft>,
    connections: &[ConnState],
    actions: &mut Vec<Action>,
) {
    let Some(state) = draft.as_mut() else {
        return;
    };
    let _closed = ui.dialog("conn-export").title("导出连接").children(|ui| {
        ui.column().w(460).gap(8).children(|ui| {
            ui.text("勾选要导出的连接，目录结构会一并保存，导入时按原层级还原。")
                .text_sm()
                .muted();
            ui.row().w_fill().gap(6).items_center().children(|ui| {
                if ui.button("全选").small().clicked() {
                    for (_, on) in state.selected.iter_mut() {
                        *on = true;
                    }
                }
                if ui.button("全不选").small().clicked() {
                    for (_, on) in state.selected.iter_mut() {
                        *on = false;
                    }
                }
                ui.spacer();
                let chosen = state.selected.iter().filter(|(_, on)| *on).count();
                ui.text(format_args!("已选 {chosen} / {}", state.selected.len()))
                    .text_sm()
                    .muted();
            });
            ui.scroll().w_fill().max_h(240).children(|ui| {
                for (id, on) in state.selected.iter_mut() {
                    let Some(conn) = connections.iter().find(|c| c.cfg.id == *id) else {
                        continue;
                    };
                    ui.checkbox(
                        on,
                        format!("{} · {}", conn.cfg.name, conn.cfg.kind.label()),
                    );
                }
            });
            ui.checkbox(&mut state.include_password, "包含密码（明文保存）");
            if let Some(error) = &state.error {
                ui.alert(error.clone()).danger();
            }
            ui.row().w_fill().justify_end().gap(8).children(|ui| {
                if ui.button("取消").clicked() {
                    ui.close_dialog("conn-export");
                }
                if ui.button("选择文件并导出…").primary().clicked() {
                    actions.push(Action::ExportConnections);
                }
            });
        });
    });
    if ui.dialog_dismissed("conn-export") {
        *draft = None;
    }
}

fn create_db_dialog(
    ui: &mut Ui<'_>,
    draft: &mut Option<CreateDbDraft>,
    connections: &[ConnState],
    actions: &mut Vec<Action>,
) {
    let Some(state) = draft.as_mut() else {
        return;
    };
    let Some(conn) = connections.iter().find(|c| c.cfg.id == state.conn) else {
        return;
    };
    let kind = conn.cfg.kind;
    let file = kind.is_file();
    let title = format!("新建数据库 · {}", conn.cfg.name);
    let _closed = ui.dialog("create-db").title(title).children(|ui| {
        ui.column().w(460).gap(8).children(|ui| {
            ui.form().children(|ui| {
                ui.field("数据库名称")
                    .description(if file {
                        "留空时用文件名"
                    } else {
                        "只能包含字母、数字、下划线和连字符"
                    })
                    .children(|ui| {
                        ui.text_input(&mut state.name)
                            .placeholder(if file { "可选" } else { "例如：app_prod" })
                            .w_fill();
                    });
                if file {
                    let extensions: &[&str] = if kind == DbKind::DuckDb {
                        &["duckdb", "db"]
                    } else {
                        &["db", "sqlite", "sqlite3"]
                    };
                    ui.field("数据库文件")
                        .description("文件不存在时会自动创建，并作为新连接加入列表")
                        .children(|ui| {
                            ui.row().w_fill().gap(6).children(|ui| {
                                ui.text_input(&mut state.file)
                                    .placeholder("/home/user/new.db")
                                    .w_fill();
                                if ui.button("浏览…").clicked() {
                                    ui.show_file_dialog(
                                        "new-db-file",
                                        FileDialog::save_file()
                                            .title("新建数据库文件")
                                            .filter(kind.label(), extensions),
                                    );
                                }
                            });
                            if let Some(path) = ui
                                .file_dialog_result("new-db-file")
                                .and_then(|paths| paths.first())
                                .cloned()
                            {
                                state.file = path.display().to_string();
                            }
                        });
                } else {
                    ui.field("执行语句").children(|ui| {
                        ui.text("将在该连接上执行 CREATE DATABASE，成功后自动刷新对象树。")
                            .text_sm()
                            .muted();
                    });
                }
            });
            if let Some(error) = &state.error {
                ui.alert(error.clone()).danger();
            }
            ui.row().w_fill().justify_end().gap(8).children(|ui| {
                if ui.button("取消").clicked() {
                    ui.close_dialog("create-db");
                }
                if ui.button("创建").primary().clicked() {
                    actions.push(Action::CreateDatabase);
                }
            });
        });
    });
    if ui.dialog_dismissed("create-db") {
        *draft = None;
    }
}

fn transfers_dialog(ui: &mut Ui<'_>, transfers: &[Transfer], open: &mut bool) {
    if !*open {
        return;
    }
    let _closed = ui.dialog("transfers").title("任务").children(|ui| {
        ui.column().w_fill().gap(8).children(|ui| {
            if transfers.is_empty() {
                ui.text("还没有导入 / 复制任务").muted().text_sm();
            }
            for transfer in transfers.iter().rev().take(12) {
                ui.column().w_fill().gap(2).children(|ui| {
                    ui.row().w_fill().gap(6).children(|ui| {
                        ui.text(transfer.title.clone());
                        let state = if transfer.finished {
                            String::from("已完成")
                        } else {
                            String::from("进行中")
                        };
                        if transfer.finished {
                            ui.badge(state).success();
                        } else {
                            ui.badge(state);
                        }
                    });
                    ui.text(format_args!("{}/{}", transfer.done, transfer.total))
                        .text_sm()
                        .muted();
                    for error in &transfer.errors {
                        ui.alert(error.clone()).danger();
                    }
                });
            }
            ui.row().w_fill().justify_end().children(|ui| {
                if ui.button("关闭").clicked() {
                    ui.close_dialog("transfers");
                }
            });
        });
    });
    if ui.dialog_dismissed("transfers") {
        *open = false;
    }
}

fn group_dialog(
    ui: &mut Ui<'_>,
    group_edit: &mut Option<GroupDraft>,
    groups: &[ConnGroup],
    actions: &mut Vec<Action>,
) {
    let Some(draft) = group_edit.as_mut() else {
        return;
    };
    let title = if draft.id.is_some() {
        "重命名目录"
    } else {
        "新建目录"
    };
    let location = group_path(groups, draft.parent);
    ui.dialog("group").title(title).children(|ui| {
        ui.column().w_fill().gap(8).children(|ui| {
            ui.field("名称").children(|ui| {
                ui.text_input(&mut draft.name)
                    .placeholder("例如：生产环境")
                    .w_fill();
            });
            ui.field("位置").children(|ui| {
                ui.text(location.clone()).text_sm().muted();
            });
            if let Some(error) = &draft.error {
                ui.alert(error.clone()).danger();
            }
            ui.row().w_fill().justify_end().gap(8).children(|ui| {
                if ui.button("取消").clicked() {
                    ui.close_dialog("group");
                }
                if ui.button("保存").primary().clicked() {
                    actions.push(Action::SaveGroup);
                }
            });
        });
    });
}

/// 把目录 id 展开成 `父 / 子` 形式的路径。
fn group_path(groups: &[ConnGroup], id: Option<u64>) -> String {
    let mut parts = Vec::new();
    let mut current = id;
    let mut guard = 0;
    while let Some(current_id) = current {
        let Some(group) = groups.iter().find(|group| group.id == current_id) else {
            break;
        };
        parts.push(group.name.clone());
        current = group.parent;
        guard += 1;
        if guard > 32 {
            break;
        }
    }
    parts.reverse();
    if parts.is_empty() {
        String::from("根目录")
    } else {
        parts.join(" / ")
    }
}

fn ddl_dialog(ui: &mut Ui<'_>, ddl: &mut Option<DdlView>) {
    let Some(view) = ddl.as_mut() else {
        return;
    };
    ui.dialog("ddl").title("建表 SQL").children(|ui| {
        ui.column().w_fill().gap(8).children(|ui| {
            ui.text(view.title.clone()).text_sm().muted();
            ui.textarea(&mut view.sql)
                .multiline(16)
                .mono()
                .read_only()
                .w_fill();
            ui.row().w_fill().justify_end().children(|ui| {
                if ui.button("关闭").primary().clicked() {
                    ui.close_dialog("ddl");
                }
            });
        });
    });
}

fn about_dialog(ui: &mut Ui<'_>) {
    let version = env!("CARGO_PKG_VERSION");
    ui.dialog("about")
        .title("关于 RustDB Studio")
        .children(|ui| {
            ui.column().w(420).gap(8).children(|ui| {
                ui.row().gap(8).items_center().children(|ui| {
                    ui.icon(IconName::Database).size(28);
                    ui.text("RustDB Studio").text_size(18.0);
                });
                ui.text(format_args!("版本 {version}")).muted().text_sm();
                ui.text("基于 CPUI 构建的跨平台数据库 GUI：CPU 渲染，不依赖 GPU。")
                    .text_sm();
                ui.text("支持 SQLite、DuckDB、MySQL、MariaDB、TiDB、OceanBase、PostgreSQL、Kingbase、openGauss、GaussDB、SQL Server、ClickHouse。")
                    .muted()
                    .text_sm();
                ui.container(Style::default().h(6));
                ui.row().justify_end().children(|ui| {
                    if ui.button("关闭").primary().clicked() {
                        ui.close_dialog("about");
                    }
                });
            });
        });
}

fn server_info_dialog(
    ui: &mut Ui<'_>,
    view: &Option<ServerInfoView>,
    connections: &[ConnState],
    actions: &mut Vec<Action>,
) {
    let Some(view) = view else {
        return;
    };
    let name = connections
        .iter()
        .find(|conn| conn.cfg.id == view.conn)
        .map(|conn| conn.cfg.name.clone())
        .unwrap_or_default();
    ui.dialog("server-info")
        .title(format!("{name} · 状态与详情"))
        .children(|ui| {
            ui.column().w(460).gap(6).children(|ui| {
                ui.scroll().w_fill().max_h(380).children(|ui| {
                    for (label, value) in &view.fields {
                        ui.row().w_fill().gap(10).py(3).children(|ui| {
                            ui.container(Style::default().w(96)).children(|ui| {
                                ui.text(label).muted().text_sm();
                            });
                            ui.text(if value.trim().is_empty() { "—" } else { value })
                                .text_sm();
                        });
                    }
                    if view.loading {
                        ui.text("正在读取运行状态…").muted().text_sm();
                    }
                    if let Some(error) = &view.error {
                        ui.text(error).text_sm();
                    }
                });
                ui.row().w_fill().justify_end().gap(8).children(|ui| {
                    if ui
                        .button("刷新")
                        .small()
                        .outline()
                        .icon(IconName::Refresh)
                        .clicked()
                    {
                        actions.push(Action::RefreshServerInfo(view.conn));
                    }
                    if ui.button("关闭").primary().small().clicked() {
                        ui.close_dialog("server-info");
                    }
                });
            });
        });
}

fn shorten(text: &str, max: usize) -> String {
    let mut out = String::new();
    for (index, ch) in text.chars().enumerate() {
        if index >= max {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod find_tests {
    use super::{find_matches, replace_all_matches};

    #[test]
    fn finds_ascii_case_insensitively() {
        assert_eq!(find_matches("Select a, select b", "select"), vec![0, 10]);
        assert!(find_matches("中文 Select", "select").len() == 1);
    }

    #[test]
    fn replaces_every_match() {
        assert_eq!(
            replace_all_matches("select a, select b", "select", "SELECT"),
            "SELECT a, SELECT b"
        );
        assert_eq!(replace_all_matches("abc", "x", "y"), "abc");
    }
}
