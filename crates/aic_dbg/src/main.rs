use aic_core::external_calculations::{
    CalculationFormulaKind, CalculationFormulaRecord, CALCULATION_FORMULAS_FORM_PREFIX,
};
use aic_core::formulas::{FormulaCache, FormulaError};
use dotenv::dotenv;
use gpui::prelude::FluentBuilder;
use gpui::*;
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::clipboard::Clipboard;
use gpui_component::label::Label;
use gpui_component::scroll::ScrollableElement;
use gpui_component::select::{SearchableVec, Select, SelectItem, SelectState};
use gpui_component::tab::{Tab, TabBar};
use gpui_component::table::{
    Column, ColumnGroup, DataTable, Table, TableBody, TableCell, TableDelegate, TableHead,
    TableHeader, TableRow, TableState,
};
use gpui_component::tag::Tag;
use gpui_component::text::Text;
use gpui_component::tooltip::Tooltip;
use gpui_component::*;
use openapi_activityinfo::apis::configuration::Configuration;
use openapi_activityinfo::apis::{Api, ApiClient};
use openapi_activityinfo::models::{Database, DatabaseTree};
use serde_json::Value;
use std::cmp::PartialEq;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

actions!(aic_dbg, [Quit]);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum AICTab {
    #[default]
    Databases = 0,
    Formulas = 1,
    Executions = 2,
    Runtime = 3,
}

