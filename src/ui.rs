//! 界面布局与组件。

use cpui::{
    Align, Appearance, FileDialog, IconName, KeyCode, Shortcut, Sort, Style, TableColumn, Ui,
};

use crate::app::{ConnDialog, ConnState, Studio};
use crate::model::*;

pub fn render(app: &mut Studio, ui: &mut Ui<'_>) {
    app.poll_events();
    app.ensure_selection_metadata();

    if app.export_target.is_some() {
        if let Some(path) = ui
            .file_dialog_result("export")
            .and_then(|paths| paths.first())
            .cloned()
        {
            app.export_to(&path);
        } else if ui.file_dialog_outcome("export").is_some() {
            app.export_target = None;
        }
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
            editor_height,
            dialog,
            pending_delete,
            status,
            history,
            history_open,
            history_height,
            appearance,
            ..
        } = app;

        ui.column().w_fill().h_fill().children(|ui| {
            menus(
                ui,
                connections,
                tabs,
                active_tab,
                show_inspector,
                appearance,
                &mut actions,
            );
            toolbar(
                ui,
                connections,
                tabs,
                active_tab,
                show_inspector,
                appearance,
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
                        selected,
                        expanded,
                        filter,
                        history,
                        history_open,
                        history_height,
                        &mut actions,
                    )
                })
                .second(|ui| {
                    workspace(
                        ui,
                        connections,
                        tabs,
                        active_tab,
                        selected,
                        show_inspector,
                        inspector_width,
                        editor_height,
                        &mut actions,
                    )
                });
            status_bar(ui, status, connections, tabs, active_tab);
        });

        connection_dialog(ui, dialog, &mut actions);
        delete_dialog(ui, connections, pending_delete, &mut actions);
        about_dialog(ui);
    }

    for action in actions {
        app.apply(action, ui);
    }
}

