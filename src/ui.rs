//! 界面布局与组件。

use cpui::{
    Align, Appearance, FileDialog, IconName, KeyCode, Shortcut, Sort, Style, TableColumn, Ui,
};

use crate::app::{ConnDialog, ConnState, Studio};
use crate::model::*;

pub fn render(app: &mut Studio, ui: &mut Ui<'_>) {
    app.poll_events();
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
            confirm,
            row_editor,
            designer,
            column_editor,
            rename,
            ddl,
            status,
            history,
            history_open,
            appearance,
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
                &mut actions,
            );
            menus(
                ui,
                connections,
                tabs,
                active_tab,
                selected,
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
        confirm_dialog(ui, connections, confirm, &mut actions);
        row_editor_dialog(ui, row_editor, &mut actions);
        designer_dialog(ui, designer, &mut actions);
        add_column_dialog(ui, column_editor, &mut actions);
        rename_dialog(ui, rename, &mut actions);
        ddl_dialog(ui, ddl);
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

/// 选中节点对应的表，列节点会带上列名。
fn table_target(selected: &Option<NodeKey>) -> Option<(u64, String, String, Option<String>)> {
    match selected {
        Some(NodeKey::Table {
            conn,
            schema,
            table,
            ..
        }) => Some((*conn, schema.clone(), table.clone(), None)),
        Some(NodeKey::Column {
            conn,
            schema,
            table,
            column,
        }) => Some((*conn, schema.clone(), table.clone(), Some(column.clone()))),
        _ => None,
    }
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
    selected: &Option<NodeKey>,
    show_inspector: &mut bool,
    appearance: &Appearance,
    actions: &mut Vec<Action>,
) {
    let conn_id =
        active_connection(active_tab, tabs).or_else(|| connections.first().map(|c| c.cfg.id));
    let target = table_target(selected);
    let schema_id = match selected {
        Some(NodeKey::Schema(conn, schema)) => Some((*conn, schema.clone())),
        Some(NodeKey::Table { conn, schema, .. }) => Some((*conn, schema.clone())),
        Some(NodeKey::Column { conn, schema, .. }) => Some((*conn, schema.clone())),
        _ => None,
    };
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
                    actions.push(Action::AskDeleteConnection(id));
                }
                let _ = ready;
            } else {
                ui.menu_item("还没有连接").disabled(true);
            }
        });
        ui.menu("表").children(|ui| {
            if ui
                .menu_item("新建表…")
                .icon(IconName::Plus)
                .disabled(schema_id.is_none())
                .clicked()
            {
                if let Some((conn, schema)) = schema_id.clone() {
                    actions.push(Action::NewTable(conn, schema));
                }
            }
            ui.menu_separator();
            let Some((conn, schema, table, column)) = target.clone() else {
                ui.menu_item("先在左侧选择一张表").disabled(true);
                return;
            };
            if ui.menu_item("打开数据").icon(IconName::Table).clicked() {
                actions.push(Action::OpenTable(conn, schema.clone(), table.clone()));
            }
            if ui
                .menu_item("生成 SELECT")
                .icon(IconName::Terminal)
                .clicked()
            {
                actions.push(Action::GenerateSelect(conn, schema.clone(), table.clone()));
            }
            ui.menu_separator();
            if ui.menu_item("添加列…").clicked() {
                actions.push(Action::OpenAddColumn(conn, schema.clone(), table.clone()));
            }
            if ui
                .menu_item("删除该列…")
                .danger()
                .disabled(column.is_none())
                .clicked()
            {
                if let Some(column) = column.clone() {
                    actions.push(Action::AskDropColumn(
                        conn,
                        schema.clone(),
                        table.clone(),
                        column,
                    ));
                }
            }
            if ui.menu_item("重命名表…").clicked() {
                actions.push(Action::OpenRenameTable(conn, schema.clone(), table.clone()));
            }
            if ui.menu_item("清空表…").danger().clicked() {
                actions.push(Action::AskTruncateTable(
                    conn,
                    schema.clone(),
                    table.clone(),
                ));
            }
            if ui.menu_item("删除表…").danger().clicked() {
                actions.push(Action::AskDropTable(conn, schema.clone(), table.clone()));
            }
            ui.menu_separator();
            if ui.menu_item("查看建表 SQL").clicked() {
                actions.push(Action::ShowDdl(conn, schema, table));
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

/// 自绘标题栏：窗口按钮、拖动区域与常用操作都在这一行，省掉系统标题栏。
fn title_bar(
    ui: &mut Ui<'_>,
    connections: &mut [ConnState],
    tabs: &mut [Tab],
    active_tab: &mut Option<u64>,
    show_inspector: &mut bool,
    appearance: &Appearance,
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

fn sidebar(
    ui: &mut Ui<'_>,
    connections: &mut [ConnState],
    selected: &mut Option<NodeKey>,
    expanded: &mut std::collections::BTreeSet<NodeKey>,
    filter: &mut String,
    history: &[HistoryEntry],
    history_open: &mut bool,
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
            ui.container(Style::column().w_fill().h_fill())
                .children(|ui| tree_area(ui, connections, selected, expanded, filter, actions));
            ui.collapsible(format_args!("SQL 历史 ({})", history.len()))
                .open(history_open)
                .children(|ui| history_block(ui, history, actions));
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
                            ui.menu_separator();
                            if ui.menu_item("删除列…").danger().clicked() {
                                actions.push(Action::AskDropColumn(
                                    id,
                                    schema.to_string(),
                                    table.name.clone(),
                                    column_name.clone(),
                                ));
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

fn history_block(ui: &mut Ui<'_>, history: &[HistoryEntry], actions: &mut Vec<Action>) {
    if history.is_empty() {
        ui.container(Style::default().w_fill().px(10).pb(8))
            .children(|ui| {
                ui.text("还没有执行过 SQL").muted().text_sm();
            });
        return;
    }
    ui.row().w_fill().px(10).pb(4).justify_end().children(|ui| {
        if ui
            .button("清空")
            .ghost()
            .small()
            .icon(IconName::Trash)
            .icon_only()
            .tooltip("清空历史")
            .clicked()
        {
            actions.push(Action::ClearHistory);
        }
    });
    ui.scroll().w_fill().max_h(260).children(|ui| {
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
                ui.row().gap(5).items_center().children(|ui| {
                    ui.kbd("Ctrl+Enter");
                    ui.text("执行").muted().text_sm();
                    ui.kbd("Ctrl+T");
                    ui.text("新建查询").muted().text_sm();
                    ui.kbd("Ctrl+W");
                    ui.text("关闭标签页").muted().text_sm();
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
                        let (schema, table) = (schema.clone(), table.clone());
                        ui.icon(IconName::Table);
                        ui.breadcrumb().children(|ui| {
                            ui.item(schema);
                            ui.current(table);
                        });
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
                        .disabled(tab.running)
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
                        .tooltip("编辑选中的行")
                        .disabled(tab.running || tab.selected_rows.is_empty())
                        .clicked()
                    {
                        if let Some(row) = tab.selected_rows.iter().next().copied() {
                            actions.push(Action::EditRow(id, row));
                        }
                    }
                    if ui
                        .button("")
                        .icon(IconName::Trash)
                        .ghost()
                        .small()
                        .icon_only()
                        .tooltip("删除选中的行")
                        .disabled(tab.running || tab.selected_rows.is_empty())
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
    let id = tab.id;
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
                } else {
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
    let mut selected = tab.selected_rows.clone();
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
        let rows = result.rows.len();
        let table = ui
            .table(&columns, rows)
            .h_fill()
            .row_height(24)
            .sort(&mut sort)
            .selection(&mut selected)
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
    tab.selected_rows = selected;
    if let Some(row) = activated {
        if is_table {
            actions.push(Action::EditRow(id, row));
        }
    }
    let first_selected = tab.selected_rows.iter().next().copied();
    let selected_rows = tab.selected_rows.clone();
    ui.context_menu(&response).children(|ui| {
        if ui
            .menu_item("编辑该行")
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
    ui.container(Style::default().h(6));
    ui.row().gap(6).children(|ui| {
        if ui.button("添加列").small().outline().clicked() {
            actions.push(Action::OpenAddColumn(
                conn_id,
                schema.to_string(),
                table.to_string(),
            ));
        }
        if ui.button("重命名").small().outline().clicked() {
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
        if ui.button("清空").small().outline().clicked() {
            actions.push(Action::AskTruncateTable(
                conn_id,
                schema.to_string(),
                table.to_string(),
            ));
        }
        if ui.button("删除表").small().danger().clicked() {
            actions.push(Action::AskDropTable(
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
        ui.column().w_fill().gap(8).children(|ui| {
            ui.form().children(|ui| {
                ui.field("名称").children(|ui| {
                    ui.text_input(&mut dialog.draft.name)
                        .placeholder("例如：本地 SQLite")
                        .w_fill();
                });
                ui.field("类型").children(|ui| {
                    let kinds = [
                        (DbKind::Sqlite, "SQLite"),
                        (DbKind::MySql, "MySQL"),
                        (DbKind::Postgres, "PostgreSQL"),
                    ];
                    if ui.select(&mut dialog.draft.kind, &kinds).w_fill().changed() {
                        dialog.draft.port = dialog.draft.kind.default_port();
                    }
                });
                if matches!(dialog.draft.kind, DbKind::Sqlite) {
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
                        });
                } else {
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
                    ui.field("数据库")
                        .description("可选，留空使用服务端默认库")
                        .children(|ui| {
                            ui.text_input(&mut dialog.draft.database)
                                .placeholder("默认数据库")
                                .w_fill();
                        });
                }
            });
            ui.switch(&mut dialog.draft.save_password, "保存密码到本地");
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

fn confirm_dialog(
    ui: &mut Ui<'_>,
    connections: &mut [ConnState],
    confirm: &mut Option<Confirm>,
    actions: &mut Vec<Action>,
) {
    let Some(pending) = confirm.clone() else {
        return;
    };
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
        Confirm::DeleteRows(_) => (
            String::from("删除选中的行？"),
            String::from("被删除的行无法恢复。"),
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
    actions: &mut Vec<Action>,
) {
    let Some(designer) = designer.as_mut() else {
        return;
    };
    let types: Vec<(String, String)> = COLUMN_TYPES
        .iter()
        .map(|item| (item.to_string(), item.to_string()))
        .collect();
    ui.dialog("table-designer").title("新建表").children(|ui| {
        ui.column().w_fill().gap(8).children(|ui| {
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text("表名").text_sm().muted();
                ui.text_input(&mut designer.name)
                    .placeholder("新表名称")
                    .w_fill();
                ui.text(format_args!("模式 {}", designer.schema))
                    .text_sm()
                    .muted();
            });
            ui.separator();
            let count = designer.columns.len();
            ui.scroll().w_fill().max_h(400).children(|ui| {
                for index in 0..count {
                    ui.container(Style::column().w_fill().py(4).gap(4))
                        .children(|ui| {
                            ui.row().w_fill().gap(6).items_center().children(|ui| {
                                ui.container(Style::row().w_fill()).children(|ui| {
                                    ui.text_input(&mut designer.columns[index].name)
                                        .placeholder("列名")
                                        .w_fill();
                                });
                                ui.container(Style::row().w(170)).children(|ui| {
                                    ui.select(&mut designer.columns[index].data_type, &types)
                                        .w_fill();
                                });
                                if ui
                                    .button("")
                                    .icon(IconName::MinusCircle)
                                    .ghost()
                                    .small()
                                    .icon_only()
                                    .tooltip("删除该列")
                                    .clicked()
                                {
                                    designer.columns.remove(index);
                                }
                            });
                            ui.row().w_fill().gap(10).items_center().children(|ui| {
                                ui.checkbox(&mut designer.columns[index].primary_key, "主键");
                                ui.checkbox(&mut designer.columns[index].not_null, "非空");
                                ui.container(Style::row().w(180)).children(|ui| {
                                    ui.text_input(&mut designer.columns[index].default)
                                        .placeholder("默认值")
                                        .w_fill();
                                });
                            });
                        });
                }
            });
            if ui
                .button("添加列")
                .small()
                .outline()
                .icon(IconName::Plus)
                .clicked()
            {
                let index = designer.columns.len();
                designer.columns.push(ColumnDraft::new(index));
            }
            if let Some(error) = &designer.error {
                ui.alert(error.clone()).danger();
            }
            ui.row().w_fill().justify_end().gap(8).children(|ui| {
                if ui.button("取消").clicked() {
                    ui.close_dialog("table-designer");
                }
                if ui.button("创建").primary().clicked() {
                    actions.push(Action::SaveNewTable);
                }
            });
        });
    });
}

fn add_column_dialog(
    ui: &mut Ui<'_>,
    editor: &mut Option<ColumnEditor>,
    actions: &mut Vec<Action>,
) {
    let Some(editor) = editor.as_mut() else {
        return;
    };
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
