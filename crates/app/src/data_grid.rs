//! Bounded, real typed table rows for the original Data page.
use crate::SourceView;
use gpui::{AppContext, Context, IntoElement, Role, div, prelude::*, px, rgb};
use std::{
    collections::BTreeSet,
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use wow_export_core::{dbd::Schema, table_data::Dbc, wdc::Wdc};
const ROWS: usize = 32;

pub struct TablePage {
    pub page: usize,
    pub rows: Vec<Vec<String>>,
    pub more: bool,
    selected: BTreeSet<usize>,
}
impl TablePage {
    fn new(page: usize) -> Self {
        Self {
            page,
            rows: Vec::new(),
            more: false,
            selected: BTreeSet::new(),
        }
    }
    pub(super) fn toggle(&mut self, index: usize) {
        if index < self.rows.len() && !self.selected.remove(&index) {
            self.selected.insert(index);
        }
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
        for &index in &self.selected {
            text.push_str(
                &self.rows[index]
                    .iter()
                    .map(|v| csv(v))
                    .collect::<Vec<_>>()
                    .join(";"),
            );
            text.push('\n');
        }
        Some(text)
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
    cancel: &AtomicBool,
) -> io::Result<TablePage> {
    let start = page
        .checked_mul(ROWS)
        .ok_or_else(|| io::Error::other("Data page overflow"))?;
    let mut result = TablePage::new(page);
    for index in start..table.record_count.min(start.saturating_add(ROWS)) {
        check_cancel(cancel)?;
        result.rows.push(schema.dbc_row(table, index)?);
    }
    result.more = start.saturating_add(ROWS) < table.record_count;
    Ok(result)
}
pub(super) fn wdc_page(
    table: &Wdc,
    schema: &Schema,
    page: usize,
    cancel: &AtomicBool,
) -> io::Result<TablePage> {
    let start = page
        .checked_mul(ROWS)
        .ok_or_else(|| io::Error::other("Data page overflow"))?;
    let mut result = TablePage::new(page);
    let mut index = 0;
    let visited = table.visit_typed(schema, |_, row| {
        check_cancel(cancel)?;
        if index >= start {
            if result.rows.len() == ROWS {
                result.more = true;
                return Err(io::Error::other("Data page complete"));
            }
            result.rows.push(row);
        }
        index += 1;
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
    cancel: &AtomicBool,
) -> io::Result<TablePage> {
    if bytes.starts_with(b"WDBC") {
        dbc_page(&Dbc::parse(bytes)?, schema, page, cancel)
    } else {
        wdc_page(&Wdc::parse(bytes)?, schema, page, cancel)
    }
}
impl SourceView {
    pub(super) fn change_data_page(&mut self, page: usize, cx: &mut Context<Self>) {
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
        if page == current.page || (page > current.page && !current.more) {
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
                .background_spawn(async move { read_page(&bytes, &schema, page, &cancel) })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok(page) => {
                        if let Some(asset) = view.inspected.as_mut().filter(|a| a.id == id)
                            && let Some(data) = asset.data.as_mut()
                        {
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
            page.toggle(index);
            cx.notify();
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
                        let selected = page.selected.contains(&index);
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
                    .flex_wrap()
                    .gap_2()
                    .items_center()
                    .child(btn("data-prev", "Previous", page.page > 0).on_click(
                        cx.listener(move |view, _, _, cx| view.change_data_page(previous, cx)),
                    ))
                    .child(self.fmt("Page {0} · {1} rows", &[&(page.page + 1), &page.rows.len()]))
                    .child(btn("data-next", "Next", page.more).on_click(
                        cx.listener(move |view, _, _, cx| view.change_data_page(next, cx)),
                    ))
                    .child(
                        btn("data-copy", "Copy selected rows", !page.selected.is_empty())
                            .on_click(cx.listener(|view, _, _, cx| view.copy_data_rows(cx))),
                    ),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
        let mut page = read_page(&bytes, &schema, 1, &token).unwrap();
        assert_eq!(page.rows.len(), 32);
        assert!(page.more);
        assert_eq!(page.rows[0], ["32"]);
        page.toggle(0);
        page.toggle(31);
        assert_eq!(page.copy_csv(&schema).unwrap(), "ID\n32\n63\n");
        let last = read_page(&bytes, &schema, 2, &token).unwrap();
        assert_eq!(last.rows, [vec!["64".to_string()]]);
        assert!(!last.more);
        token.store(true, Ordering::Relaxed);
        assert!(read_page(&bytes, &schema, 1, &token).is_err());
    }
}