fn shortcuts(ui: &mut Ui<'_>, app: &Studio, actions: &mut Vec<Action>) {
    let active = app.active_tab;
    if command_enter(ui) {
        if let Some(id) = active {
            actions.push(Action::RunTab(id));
        }
    }
    if ui.shortcut_pressed(Shortcut::command('t')) {
        actions.push(Action::NewQueryTab(
            app.selected.as_ref().map(NodeKey::connection),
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

fn menus(
    ui: &mut Ui<'_>,
    connections: &mut [ConnState],
    tabs: &mut [Tab],
    active_tab: &mut Option<u64>,
    show_inspector: &mut bool,
    appearance: &Appearance,
    actions: &mut Vec<Action>,
) {
    let conn_id =
        active_connection(active_tab, tabs).or_else(|| connections.first().map(|c| c.cfg.id));
    let active_tab_id = *active_tab;
    ui.menu_bar().children(|ui| {
        ui.menu("文件").children(|ui| {
            if ui.menu_item("新建连接…").icon(IconName::Plus).clicked() {
                actions.push(Action::NewConnection);
            }
            if ui.menu_item("新建查询").icon(IconName::Terminal).clicked() {
                actions.push(Action::NewQueryTab(conn_id));
            }
            ui.menu_separator();
            if ui
                .menu_item("关闭标签页")
                .disabled(active_tab_id.is_none())
                .clicked()
            {
                if let Some(id) = active_tab_id {
                    actions.push(Action::CloseTab(id));
                }
            }
            ui.menu_separator();
            if ui.menu_item("退出").clicked() {
                ui.quit();
            }
        });
        ui.menu("连接").children(|ui| {
            if let Some(id) = conn_id {
                let state = connections.iter().find(|c| c.cfg.id == id);
                let ready = state.is_some_and(|c| c.status.is_ready());
                let connected = state.is_some_and(|c| c.worker.is_some());
                if ui.menu_item("连接").disabled(connected).clicked() {
                    actions.push(Action::Connect(id));
                }
                if ui.menu_item("断开").disabled(!connected).clicked() {
                    actions.push(Action::Disconnect(id));
                }
                if ui.menu_item("刷新对象树").clicked() {
                    actions.push(Action::RefreshConnection(id));
                }
                ui.menu_separator();
                if ui.menu_item("编辑连接…").clicked() {
                    actions.push(Action::EditConnection(id));
                }
                if ui.menu_item("删除连接…").danger().clicked() {
                    actions.push(Action::AskDelete(id));
                }
                let _ = ready;
            } else {
                ui.menu_item("还没有连接").disabled(true);
            }
        });
        ui.menu("查询").children(|ui| {
            if ui
                .menu_item("执行")
                .disabled(active_tab_id.is_none())
                .clicked()
            {
                if let Some(id) = active_tab_id {
                    actions.push(Action::RunTab(id));
                }
            }
            if ui
                .menu_item("刷新结果")
                .disabled(active_tab_id.is_none())
                .clicked()
            {
                if let Some(id) = active_tab_id {
                    actions.push(Action::RefreshTab(id));
                }
            }
            ui.menu_separator();
            if ui
                .menu_item("导出为 CSV…")
                .icon(IconName::Download)
                .disabled(active_tab_id.is_none())
                .clicked()
            {
                if let Some(id) = active_tab_id {
                    actions.push(Action::ExportTab(id));
                }
            }
            ui.menu_separator();
            if ui.menu_item("SQL 历史").icon(IconName::History).clicked() {
                actions.push(Action::ToggleHistory);
            }
        });
        ui.menu("视图").children(|ui| {
            if ui
                .menu_item(if *show_inspector {
                    "隐藏属性面板"
                } else {
                    "显示属性面板"
                })
                .icon(IconName::PanelRight)
                .clicked()
            {
                actions.push(Action::ToggleInspector);
            }
            ui.menu_separator();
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
        });
        ui.menu("帮助").children(|ui| {
            if ui.menu_item("关于 RustDB Studio").clicked() {
                actions.push(Action::ShowAbout);
            }
        });
    });
}

fn toolbar(
    ui: &mut Ui<'_>,
    connections: &mut [ConnState],
    tabs: &mut [Tab],
    active_tab: &mut Option<u64>,
    show_inspector: &mut bool,
    appearance: &Appearance,
    actions: &mut Vec<Action>,
) {
    ui.row()
        .w_fill()
        .px(10)
        .py(6)
        .gap(6)
        .items_center()
        .children(|ui| {
            if ui
                .button("新建连接")
                .outline()
                .small()
                .icon(IconName::Plus)
                .clicked()
            {
                actions.push(Action::NewConnection);
            }
            if ui
                .button("新建查询")
                .outline()
                .small()
                .icon(IconName::Terminal)
                .clicked()
            {
                actions.push(Action::NewQueryTab(active_connection(active_tab, tabs)));
            }
            ui.vertical_separator();
            let conn = active_connection(active_tab, tabs)
                .and_then(|id| connections.iter().find(|c| c.cfg.id == id))
                .or_else(|| connections.first());
            match conn {
                Some(conn) => {
                    ui.text(conn.cfg.name.clone()).text_sm();
                    match &conn.status {
                        ConnStatus::Ready => {
                            ui.badge("已连接").success();
                        }
                        ConnStatus::Connecting => {
                            ui.spinner().size(12);
                            ui.text("连接中…").muted().text_sm();
                        }
                        ConnStatus::Error(_) => {
                            ui.badge("连接失败").danger();
                        }
                        ConnStatus::Disconnected => {
                            ui.badge("未连接");
                        }
                    }
                }
                None => {
                    ui.text("还没有连接").muted().text_sm();
                }
            }
            ui.spacer();
            let dark = matches!(appearance, Appearance::Dark);
            if ui
                .button("")
                .icon(if dark { IconName::Sun } else { IconName::Moon })
                .ghost()
                .small()
                .icon_only()
                .tooltip(if dark {
                    "切换到浅色"
                } else {
                    "切换到深色"
                })
                .clicked()
            {
                actions.push(Action::SetAppearance(Some(!dark)));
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
        });
}

fn sidebar(
    ui: &mut Ui<'_>,
    connections: &mut [ConnState],
    selected: &mut Option<NodeKey>,
    expanded: &mut std::collections::BTreeSet<NodeKey>,
    filter: &mut String,
    history: &[HistoryEntry],
    history_open: &mut bool,
    history_height: &mut f32,
    actions: &mut Vec<Action>,
) {
    let t = ui.theme();
    let tint = t.background.mix(t.foreground, 0.025);
    ui.container(Style::column().w_fill().h_fill().bg(tint))
        .children(|ui| {
            ui.row()
                .w_fill()
                .px(10)
                .py(8)
                .gap(6)
                .items_center()
                .children(|ui| {
                    ui.text("对象").text_sm().muted();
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
                        .icon(IconName::Refresh)
                        .ghost()
                        .small()
                        .icon_only()
                        .tooltip("刷新当前连接")
                        .clicked()
                    {
                        let id = selected
                            .as_ref()
                            .map(NodeKey::connection)
                            .or_else(|| connections.first().map(|c| c.cfg.id));
                        if let Some(id) = id {
                            actions.push(Action::RefreshConnection(id));
                        }
                    }
                });
            ui.container(Style::row().w_fill().px(10).pb(8))
                .children(|ui| {
                    ui.text_input(filter).placeholder("筛选表名…").w_fill();
                });
            let open = *history_open;
            let mut second = if open { *history_height } else { 34.0 };
            let min = if open { 110.0 } else { 34.0 };
            let max = if open { 380.0 } else { 34.0 };
            ui.resizable(&mut second)
                .vertical()
                .size_second()
                .min(min)
                .max(max)
                .min_rest(140.0)
                .first(|ui| tree_area(ui, connections, selected, expanded, filter, actions))
                .second(|ui| history_block(ui, history, open, actions));
            if open {
                *history_height = second;
            }
        });
}

fn tree_area(
    ui: &mut Ui<'_>,
    connections: &mut [ConnState],
    selected: &mut Option<NodeKey>,
    expanded: &mut std::collections::BTreeSet<NodeKey>,
    filter: &mut String,
    actions: &mut Vec<Action>,
) {
    if connections.is_empty() {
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
                for conn in connections.iter_mut() {
                    connection_node(tree, conn, filter, actions);
                }
            });
        });
    }
}

fn connection_node(
    tree: &mut cpui::TreeUi<'_, '_, NodeKey>,
    conn: &mut ConnState,
    filter: &str,
    actions: &mut Vec<Action>,
) {
    let id = conn.cfg.id;
    let label = match &conn.status {
        ConnStatus::Disconnected => conn.cfg.name.clone(),
        ConnStatus::Connecting => format!("{} · 连接中…", conn.cfg.name),
        ConnStatus::Ready => conn.cfg.name.clone(),
        ConnStatus::Error(_) => format!("{} · 连接失败", conn.cfg.name),
    };
    let response = tree
        .item(NodeKey::Connection(id), label)
        .icon(IconName::Database)
        .children(|tree| match &conn.status {
            ConnStatus::Ready => {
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
                } else {
                    conn.request_schemas();
                    tree.item(NodeKey::Schema(id, String::from("\u{1}loading")), "加载中…")
                        .icon(IconName::Refresh)
                        .show();
                }
            }
            ConnStatus::Connecting => {
                tree.item(
                    NodeKey::Schema(id, String::from("\u{1}connecting")),
                    "正在连接…",
                )
                .icon(IconName::Refresh)
                .show();
            }
            ConnStatus::Error(message) => {
                tree.item(
                    NodeKey::Schema(id, String::from("\u{1}error")),
                    format!("连接失败：{message}"),
                )
                .show();
            }
            ConnStatus::Disconnected => {
                tree.item(NodeKey::Schema(id, String::from("\u{1}offline")), "未连接")
                    .show();
            }
        });
    if response.submitted() {
        if conn.status.is_ready() {
            actions.push(Action::NewQueryTab(Some(id)));
        } else {
            actions.push(Action::Connect(id));
        }
    }
    tree.ui().context_menu(&response).children(|ui| {
        if ui.menu_item("新建查询").icon(IconName::Terminal).clicked() {
            actions.push(Action::NewQueryTab(Some(id)));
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
        if ui.menu_item("编辑连接…").clicked() {
            actions.push(Action::EditConnection(id));
        }
        if ui.menu_item("删除连接…").danger().clicked() {
            actions.push(Action::AskDelete(id));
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
        if ui.menu_item("刷新").icon(IconName::Refresh).clicked() {
            actions.push(Action::RefreshSchema(id, schema.to_string()));
        }
        if ui.menu_item("新建查询").clicked() {
            actions.push(Action::NewQueryTab(Some(id)));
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
                        tree.item(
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
        if ui.menu_item("刷新列").icon(IconName::Refresh).clicked() {
            actions.push(Action::RefreshTable(
                id,
                schema.to_string(),
                table.name.clone(),
            ));
        }
    });
}

fn history_block(ui: &mut Ui<'_>, history: &[HistoryEntry], open: bool, actions: &mut Vec<Action>) {
    ui.row()
        .w_fill()
        .px(10)
        .py(6)
        .items_center()
        .children(|ui| {
            if ui
                .button(format_args!(
                    "SQL 历史 ({}) {}",
                    history.len(),
                    if open { "▾" } else { "▸" }
                ))
                .ghost()
                .small()
                .clicked()
            {
                actions.push(Action::ToggleHistory);
            }
            ui.spacer();
            if open && !history.is_empty() {
                if ui
                    .button("清空")
                    .ghost()
                    .small()
                    .tooltip("清空历史")
                    .clicked()
                {
                    actions.push(Action::ClearHistory);
                }
            }
        });
    if open {
        if history.is_empty() {
            ui.container(Style::default().w_fill().px(10).pb(8))
                .children(|ui| {
                    ui.text("还没有执行过 SQL").muted().text_sm();
                });
        } else {
            ui.scroll().fill().children(|ui| {
                for (index, entry) in history.iter().enumerate() {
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
    }
}

fn workspace(
    ui: &mut Ui<'_>,
    connections: &mut [ConnState],
    tabs: &mut [Tab],
    active_tab: &mut Option<u64>,
    selected: &mut Option<NodeKey>,
    show_inspector: &mut bool,
    inspector_width: &mut f32,
    editor_height: &mut f32,
    actions: &mut Vec<Action>,
) {
    if *show_inspector {
        ui.resizable(inspector_width)
            .size_second()
            .min(220.0)
            .max(520.0)
            .min_rest(460.0)
            .first(|ui| main_area(ui, connections, tabs, active_tab, editor_height, actions))
            .second(|ui| inspector(ui, connections, selected, tabs, active_tab, actions));
    } else {
        main_area(ui, connections, tabs, active_tab, editor_height, actions);
    }
}

fn main_area(
    ui: &mut Ui<'_>,
    connections: &mut [ConnState],
    tabs: &mut [Tab],
    active_tab: &mut Option<u64>,
    editor_height: &mut f32,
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
            tab_body(ui, tab, connections, editor_height, actions);
        } else {
            welcome(ui, actions);
        }
    });
}

fn welcome(ui: &mut Ui<'_>, actions: &mut Vec<Action>) {
    ui.empty("RustDB Studio")
        .icon(IconName::Database)
        .description("连接 SQLite、MySQL 或 PostgreSQL，浏览对象树，编写并执行 SQL。")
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
                ui.text("Ctrl+Enter 执行 · Ctrl+T 新建查询 · Ctrl+W 关闭标签页 · F5 刷新")
                    .muted()
                    .text_sm();
            });
        });
}

fn tab_bar(ui: &mut Ui<'_>, tabs: &[Tab], active_tab: &mut Option<u64>, actions: &mut Vec<Action>) {
    let list: Vec<(u64, String)> = tabs.iter().map(|t| (t.id, t.title.clone())).collect();
    let mut active = (*active_tab).unwrap_or(tabs[0].id);
    let mut closed = None;
    ui.tabs(&mut active, &list).closable(&mut closed);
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
                .first(|ui| editor(ui, tab))
                .second(|ui| results(ui, tab, kind, actions));
        }
        TabKind::Table => results(ui, tab, kind, actions),
    }
}

