//! Bounded, real typed table rows for the original Data page.
use crate::SourceView;
use gpui::{
    AppContext, Context, IntoElement, KeyDownEvent, Role, Window, div, prelude::*, px, rgb,
};
use std::{
    collections::BTreeMap,
    io::{self, Write},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use wow_export_core::{
    dbd::{Schema, SqlWriter},
    table_data::Dbc,
    wdc::Wdc,
};
const ROWS: usize = 32;

pub struct TablePage {
    pub page: usize,
    query: String,
    regex: bool,
    pub rows: Vec<Vec<String>>,
    pub more: bool,
    row_ids: Vec<usize>,
    selected: BTreeMap<usize, Vec<String>>,
    selected_bytes: usize,
}
impl TablePage {
    fn new(page: usize, query: &str, regex: bool) -> Self {
        Self {
            page,
            query: query.to_owned(),
            regex,
            rows: Vec::new(),
            more: false,
            row_ids: Vec::new(),
            selected: BTreeMap::new(),
            selected_bytes: 0,
        }
    }
    fn selected_row_bytes(row: &[String]) -> usize {
        row.iter()
            .map(|v| v.len() + std::mem::size_of::<String>())
            .sum()
    }
    pub(super) fn toggle(&mut self, index: usize) -> io::Result<()> {
        let Some(&id) = self.row_ids.get(index) else {
            return Ok(());
        };
        if let Some(row) = self.selected.remove(&id) {
            self.selected_bytes -= Self::selected_row_bytes(&row);
        } else {
            let row = &self.rows[index];
            let bytes = Self::selected_row_bytes(row);
            if self.selected.len() >= 8192
                || self.selected_bytes.saturating_add(bytes) > 16 * 1024 * 1024
            {
                return Err(io::Error::other(
                    "Data selection limit reached (8192 rows or 16 MiB)",
                ));
            }
            self.selected_bytes += bytes;
            self.selected.insert(id, row.clone());
        }
        Ok(())
    }
    pub(super) fn is_selected(&self, index: usize) -> bool {
        self.row_ids
            .get(index)
            .is_some_and(|id| self.selected.contains_key(id))
    }
    pub(super) fn selected_count(&self) -> usize {
        self.selected.len()
    }
    fn inherit_selection(&mut self, old: &mut Self) {
        self.selected = std::mem::take(&mut old.selected);
        self.selected_bytes = std::mem::take(&mut old.selected_bytes);
    }
    fn clear_selection(&mut self) {
        self.selected.clear();
        self.selected_bytes = 0;
    }
    fn copy_sql(&self, schema: &Schema, name: &str, ddl: bool) -> io::Result<Option<String>> {
        if self.selected.is_empty() {
            return Ok(None);
        }
        let mut writer = SqlWriter::with_ddl(Vec::new(), schema, name, ddl)?;
        for row in self.selected.values() {
            writer.row(row)?;
        }
        Ok(Some(
            String::from_utf8(writer.finish()?).map_err(io::Error::other)?,
        ))
    }
    fn copy_csv(&self, schema: &Schema) -> Option<String> {
        if self.selected.is_empty() {
            return None;
        }
        fn csv(v: &str) -> String {
            if v.contains([';', '"', '\r', '\n']) {
                format!("\"{}\"", v.replace('"', "\"\""))
            } else {
                v.to_owned()
            }
        }
        let mut text = schema
            .fields
            .iter()
            .map(|f| csv(&f.name))
            .collect::<Vec<_>>()
            .join(";");
        text.push('\n');
        for row in self.selected.values() {
            text.push_str(&row.iter().map(|v| csv(v)).collect::<Vec<_>>().join(";"));
            text.push('\n');
        }
        Some(text)
    }
}
enum Matcher {
    Literal(String),
    Regex(regex::Regex),
}
impl Matcher {
    fn new(query: &str, regex: bool) -> Self {
        if regex
            && let Ok(pattern) = regex::RegexBuilder::new(query)
                .case_insensitive(true)
                .size_limit(1024 * 1024)
                .dfa_size_limit(1024 * 1024)
                .build()
        {
            return Self::Regex(pattern);
        }
        Self::Literal(query.to_lowercase())
    }
    fn matches(&self, value: &str) -> bool {
        match self {
            Self::Literal(needle) => value.to_lowercase().contains(needle),
            Self::Regex(pattern) => pattern.is_match(value),
        }
    }
}
struct RowFilter {
    columns: BTreeMap<usize, Matcher>,
    general: Option<Matcher>,
}
impl RowFilter {
    fn new(schema: &Schema, query: &str, regex: bool) -> Self {
        let mut columns = BTreeMap::new();
        let mut general = Vec::new();
        let mut token = String::new();
        let mut quoted = false;
        let mut parts = Vec::new();
        for c in query.chars() {
            match c {
                '"' => quoted = !quoted,
                c if c.is_whitespace() && !quoted => {
                    if !token.is_empty() {
                        parts.push(std::mem::take(&mut token));
                    }
                }
                _ => token.push(c),
            }
        }
        if !token.is_empty() {
            parts.push(token);
        }
        for part in parts {
            if let Some((name, value)) = part.split_once(':')
                && !value.is_empty()
                && let Some(index) = schema
                    .fields
                    .iter()
                    .position(|field| field.name.eq_ignore_ascii_case(name))
            {
                columns.insert(index, Matcher::new(value, regex));
            } else {
                general.push(part);
            }
        }
        let general = (!general.is_empty()).then(|| Matcher::new(&general.join(" "), regex));
        Self { columns, general }
    }
    fn matches(&self, row: &[String]) -> bool {
        self.columns
            .iter()
            .all(|(&index, matcher)| row.get(index).is_some_and(|cell| matcher.matches(cell)))
            && self
                .general
                .as_ref()
                .is_none_or(|matcher| row.iter().any(|cell| matcher.matches(cell)))
    }
    fn empty(&self) -> bool {
        self.columns.is_empty() && self.general.is_none()
    }
}

fn check_cancel(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Data page cancelled",
        ))
    } else {
        Ok(())
    }
}
pub(super) fn dbc_page(
    table: &Dbc,
    schema: &Schema,
    page: usize,
    query: &str,
    regex: bool,
    cancel: &AtomicBool,
) -> io::Result<TablePage> {
    let start = page
        .checked_mul(ROWS)
        .ok_or_else(|| io::Error::other("Data page overflow"))?;
    let mut result = TablePage::new(page, query, regex);
    let filter = RowFilter::new(schema, query, regex);
    let offset = if filter.empty() { start } else { 0 };
    let mut matched = offset;
    for index in offset..table.record_count {
        check_cancel(cancel)?;
        let row = schema.dbc_row(table, index)?;
        if !filter.matches(&row) {
            continue;
        }
        if matched >= start {
            if result.rows.len() == ROWS {
                result.more = true;
                break;
            }
            result.row_ids.push(index);
            result.rows.push(row);
        }
        matched += 1;
    }
    Ok(result)
}
pub(super) fn wdc_page(
    table: &Wdc,
    schema: &Schema,
    page: usize,
    query: &str,
    regex: bool,
    cancel: &AtomicBool,
) -> io::Result<TablePage> {
    let start = page
        .checked_mul(ROWS)
        .ok_or_else(|| io::Error::other("Data page overflow"))?;
    let mut result = TablePage::new(page, query, regex);
    let filter = RowFilter::new(schema, query, regex);
    let mut matched = 0;
    let visited = table.visit_typed(schema, |id, row| {
        check_cancel(cancel)?;
        if !filter.matches(&row) {
            return Ok(());
        }
        if matched >= start {
            if result.rows.len() == ROWS {
                result.more = true;
                return Err(io::Error::other("Data page complete"));
            }
            result.row_ids.push(id as usize);
            result.rows.push(row);
        }
        matched += 1;
        Ok(())
    });
    if !result.more {
        visited?;
    }
    check_cancel(cancel)?;
    Ok(result)
}
fn read_page(
    bytes: &[u8],
    schema: &Schema,
    page: usize,
    query: &str,
    regex: bool,
    cancel: &AtomicBool,
) -> io::Result<TablePage> {
    if bytes.starts_with(b"WDBC") {
        dbc_page(&Dbc::parse(bytes)?, schema, page, query, regex, cancel)
    } else {
        wdc_page(&Wdc::parse(bytes)?, schema, page, query, regex, cancel)
    }
}
fn sql_table_name(asset: &crate::assets::Asset) -> String {
    asset
        .display_name
        .as_deref()
        .and_then(|path| path.rsplit(['/', '\\']).next())
        .and_then(|file| file.rsplit_once('.').map(|(stem, _)| stem))
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("file_{}", asset.id))
}
fn write_table_sql(
    bytes: &[u8],
    schema: &Schema,
    name: &str,
    out: impl Write,
    cancel: &AtomicBool,
    ddl: bool,
) -> io::Result<()> {
    let mut writer = SqlWriter::with_ddl(out, schema, name, ddl)?;
    if bytes.starts_with(b"WDBC") {
        let table = Dbc::parse(bytes)?;
        for index in 0..table.record_count {
            check_cancel(cancel)?;
            writer.row(&schema.dbc_row(&table, index)?)?;
        }
    } else {
        Wdc::parse(bytes)?.visit_typed(schema, |_, row| {
            check_cancel(cancel)?;
            writer.row(&row)
        })?;
    }
    let mut out = writer.finish()?;
    out.flush()
}
impl SourceView {
    pub(super) fn change_data_page(&mut self, page: usize, cx: &mut Context<Self>) {
        let Some(query) = self
            .inspected
            .as_ref()
            .and_then(|asset| asset.data.as_ref())
            .and_then(|data| data.table.as_ref())
            .map(|page| page.query.clone())
        else {
            return;
        };
        self.load_data_page(page, query, cx);
    }
    pub(super) fn toggle_data_regex(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.prefs.remember_data_regex(!self.prefs.data_regex);
        self.apply_data_filter(cx);
        cx.notify();
    }
    pub(super) fn apply_data_filter(&mut self, cx: &mut Context<Self>) {
        self.load_data_page(0, self.data_query.trim().to_owned(), cx);
    }
    fn load_data_page(&mut self, page: usize, query: String, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(asset) = self.inspected.as_ref() else {
            return;
        };
        let Some(schema) = asset.schema.clone() else {
            return;
        };
        let Some(current) = asset.data.as_ref().and_then(|data| data.table.as_ref()) else {
            return;
        };
        let regex = self.prefs.data_regex;
        if query == current.query
            && regex == current.regex
            && (page == current.page || (page > current.page && !current.more))
        {
            return;
        }
        let id = asset.id;
        let bytes = asset.bytes.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(cancel.clone());
        self.loading = true;
        self.error = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    read_page(&bytes, &schema, page, &query, regex, &cancel)
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok(mut page) => {
                        if let Some(asset) = view.inspected.as_mut().filter(|a| a.id == id)
                            && let Some(data) = asset.data.as_mut()
                        {
                            if let Some(old) = data.table.as_mut() {
                                page.inherit_selection(old);
                            }
                            data.table = Some(page);
                        }
                    }
                    Err(error) => view.error = Some(error.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }
    pub(super) fn toggle_data_row(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.loading
            && let Some(page) = self
                .inspected
                .as_mut()
                .and_then(|asset| asset.data.as_mut())
                .and_then(|data| data.table.as_mut())
        {
            if let Err(error) = page.toggle(index) {
                self.error = Some(error.to_string());
            }
            cx.notify();
        }
    }
    pub(super) fn clear_data_selection(&mut self, cx: &mut Context<Self>) {
        if !self.loading
            && let Some(page) = self
                .inspected
                .as_mut()
                .and_then(|a| a.data.as_mut())
                .and_then(|d| d.table.as_mut())
        {
            page.clear_selection();
            cx.notify();
        }
    }
    fn copy_data_sql(&mut self, cx: &mut Context<Self>) {
        if let Some(asset) = self.inspected.as_ref()
            && let Some(schema) = asset.schema.as_ref()
            && let Some(page) = asset.data.as_ref().and_then(|data| data.table.as_ref())
        {
            match page.copy_sql(schema, &sql_table_name(asset), false) {
                Ok(Some(sql)) => cx.write_to_clipboard(gpui::ClipboardItem::new_string(sql)),
                Ok(None) => {}
                Err(error) => {
                    self.error = Some(error.to_string());
                    cx.notify();
                }
            }
        }
    }
    fn copy_data_rows(&self, cx: &mut Context<Self>) {
        if let Some(asset) = self.inspected.as_ref()
            && let Some(schema) = asset.schema.as_ref()
            && let Some(page) = asset.data.as_ref().and_then(|data| data.table.as_ref())
            && let Some(csv) = page.copy_csv(schema)
        {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(csv));
        }
    }
    fn data_filter_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        let add = match event.keystroke.key.as_str() {
            "enter" => {
                self.apply_data_filter(cx);
                return;
            }
            "escape" => {
                window.focus(&self.focus, cx);
                return;
            }
            "backspace" => {
                self.data_query.pop();
                None
            }
            "v" if event.keystroke.modifiers.control => {
                cx.read_from_clipboard().and_then(|item| item.text())
            }
            _ if event.keystroke.modifiers.control => None,
            _ => event.keystroke.key_char.clone(),
        };
        if let Some(text) = add {
            let remaining = 256usize.saturating_sub(self.data_query.chars().count());
            self.data_query
                .extend(text.chars().filter(|c| !c.is_control()).take(remaining));
        }
        cx.notify();
    }
    pub(super) fn export_selected_rows(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        self.export_rows(false, path, cx);
    }
    pub(super) fn export_rows(&mut self, sql: bool, path: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(asset) = self.inspected.as_ref() else {
            return;
        };
        let Some(schema) = asset.schema.as_ref() else {
            return;
        };
        let Some(page) = asset.data.as_ref().and_then(|data| data.table.as_ref()) else {
            return;
        };
        let result = if sql {
            page.copy_sql(schema, &sql_table_name(asset), self.data_sql_ddl)
        } else {
            Ok(page.copy_csv(schema))
        };
        let content = match result {
            Ok(Some(content)) => content,
            Ok(None) => return,
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let filename =
            crate::assets::ExportFormat::Csv.filename(asset.id, asset.display_name.as_deref());
        let extension = if sql { "sql" } else { "csv" };
        let suggested = format!(
            "{}-selected.{extension}",
            filename.strip_suffix(".csv").unwrap_or(&filename)
        );
        self.save_data_output(
            suggested,
            path,
            move |file, _| file.write_all(content.as_bytes()),
            cx,
        );
    }
    pub(super) fn export_all_sql(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(asset) = self.inspected.as_ref() else {
            return;
        };
        let Some(schema) = asset.schema.clone() else {
            return;
        };
        let bytes = asset.bytes.clone();
        let name = sql_table_name(asset);
        let filename =
            crate::assets::ExportFormat::Csv.filename(asset.id, asset.display_name.as_deref());
        let suggested = format!("{}.sql", filename.strip_suffix(".csv").unwrap_or(&filename));
        let ddl = self.data_sql_ddl;
        self.save_data_output(
            suggested,
            path,
            move |file, cancel| {
                write_table_sql(
                    &bytes,
                    &schema,
                    &name,
                    std::io::BufWriter::new(file),
                    cancel,
                    ddl,
                )
            },
            cx,
        );
    }
    fn save_data_output<F>(
        &mut self,
        suggested: String,
        path: Option<PathBuf>,
        write: F,
        cx: &mut Context<Self>,
    ) where
        F: FnOnce(&mut std::fs::File, &AtomicBool) -> io::Result<()> + Send + 'static,
    {
        let receiver = path.is_none().then(|| {
            let directory = self.prefs.export_directory();
            cx.prompt_for_new_path(&directory, Some(&suggested))
        });
        let overwrite = self.overwrite;
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(cancel.clone());
        self.loading = true;
        self.error = None;
        self.export_status = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let picked = match receiver {
                Some(receiver) => match receiver.await {
                    Ok(Ok(path)) => Ok(path),
                    Ok(Err(error)) => Err(error.to_string()),
                    Err(error) => Err(error.to_string()),
                },
                None => Ok(path),
            };
            let result = match picked {
                Ok(Some(path)) => {
                    cx.background_spawn(async move {
                        crate::assets::write_atomic(&path, overwrite, &cancel, |file| {
                            write(file, &cancel)
                        })
                        .map(|()| Some(path))
                        .map_err(|e| e.to_string())
                    })
                    .await
                }
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            };
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok(Some(path)) => {
                        view.export_status =
                            Some(crate::i18n::Notice::new("Exported {0}", &[&path.display()]))
                    }
                    Ok(None) => {}
                    Err(error) => view.error = Some(error),
                }
                cx.notify();
            })
            .ok();
        }));
    }
    pub(super) fn data_grid(
        &self,
        schema: &Schema,
        page: &TablePage,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let previous = page.page.saturating_sub(1);
        let next = page.page.saturating_add(1);
        let cell = |value: String| {
            div()
                .w(px(144.))
                .flex_shrink_0()
                .px_2()
                .py_1()
                .border_r_1()
                .border_color(rgb(0x6c757d))
                .truncate()
                .child(value)
        };
        let btn = |id: &'static str, label: &'static str, enabled: bool| {
            div()
                .id(id)
                .role(Role::Button)
                .px_2()
                .py_1()
                .rounded_md()
                .bg(rgb(if enabled { 0x22b549 } else { 0x3c4147 }))
                .cursor_pointer()
                .child(self.t(label))
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .id("data-grid-scroll")
                    .overflow_x_scroll()
                    .flex()
                    .flex_col()
                    .bg(rgb(0x2c3136))
                    .child(
                        div()
                            .flex()
                            .bg(rgb(0x3c4147))
                            .border_b_1()
                            .border_color(rgb(0x6c757d))
                            .child(div().w(px(56.)).flex_shrink_0().px_2().py_1().child("#"))
                            .children(schema.fields.iter().map(|f| cell(f.name.clone()))),
                    )
                    .children(page.rows.iter().enumerate().map(|(index, row)| {
                        let selected = page.is_selected(index);
                        div()
                            .id(("data-grid-row", index))
                            .role(Role::Button)
                            .flex()
                            .cursor_pointer()
                            .bg(rgb(if selected {
                                0x22b549
                            } else if index % 2 == 0 {
                                0x343a40
                            } else {
                                0x2c3136
                            }))
                            .on_click(
                                cx.listener(move |view, _, _, cx| view.toggle_data_row(index, cx)),
                            )
                            .child(
                                div()
                                    .w(px(56.))
                                    .flex_shrink_0()
                                    .px_2()
                                    .py_1()
                                    .text_sm()
                                    .child((page.page * ROWS + index + 1).to_string()),
                            )
                            .children(row.iter().map(|v| cell(v.clone())))
                    })),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .id("data-row-search")
                            .role(Role::TextInput)
                            .aria_label(self.t("Filter data rows"))
                            .track_focus(&self.data_focus)
                            .flex_1()
                            .min_w_0()
                            .px_2()
                            .py_1()
                            .border_1()
                            .border_color(rgb(0x6c757d))
                            .rounded_md()
                            .child(if self.data_query.is_empty() {
                                self.t("Filter data rows (Column:value)").to_owned()
                            } else {
                                self.data_query.clone()
                            })
                            .on_click(
                                cx.listener(|view, _, window, cx| {
                                    window.focus(&view.data_focus, cx)
                                }),
                            )
                            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                                view.data_filter_key(event, window, cx)
                            })),
                    )
                    .child(
                        btn(
                            "data-regex",
                            if self.prefs.data_regex {
                                "☑ Regex"
                            } else {
                                "☐ Regex"
                            },
                            self.prefs.data_regex,
                        )
                        .on_click(cx.listener(|view, _, _, cx| view.toggle_data_regex(cx))),
                    )
                    .child(
                        btn("data-filter", "Search", true)
                            .on_click(cx.listener(|view, _, _, cx| view.apply_data_filter(cx))),
                    )
                    .child(btn("data-clear", "Clear", true).on_click(cx.listener(
                        |view, _, _, cx| {
                            if !view.loading {
                                view.data_query.clear();
                                view.apply_data_filter(cx);
                            }
                        },
                    ))),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .items_center()
                    .child(btn("data-prev", "Previous", page.page > 0).on_click(
                        cx.listener(move |view, _, _, cx| view.change_data_page(previous, cx)),
                    ))
                    .child(self.fmt("Page {0} · {1} rows", &[&(page.page + 1), &page.rows.len()]))
                    .child(self.fmt("Selected records {0}", &[&page.selected_count()]))
                    .child(
                        btn(
                            "data-clear-selection",
                            "Clear selection",
                            !page.selected.is_empty(),
                        )
                        .on_click(cx.listener(|view, _, _, cx| view.clear_data_selection(cx))),
                    )
                    .child(btn("data-next", "Next", page.more).on_click(
                        cx.listener(move |view, _, _, cx| view.change_data_page(next, cx)),
                    ))
                    .child(
                        btn("data-copy", "Copy selected rows", !page.selected.is_empty())
                            .on_click(cx.listener(|view, _, _, cx| view.copy_data_rows(cx))),
                    )
                    .child(
                        btn(
                            "data-copy-sql",
                            "Copy selected SQL",
                            !page.selected.is_empty(),
                        )
                        .on_click(cx.listener(|view, _, _, cx| view.copy_data_sql(cx))),
                    )
                    .child(
                        btn(
                            "data-export-sql",
                            "Export selected SQL",
                            !page.selected.is_empty(),
                        )
                        .on_click(cx.listener(|view, _, _, cx| view.export_rows(true, None, cx))),
                    )
                    .child(
                        btn(
                            "data-include-ddl",
                            if self.data_sql_ddl {
                                "☑ Include DROP/CREATE TABLE"
                            } else {
                                "☐ Include DROP/CREATE TABLE"
                            },
                            self.data_sql_ddl,
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            if !view.loading {
                                view.data_sql_ddl = !view.data_sql_ddl;
                                cx.notify();
                            }
                        })),
                    )
                    .when(self.data_sql_ddl, |p| {
                        p.child(
                            div()
                                .text_sm()
                                .text_color(rgb(0xffbd69))
                                .child(self.t("Running this SQL replaces the existing table.")),
                        )
                    })
                    .child(
                        btn("data-export-all-sql", "Export all SQL", true)
                            .on_click(cx.listener(|view, _, _, cx| view.export_all_sql(None, cx))),
                    )
                    .child(
                        btn(
                            "data-export-selected",
                            "Export selected CSV",
                            !page.selected.is_empty(),
                        )
                        .on_click(
                            cx.listener(|view, _, _, cx| view.export_selected_rows(None, cx)),
                        ),
                    ),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn column_filter_and_regex_are_bounded_and_literal_fallback_works() {
        let schema = Schema::select(
            "COLUMNS\nint ID\nstring Name\n\nBUILD 1.2.3.4\n$id$ID<u32>\nName\n",
            Some("1.2.3.4"),
            None,
        )
        .unwrap();
        let row = vec!["42".into(), "Test Chair".into()];
        assert!(RowFilter::new(&schema, "id:42 Name:\"Test Chair\"", false).matches(&row));
        assert!(RowFilter::new(&schema, "NAME:chair 42", false).matches(&row));
        assert!(!RowFilter::new(&schema, "id:chair", false).matches(&row));
        assert!(RowFilter::new(&schema, "Name:^test.*chair$ ID:^42$", true).matches(&row));
        assert!(!RowFilter::new(&schema, "Name:^Test$", true).matches(&row));
        assert!(RowFilter::new(&schema, "Name:[", true).matches(&["42".into(), "a[b".into()]));
        assert!(
            RowFilter::new(&schema, "unknown:value", false)
                .matches(&["1".into(), "unknown:value".into()])
        );
    }
    #[test]
    fn paged_dbc_and_selected_csv() {
        let mut bytes = b"WDBC".to_vec();
        for n in [65u32, 1, 4, 1] {
            bytes.extend(n.to_le_bytes());
        }
        for n in 0..65u32 {
            bytes.extend(n.to_le_bytes());
        }
        bytes.push(0);
        let schema = Schema::select(
            "COLUMNS\nint ID\n\nBUILD 1.2.3.4\n$id$ID<u32>\n",
            Some("1.2.3.4"),
            None,
        )
        .unwrap();
        let token = AtomicBool::new(false);
        let mut page = read_page(&bytes, &schema, 1, "", false, &token).unwrap();
        assert_eq!(page.rows.len(), 32);
        assert!(page.more);
        assert_eq!(page.rows[0], ["32"]);
        page.toggle(0).unwrap();
        page.toggle(31).unwrap();
        assert_eq!(page.copy_csv(&schema).unwrap(), "ID\n32\n63\n");
        assert_eq!(
            page.copy_sql(&schema, "Test", false).unwrap().unwrap(),
            "INSERT INTO `Test` (`ID`) VALUES\n(32),\n(63);\n"
        );
        let mut all = Vec::new();
        write_table_sql(&bytes, &schema, "Test", &mut all, &token, false).unwrap();
        assert!(String::from_utf8(all).unwrap().contains("(64);"));
        let mut last = read_page(&bytes, &schema, 2, "", false, &token).unwrap();
        assert_eq!(last.rows, [vec!["64".to_string()]]);
        assert!(!last.more);
        last.inherit_selection(&mut page);
        last.toggle(0).unwrap();
        assert_eq!(last.copy_csv(&schema).unwrap(), "ID\n32\n63\n64\n");
        let mut filtered = read_page(&bytes, &schema, 0, "64", false, &token).unwrap();
        filtered.inherit_selection(&mut last);
        assert!(filtered.is_selected(0));
        filtered.toggle(0).unwrap();
        assert_eq!(filtered.selected_count(), 2);
        assert_eq!(filtered.copy_csv(&schema).unwrap(), "ID\n32\n63\n");
        filtered.clear_selection();
        assert!(filtered.copy_csv(&schema).is_none());
        let matching = read_page(&bytes, &schema, 0, "64", false, &token).unwrap();
        assert_eq!(matching.rows, [vec!["64".to_string()]]);
        assert!(!matching.more);
        assert!(
            read_page(&bytes, &schema, 0, "no match", false, &token)
                .unwrap()
                .rows
                .is_empty()
        );
        token.store(true, Ordering::Relaxed);
        assert!(read_page(&bytes, &schema, 1, "", false, &token).is_err());
    }
}
