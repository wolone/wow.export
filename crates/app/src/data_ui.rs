//! Shared typed preview for automatic and manually selected DBC/DB2 definitions.
use crate::{SourceView, assets::DataPreview};
use gpui::{AppContext, Context, PathPromptOptions};
use std::{
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};
use wow_export_core::{dbd::Schema, table_data::Dbc, wdc::Wdc};

pub(super) fn is_table(bytes: &[u8]) -> bool {
    bytes.starts_with(b"WDBC")
        || matches!(
            bytes.get(..4),
            Some(b"WDC2" | b"WDC3" | b"WDC4" | b"WDC5" | b"1SLC")
        )
}

fn typed_preview(
    bytes: &[u8],
    select: impl FnOnce(Option<u32>) -> io::Result<Schema>,
    cancel: &AtomicBool,
) -> io::Result<(Arc<Schema>, DataPreview)> {
    let (schema, preview, grid) = if bytes.starts_with(b"WDBC") {
        let schema = select(None)?;
        let table = Dbc::parse(bytes)?;
        let mut preview = format!(
            "Typed DBC: {} records | {}",
            table.record_count,
            schema
                .fields
                .iter()
                .take(8)
                .map(|f| f.name.as_str())
                .collect::<Vec<_>>()
                .join("; ")
        );
        for i in 0..table.record_count.min(6) {
            let row = schema.dbc_row(&table, i)?;
            preview.push_str(&format!("\n{i}: {:?}", &row[..row.len().min(8)]));
        }
        let grid = crate::data_grid::dbc_page(&table, &schema, 0, "", false, cancel)?;
        (schema, preview, grid)
    } else {
        let table = Wdc::parse(bytes)?;
        let schema = select(Some(table.layout_hash))?;
        let mut preview = format!(
            "Typed WDC{}: {} records, {} encrypted skipped | {}",
            table.version,
            table.record_count,
            table.skipped_encrypted,
            schema
                .fields
                .iter()
                .take(8)
                .map(|f| f.name.as_str())
                .collect::<Vec<_>>()
                .join("; ")
        );
        for (id, row) in table.typed_preview(&schema, 6)? {
            preview.push_str(&format!("\n{id}: {:?}", &row[..row.len().min(8)]));
        }
        let grid = crate::data_grid::wdc_page(&table, &schema, 0, "", false, cancel)?;
        (schema, preview, grid)
    };
    Ok((
        Arc::new(schema),
        DataPreview {
            content: preview,
            csv: true,
            text: false,
            table: Some(grid),
        },
    ))
}

pub(super) fn automatic_preview(
    asset: &mut crate::assets::Asset,
    build: Option<&str>,
    dir: Option<&Path>,
    cache: Option<&Path>,
    cancel: &AtomicBool,
) {
    if !is_table(&asset.bytes) {
        return;
    }
    match typed_preview(
        &asset.bytes,
        |layout| {
            crate::schema_source::load_for_asset(
                asset.id,
                asset.display_name.as_deref(),
                build,
                layout,
                dir,
                cache,
                cancel,
            )
        },
        cancel,
    ) {
        Ok((schema, data)) => {
            asset.schema = Some(schema);
            asset.data = Some(data);
        }
        Err(error) => asset.preview_error = Some(format!("Automatic DBD unavailable: {error}")),
    }
}

impl SourceView {
    pub(super) fn import_dbd(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(asset) = self.inspected.as_ref() else {
            return;
        };
        if !is_table(&asset.bytes) {
            return;
        }
        let bytes = asset.bytes.clone();
        let build = if self.builds.len() == 1 && self.builds[0].product != "legacy-mpq" {
            Some(self.builds[0].version.clone())
        } else {
            None
        };
        let receiver = path.is_none().then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(self.t("Select matching local DBD schema").into()),
            })
        });
        self.loading = true;
        self.error = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let picked = match receiver {
                Some(receiver) => match receiver.await {
                    Ok(Ok(Some(paths))) => Ok(paths.into_iter().next()),
                    Ok(Ok(None)) => Ok(None),
                    Ok(Err(e)) => Err(e.to_string()),
                    Err(e) => Err(e.to_string()),
                },
                None => Ok(path),
            };
            let result = match picked {
                Ok(Some(path)) => cx
                    .background_spawn(async move {
                        let mut text = String::new();
                        std::fs::File::open(path)?
                            .take(4 * 1024 * 1024 + 1)
                            .read_to_string(&mut text)?;
                        typed_preview(
                            &bytes,
                            |layout| Schema::select(&text, build.as_deref(), layout),
                            &AtomicBool::new(false),
                        )
                        .map(Some)
                    })
                    .await
                    .map_err(|e| e.to_string()),
                Ok(None) => Ok(None),
                Err(e) => Err(e),
            };
            this.update(cx, |view, cx| {
                view.loading = false;
                match result {
                    Ok(Some((schema, data))) => {
                        if let Some(asset) = view.inspected.as_mut() {
                            asset.schema = Some(schema);
                            asset.data = Some(data);
                            asset.preview_error = None;
                        }
                    }
                    Ok(None) => {}
                    Err(e) => view.error = Some(e),
                }
                cx.notify();
            })
            .ok();
        }));
    }
}