fn tab_toolbar(
    ui: &mut Ui<'_>,
    tab: &mut Tab,
    connections: &mut [ConnState],
    actions: &mut Vec<Action>,
) {
    let id = tab.id;
    let t = ui.theme();
    ui.row()
        .w_fill()
        .px(10)
        .py(6)
        .gap(8)
        .items_center()
        .bg(t.background)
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
                    ui.text("上限").muted().text_sm();
                    ui.container(Style::row().w(92)).children(|ui| {
                        ui.select(
                            &mut tab.limit,
                            &[(100usize, "100"), (1000, "1,000"), (5000, "5,000")],
                        )
                        .w_fill();
                    });
                    ui.text("行").muted().text_sm();
                }
                TabKind::Table => {
                    if let Some((schema, table)) = &tab.object {
                        ui.icon(IconName::Table);
                        ui.text(format_args!("{schema} / {table}")).text_sm();
                    }
                    if ui
                        .button("刷新")
                        .small()
                        .icon(IconName::Refresh)
                        .disabled(tab.running)
                        .clicked()
                    {
                        actions.push(Action::RefreshTab(id));
                    }
                    if ui.button("生成 SQL").small().clicked() {
                        if let (Some(conn), Some((schema, table))) = (tab.conn, tab.object.clone())
                        {
                            actions.push(Action::GenerateSelect(conn, schema, table));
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
            if ui
                .button("导出 CSV")
                .small()
                .outline()
                .icon(IconName::Download)
                .disabled(tab.result.is_none())
                .clicked()
            {
                actions.push(Action::ExportTab(id));
            }
        });
}