impl AICTab {
    fn from_index(index: usize) -> Self {
        match index {
            0 => AICTab::Databases,
            1 => AICTab::Formulas,
            _ => AICTab::Databases,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DatabaseValidationStatus {
    Pending,
    Compatible,
    Incompatible(String),
}

#[derive(Debug, Clone)]
struct CheckedDatabase {
    db: Database,
    status: DatabaseValidationStatus,
}

impl CheckedDatabase {
    fn new(db: Database) -> Self {
        Self {
            db,
            status: DatabaseValidationStatus::Pending,
        }
    }

    fn status_tag(&self) -> impl IntoElement {
        match &self.status {
            DatabaseValidationStatus::Pending => div()
                .child(
                    Tag::color(ColorName::Orange)
                        .gap_1()
                        .child(Icon::new(IconName::Ellipsis))
                        .child("Checking"),
                )
                .into_any_element(),
            DatabaseValidationStatus::Compatible => div()
                .child(
                    Tag::color(ColorName::Green)
                        .gap_1()
                        .child(Icon::new(IconName::Check))
                        .child("Compatible"),
                )
                .into_any_element(),
            DatabaseValidationStatus::Incompatible(reason) => {
                let error_message = reason.clone();
                div()
                    .child(
                        Tag::color(ColorName::Red)
                            .gap_1()
                            .child(Icon::new(IconName::CircleX))
                            .child("Incompatible"),
                    )
                    .id("basic-tooltip")
                    .tooltip(move |window, cx| {
                        Tooltip::new(error_message.clone()).build(window, cx)
                    })
                    .into_any_element()
            }
        }
    }
}

impl SelectItem for CheckedDatabase {
    type Value = String;

    fn title(&self) -> SharedString {
        SharedString::from(self.db.label.clone())
    }

    fn value(&self) -> &Self::Value {
        &self.db.database_id
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum FormulaValidationStatus {
    Valid,
    Invalid(FormulaError),
}

struct FormulasTableDelegate {
    data: Vec<CalculationFormulaRecord>,
    columns: Vec<Column>,
    parsed_formulas: HashMap<String, FormulaValidationStatus>,
    valid_fields: HashSet<String>,
    form_ids: HashMap<String, String>,
}

impl FormulasTableDelegate {
    fn new() -> Self {
        Self {
            data: Vec::new(),
            columns: vec![
                Column::new("order", "Order")
                    .width(px(48.))
                    .resizable(false),
                Column::new("type", "Type").width(px(76.)).resizable(false),
                Column::new("form", "Form").width(px(172.)).resizable(true),
                Column::new("field", "Field")
                    .width(px(118.))
                    .resizable(true),
                Column::new("filter", "Filter")
                    .width(px(210.))
                    .resizable(true),
                Column::new("formula", "Formula")
                    .width(px(220.))
                    .resizable(true),
            ],
            parsed_formulas: HashMap::new(),
            valid_fields: HashSet::new(),
            form_ids: HashMap::new(),
        }
    }
}

impl TableDelegate for FormulasTableDelegate {
    fn columns_count(&self, _cx: &App) -> usize {
        self.columns.len()
    }

    fn rows_count(&self, _cx: &App) -> usize {
        self.data.len()
    }

    fn column(&self, col_ix: usize, _cx: &App) -> Column {
        self.columns[col_ix].clone()
    }

    fn group_headers(&self, _cx: &App) -> Option<Vec<Vec<ColumnGroup>>> {
        Some(vec![vec![
            ColumnGroup {
                label: "Execution".into(),
                span: 2,
            },
            ColumnGroup {
                label: "Target".into(),
                span: 2,
            },
            ColumnGroup {
                label: "Formulas".into(),
                span: 2,
            },
        ]])
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let row = &self.data[row_ix];
        let col = &self.columns[col_ix];
        match col.key.as_ref() {
            "order" => div()
                .child(row.order.unwrap_or_default().to_string())
                .w_full()
                .text_center()
                .into_any_element(),
            "type" => Tag::new()
                .outline()
                .child(match &row.kind {
                    CalculationFormulaKind::Internal => "Internal".to_string(),
                    CalculationFormulaKind::External => "External".to_string(),
                })
                .into_any_element(),
            "form" => {
                let form_id = self
                    .form_ids
                    .get(&row.form_label)
                    .cloned()
                    .unwrap_or_default();
                div()
                    .flex()
                    .justify_start()
                    .child(
                        Button::new(format!("link-{}-{}", row_ix, col_ix))
                            .link()
                            .small()
                            .label(row.form_label.clone())
                            .on_click(move |_, _, _| {
                                open::that(format!(
                                    "https://3w.humanitarianaction.info/app#form/{}",
                                    form_id
                                ))
                                .ok();
                            }),
                    )
                    .into_any_element()
            }
            "field" => {
                let is_valid = self.valid_fields.contains(&row.field_code);
                div()
                    .child(row.field_code.clone())
                    .text_color(if is_valid {
                        cx.theme().green
                    } else {
                        cx.theme().red
                    })
                    .bg(if is_valid {
                        cx.theme().green_light.alpha(0.05)
                    } else {
                        cx.theme().red_light.alpha(0.05)
                    })
                    .into_any_element()
            }
            "filter" => {
                let filter_label = row
                    .filter
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("(none)");
                let status = row
                    .filter
                    .as_ref()
                    .filter(|s| !s.is_empty())
                    .and_then(|filter| self.parsed_formulas.get(filter));
                let this = div().child(filter_label.to_string());
                let this = match status {
                    Some(FormulaValidationStatus::Invalid(err)) => {
                        let err_string = err.to_string();
                        div()
                            .id(format!("invalid-formula-cell-{}-{}", row_ix, col_ix))
                            .child(
                                this.text_color(cx.theme().red)
                                    .bg(cx.theme().red_light.alpha(0.05)),
                            )
                            .tooltip(move |window, cx| {
                                Tooltip::new(err_string.clone()).build(window, cx)
                            })
                            .into_any_element()
                    }
                    _ => this
                        .text_color(cx.theme().green)
                        .bg(cx.theme().green_light.alpha(0.05))
                        .into_any_element(),
                };
                this
            }
            "formula" => {
                let status = self.parsed_formulas.get(&row.formula);
                let this = div().child(row.formula.clone());
                let this = match status {
                    Some(FormulaValidationStatus::Invalid(err)) => {
                        let err_string = err.to_string();
                        div()
                            .id(format!("invalid-formula-cell-{}-{}", row_ix, col_ix))
                            .child(
                                this.text_color(cx.theme().red)
                                    .bg(cx.theme().red_light.alpha(0.05)),
                            )
                            .tooltip(move |window, cx| {
                                Tooltip::new(err_string.clone()).build(window, cx)
                            })
                            .into_any_element()
                    }
                    _ => this
                        .text_color(cx.theme().green)
                        .bg(cx.theme().green_light.alpha(0.05))
                        .into_any_element(),
                };
                this
            }
            _ => "".to_string().into_any_element(),
        }
    }
}

pub struct AICDebugger {
    client: Arc<ApiClient>,
    active_tab: AICTab,
    active_db: Entity<SelectState<SearchableVec<CheckedDatabase>>>,
    formulas_state: Entity<TableState<FormulasTableDelegate>>,
    pending_db_items: Option<SearchableVec<CheckedDatabase>>,
    databases: Vec<CheckedDatabase>,
    rt: Arc<tokio::runtime::Runtime>,
}

impl AICDebugger {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("Failed to create Tokio runtime");
        let rt = Arc::new(rt);
        let mut api_config = Configuration::default();
        api_config.bearer_access_token =
            Some(std::env::var("API_TOKEN").expect("Missing API_TOKEN env var"));
        let api_config = Arc::new(api_config);
        let client = ApiClient::new(api_config.clone());
        let active_db = cx.new(|cx| {
            SelectState::new(
                SearchableVec::<CheckedDatabase>::new(vec![]),
                None,
                window,
                cx,
            )
            .searchable(true)
        });
        let delegate = FormulasTableDelegate::new();
        let formulas_state = cx.new(|cx| TableState::new(delegate, window, cx).sortable(true));
        let mut debugger = Self {
            client: Arc::new(client),
            active_tab: AICTab::Databases,
            active_db,
            formulas_state,
            pending_db_items: None,
            databases: Vec::new(),
            rt,
        };
        cx.observe(&debugger.active_db, |this, _entity, cx| {
            if this.active_tab == AICTab::Formulas {
                this.fetch_formulas(cx);
            }
        })
        .detach();
        debugger.fetch_databases(cx);
        debugger
    }

    fn validate_database(&mut self, index: usize, cx: &mut Context<Self>) {
        let client = Arc::clone(&self.client);
        let db_id = self.databases[index].db.database_id.clone();

        cx.spawn(async move |this, cx| {
            let result = tokio::task::spawn(async move {
                let calculation_records = Self::get_calculation_formulas(client, db_id)
                    .await
                    .map_err(|e| e)?;
                for (i, record_value) in calculation_records.0.iter().enumerate() {
                    serde_json::from_value::<CalculationFormulaRecord>(record_value.clone())
                        .map_err(|e| format!("Record {} is invalid: {}", i, e))?;
                }
                Ok(())
            })
            .await
            .unwrap_or_else(|e| Err(format!("Join Error: {}", e)));

            this.update(cx, |this, cx| {
                if let Some(entry) = this.databases.get_mut(index) {
                    match result {
                        Ok(_) => {
                            entry.status = DatabaseValidationStatus::Compatible;
                            this.pending_db_items = Some(SearchableVec::new(
                                this.databases
                                    .iter()
                                    .cloned()
                                    .filter(|db| db.status == DatabaseValidationStatus::Compatible)
                                    .collect::<Vec<CheckedDatabase>>(),
                            ));
                        }
                        Err(e) => {
                            entry.status = DatabaseValidationStatus::Incompatible(e);
                        }
                    }
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    async fn get_calculation_formulas(
        client: Arc<ApiClient>,
        db_id: String,
    ) -> Result<(Vec<Value>, DatabaseTree), String> {
        let tree = client
            .default_api()
            .get_database_tree_get(&*db_id)
            .await
            .map_err(|e| format!("API Error: {:?}", e))?;
        let calculation_formulas_form = tree
            .resources
            .iter()
            .find(|&res| res.label.starts_with(CALCULATION_FORMULAS_FORM_PREFIX))
            .ok_or_else(|| {
                format!(
                    "Missing required form: {}",
                    CALCULATION_FORMULAS_FORM_PREFIX
                )
            })?;
        let calculation_records = client
            .default_api()
            .get_form_get(&*calculation_formulas_form.id)
            .await
            .map_err(|e| format!("Records API Error: {:?}", e))?;
        Ok((calculation_records, tree))
    }

    fn fetch_databases(&mut self, cx: &mut Context<Self>) {
        let client = Arc::clone(&self.client);
        let rt = Arc::clone(&self.rt);
        cx.spawn(async move |this, cx| {
            let result = rt
                .spawn(async move { client.default_api().get_user_databases_get().await })
                .await
                .unwrap();
            this.update(cx, |this, cx| match result {
                Ok(response) => {
                    this.databases = response.into_iter().map(CheckedDatabase::new).collect();
                    for i in 0..this.databases.len() {
                        this.validate_database(i, cx);
                    }
                }
                Err(e) => eprintln!("Failed to fetch databases: {:?}", e),
            })
            .ok();
        })
        .detach();
    }

    fn fetch_formulas(&mut self, cx: &mut Context<Self>) {
        let client = Arc::clone(&self.client);
        let db_id = {
            let state = self.active_db.read(cx);
            let Some(id) = state.selected_value() else {
                return;
            };
            id.clone()
        };

        cx.spawn(async move |this, cx| {
            let result = tokio::task::spawn(async move {
                let calculation_records =
                    Self::get_calculation_formulas(client.clone(), db_id).await?;
                let records = calculation_records
                    .0
                    .iter()
                    .filter_map(|r| {
                        serde_json::from_value::<CalculationFormulaRecord>(r.clone()).ok()
                    })
                    .collect::<Vec<CalculationFormulaRecord>>();
                let mut valid_fields = HashSet::new();
                for rec in &records {
                    let target_form = calculation_records
                        .1
                        .resources
                        .iter()
                        .find(|&res| res.label == rec.form_label)
                        .ok_or_else(|| format!("Missing required form: {}", rec.form_label))?;
                    let suffix = match rec.kind {
                        CalculationFormulaKind::Internal => "_ICALC",
                        CalculationFormulaKind::External => "_ECALC",
                    };
                    let expected_field = format!("{}{}", rec.field_code, suffix);
                    let schema = client
                        .default_api()
                        .get_form_schema_get(&*target_form.id)
                        .await
                        .map_err(|e| format!("Fields API Error: {:?}", e))?;

                    if schema
                        .elements
                        .iter()
                        .any(|f| f.code.as_deref() == Some(&expected_field))
                    {
                        valid_fields.insert(rec.field_code.clone());
                    }
                }
                let mut form_ids = HashMap::new();
                for res in &calculation_records.1.resources {
                    form_ids.insert(res.label.clone(), res.id.clone());
                }
                Ok::<_, String>((records, valid_fields, form_ids))
            })
            .await
            .unwrap_or_else(|e| Err(format!("Join Error: {}", e)));

            this.update(cx, |this, cx| match result {
                Ok((records, valid_fields, form_ids)) => {
                    let cache = FormulaCache::default();
                    let mut parsed_formulas = HashMap::new();
                    for rec in &records {
                        if let Some(filter) = rec
                            .filter
                            .as_ref()
                            .filter(|filter| !filter.is_empty())
                        {
                            parsed_formulas.insert(
                                filter.clone(),
                                match cache.get_or_compile(filter.as_str()) {
                                    Ok(_) => FormulaValidationStatus::Valid,
                                    Err(err) => FormulaValidationStatus::Invalid(err),
                                },
                            );
                        }
                        let formula = rec.formula.clone();
                        parsed_formulas.insert(
                            formula.clone(),
                            match cache.get_or_compile(&*formula) {
                                Ok(_) => FormulaValidationStatus::Valid,
                                Err(err) => FormulaValidationStatus::Invalid(err),
                            },
                        );
                    }
                    this.formulas_state.update(cx, |state, _cx| {
                        let delegate = state.delegate_mut();
                        delegate.form_ids = form_ids;
                        delegate.parsed_formulas = parsed_formulas;
                        delegate.valid_fields = valid_fields;
                        delegate.data = records;
                    });
                    cx.notify();
                }
                Err(e) => eprintln!("Failed to fetch formulas: {:?}", e),
            })
            .ok();
        })
        .detach();
    }

    fn render_databases_tab(&self, _cx: &Context<Self>) -> impl IntoElement {
        v_flex().size_full().overflow_y_scrollbar().child(
            Table::new()
                .child(
                    TableHeader::new().child(
                        TableRow::new()
                            .child(TableHead::new().child("ID"))
                            .child(TableHead::new().child("Name"))
                            .child(TableHead::new().child("Compatibility").text_right())
                            .child(TableHead::new().child("Schedule").text_right().w_72()),
                    ),
                )
                .child(TableBody::new().children(self.databases.iter().map(|db| {
                    TableRow::new()
                        .child(
                            TableCell::new().child(
                                h_flex()
                                    .justify_between()
                                    .size_full()
                                    .child(Label::new("").secondary(db.db.database_id.clone()))
                                    .child(
                                        Clipboard::new(format!("dbid-{}", db.db.database_id))
                                            .value(db.db.database_id.clone()),
                                    ),
                            ),
                        )
                        .child(TableCell::new().child(db.db.label.clone()))
                        .child(TableCell::new().text_right().child(db.status_tag()))
                        .child(
                            TableCell::new()
                                .text_right()
                                .child(
                                    Button::new(format!("button-{}", db.db.database_id))
                                        .label("Disabled")
                                        .small()
                                        .disabled(true),
                                )
                                .w_72(),
                        )
                }))),
        )
    }

    fn render_formulas_tab(&self, _cx: &Context<Self>) -> impl IntoElement {
        DataTable::new(&self.formulas_state).small().stripe(true)
    }

    fn set_active_tab(&mut self, index: usize, _window: &mut Window, cx: &mut Context<Self>) {
        let new_tab = AICTab::from_index(index);
        if self.active_tab != new_tab {
            self.active_tab = new_tab;
            if let AICTab::Formulas = self.active_tab {
                self.fetch_formulas(cx);
            }
            cx.notify();
        }
    }
}

impl Render for AICDebugger {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(items) = self.pending_db_items.take() {
            self.active_db.update(cx, |state, cx| {
                state.set_items(items, window, cx);
                if state.selected_index(cx) == None {
                    state.set_selected_index(Some(IndexPath::new(0)), window, cx);
                }
            });
        }
        let active_tab_index = self.active_tab as usize;
        v_flex()
            .size_full()
            .child(
                TitleBar::new().child(
                    h_flex()
                        .gap_4()
                        .w_full()
                        .bg(cx.theme().tab_bar)
                        .child(
                            h_flex()
                                .gap_1()
                                .child(Label::new("AIC").font_black())
                                .child("Debugger"),
                        )
                        .child(
                            TabBar::new("tabs")
                                .selected_index(active_tab_index)
                                .underline()
                                .on_click(cx.listener(|this, ix: &usize, window, cx| {
                                    this.set_active_tab(*ix, window, cx);
                                }))
                                .child(Tab::new().label("Databases"))
                                .child(Tab::new().label("Formulas"))
                                .child(Tab::new().label("Executions"))
                                .child(Tab::new().label("Runtime")),
                        )
                        .child(
                            Select::new(&self.active_db)
                                .h_9()
                                .placeholder("Select a database")
                                .disabled(self.active_tab == AICTab::Databases),
                        ),
                ),
            )
            .bg(cx.theme().background)
            .child(
                div()
                    .id("tab-content")
                    .flex_1()
                    .overflow_y_scroll()
                    .map(|this| match self.active_tab {
                        AICTab::Databases => this.child(self.render_databases_tab(cx)),
                        AICTab::Formulas => this.child(self.render_formulas_tab(cx)),
                        AICTab::Executions => {
                            this.child(Text::String(SharedString::from("Unimplemented")))
                        }
                        AICTab::Runtime => {
                            this.child(Text::String(SharedString::from("Unimplemented")))
                        }
                    }),
            )
    }
}

#[tokio::main]
async fn main() {
    dotenv().ok();

    let app = gpui_platform::application().with_assets(gpui_component_assets::Assets);

    app.run(move |cx| {
        gpui_component::init(cx);

        cx.bind_keys([
            #[cfg(target_os = "macos")]
            KeyBinding::new("cmd-q", Quit, None),
            #[cfg(not(target_os = "macos"))]
            KeyBinding::new("alt-f4", Quit, None),
        ]);

        cx.on_action(|_: &Quit, cx: &mut App| {
            cx.quit();
        });

        let window_options = WindowOptions {
            titlebar: Some(TitleBar::title_bar_options()),
            window_bounds: Some(WindowBounds::centered(size(px(860.), px(650.)), cx)),
            ..Default::default()
        };

        cx.spawn(async move |cx| {
            cx.open_window(window_options, |window, cx| {
                window.activate_window();
                window.set_window_title("AIC Debugger");
                let view = cx.new(|cx| AICDebugger::new(window, cx));
                cx.new(|cx| Root::new(view, window, cx))
            })
            .expect("Failed to open window");
        })
        .detach();
    });
}