fn editor(ui: &mut Ui<'_>, tab: &mut Tab) {
    let t = ui.theme();
    ui.container(
        Style::column()
            .w_fill()
            .h_fill()
            .bg(t.background)
            .px(10)
            .py(6),
    )
    .children(|ui| {
        ui.text_input(&mut tab.sql)
            .multiline(12)
            .mono()
            .no_wrap()
            .h_fill()
            .placeholder("在这里输入 SQL，Ctrl+Enter 执行");
    });
}

fn results(ui: &mut Ui<'_>, tab: &mut Tab, kind: DbKind, actions: &mut Vec<Action>) {
    let t = ui.theme();
    ui.column().w_fill().h_fill().children(|ui| {
        ui.row()
            .w_fill()
            .px(12)
            .py(5)
            .gap(10)
            .items_center()
            .bg(t.background.mix(t.foreground, 0.02))
            .children(|ui| {
                ui.text("结果").text_sm().muted();
                if let Some(result) = &tab.result {
                    ui.text(format_args!("{} 行", result.rows.len()))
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
                ui.spacer();
                if tab.kind == TabKind::Query {
                    ui.text("点击表头排序").text_sm().muted();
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
            grid(ui, tab, kind, actions);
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

fn grid(ui: &mut Ui<'_>, tab: &mut Tab, _kind: DbKind, actions: &mut Vec<Action>) {
    let id = tab.id;
    let is_table = tab.kind == TabKind::Table;
    let mut sort: Option<Sort> = tab.sort;
    let sort_changed;
    let numeric;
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
        let rows = result.rows.len();
        let table = ui
            .table(&columns, rows)
            .h_fill()
            .row_height(24)
            .sort(&mut sort)
            .show(|row, index| {
                row.text(index + 1).muted().text_sm();
                if let Some(values) = result.rows.get(index) {
                    for value in values {
                        match value {
                            Some(text) => {
                                row.text(text).mono().text_sm();
                            }
                            None => {
                                row.text("NULL").muted().text_sm();
                            }
                        }
                    }
                }
            });
        sort_changed = table.sort_changed();
    }
    tab.sort = sort;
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

fn pagination(ui: &mut Ui<'_>, tab: &mut Tab, actions: &mut Vec<Action>) {
    let id = tab.id;
    let id_owned = id;
    let rows = tab.result.as_ref().map(|r| r.rows.len()).unwrap_or(0);
    let page = tab.page;
    let page_size = tab.page_size;
    let t = ui.theme();
    ui.row()
        .w_fill()
        .px(12)
        .py(5)
        .gap(8)
        .items_center()
        .bg(t.background.mix(t.foreground, 0.02))
        .children(|ui| {
            if ui
                .button("上一页")
                .small()
                .outline()
                .disabled(page == 0 || tab.running)
                .clicked()
            {
                tab.page = tab.page.saturating_sub(1);
                actions.push(Action::RefreshTab(id_owned));
            }
            ui.text(format_args!("第 {} 页", page + 1))
                .text_sm()
                .muted();
            if ui
                .button("下一页")
                .small()
                .outline()
                .disabled(rows < page_size || tab.running)
                .clicked()
            {
                tab.page += 1;
                actions.push(Action::RefreshTab(id_owned));
            }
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
                actions.push(Action::RefreshTab(id_owned));
            }
            ui.spacer();
            ui.text(format_args!("本页 {rows} 行")).text_sm().muted();
        });
}

fn inspector(
    ui: &mut Ui<'_>,
    connections: &mut [ConnState],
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
    ui.text(table.to_string());
    ui.text(format_args!("{} / {}", conn.cfg.kind.label(), schema))
        .muted()
        .text_sm();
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
    ui.text(name);
    ui.text(kind.label()).muted().text_sm();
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
}

fn status_bar(
    ui: &mut Ui<'_>,
    status: &mut String,
    connections: &mut [ConnState],
    tabs: &mut [Tab],
    active_tab: &mut Option<u64>,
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
                ui.text(conn.cfg.summary()).text_sm().muted();
            }
            ui.text(format_args!("RustDB Studio {}", env!("CARGO_PKG_VERSION")))
                .text_sm()
                .muted();
        });
}

fn connection_dialog(ui: &mut Ui<'_>, dialog: &mut ConnDialog, actions: &mut Vec<Action>) {
    let title = if dialog.editing.is_some() {
        "编辑连接"
    } else {
        "新建连接"
    };
    let closed = ui.dialog("connection").title(title).children(|ui| {
        ui.column().w(460).gap(8).children(|ui| {
            ui.text("名称").text_sm().muted();
            ui.text_input(&mut dialog.draft.name)
                .placeholder("例如：本地 SQLite")
                .w_fill();
            ui.text("类型").text_sm().muted();
            let kinds = [
                (DbKind::Sqlite, "SQLite"),
                (DbKind::MySql, "MySQL"),
                (DbKind::Postgres, "PostgreSQL"),
            ];
            if ui.select(&mut dialog.draft.kind, &kinds).w_fill().changed() {
                dialog.draft.port = dialog.draft.kind.default_port();
            }
            if matches!(dialog.draft.kind, DbKind::Sqlite) {
                ui.text("数据库文件").text_sm().muted();
                ui.row().w_fill().gap(6).children(|ui| {
                    ui.text_input(&mut dialog.draft.database)
                        .placeholder("/home/user/data.db")
                        .w_fill();
                    if ui.button("浏览…").clicked() {
                        ui.show_file_dialog(
                            "sqlite-file",
                            FileDialog::open_file()
                                .title("选择 SQLite 数据库")
                                .filter("SQLite", &["db", "sqlite", "sqlite3"]),
                        );
                    }
                });
                if let Some(path) = ui
                    .file_dialog_result("sqlite-file")
                    .and_then(|paths| paths.first())
                {
                    dialog.draft.database = path.display().to_string();
                }
                ui.text("文件不存在时会自动创建").muted().text_sm();
            } else {
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.column().w_fill().gap(4).children(|ui| {
                        ui.text("主机").text_sm().muted();
                        ui.text_input(&mut dialog.draft.host).w_fill();
                    });
                    ui.column().w(110).gap(4).children(|ui| {
                        ui.text("端口").text_sm().muted();
                        ui.number_input(&mut dialog.draft.port, 1..=65535).w_fill();
                    });
                });
                ui.text("用户名").text_sm().muted();
                ui.text_input(&mut dialog.draft.user)
                    .placeholder("root")
                    .w_fill();
                ui.text("密码").text_sm().muted();
                ui.text_input(&mut dialog.draft.password)
                    .password()
                    .revealable()
                    .w_fill();
                ui.text("数据库（可选）").text_sm().muted();
                ui.text_input(&mut dialog.draft.database)
                    .placeholder("默认数据库")
                    .w_fill();
            }
            ui.checkbox(&mut dialog.draft.save_password, "保存密码到本地");
            if let Some(error) = &dialog.error {
                ui.alert(error.clone()).danger();
            }
            ui.container(Style::default().h(6));
            ui.row().w_fill().justify_end().gap(8).children(|ui| {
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

fn delete_dialog(
    ui: &mut Ui<'_>,
    connections: &mut [ConnState],
    pending_delete: &mut Option<u64>,
    actions: &mut Vec<Action>,
) {
    let Some(id) = *pending_delete else {
        return;
    };
    let name = connections
        .iter()
        .find(|c| c.cfg.id == id)
        .map(|c| c.cfg.name.clone())
        .unwrap_or_else(|| String::from("该连接"));
    let confirmed = ui
        .alert_dialog("delete", format_args!("删除连接「{name}」？"))
        .description("连接配置与相关标签页会被移除，数据库本身不受影响。")
        .confirm("删除")
        .danger()
        .confirmed();
    if confirmed {
        actions.push(Action::DeleteConnection(id));
        *pending_delete = None;
    } else if ui.dialog_dismissed("delete") {
        *pending_delete = None;
    }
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
                ui.text("支持 SQLite、MySQL、PostgreSQL。")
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
