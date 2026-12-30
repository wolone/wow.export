//! Load the original DB2 minimap blocks and export a native PNG + JSON sidecar.
use crate::{
    SourceView,
    assets::write_atomic,
    catalog_ui::{TableContext, read_table},
};
use gpui::{Context, IntoElement, RenderImage, Role, div, prelude::*, rgb};
use image::{Frame, RgbaImage};
use std::{
    io,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use wow_export_core::{
    blp::write_png,
    model::minimap::{Layout, Root},
};

pub struct Preview {
    pub layout: Layout,
    pub source: RgbaImage,
    pub image: Arc<RenderImage>,
    pub loaded: usize,
}
pub fn load(bytes: &[u8], context: &TableContext) -> io::Result<Option<Arc<Preview>>> {
    let Some(root) = Root::parse(bytes)? else {
        return Ok(None);
    };
    let rows = read_table(
        context,
        "WMOMinimapTexture",
        &["WMOID", "GroupNum", "BlockX", "BlockY", "FileDataID"],
    )?;
    let Some(layout) = root.layout(&rows)? else {
        return Ok(None);
    };
    let (source, loaded) =
        layout.compose(|id| context.build.read_file(id, context.locale, context.cancel))?;
    if loaded == 0 {
        return Ok(None);
    }
    let mut preview = if source.width().max(source.height()) > 1024 {
        image::imageops::thumbnail(&source, 1024, 1024)
    } else {
        source.clone()
    };
    for pixel in preview.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Ok(Some(Arc::new(Preview {
        layout,
        source,
        image: Arc::new(RenderImage::new([Frame::new(preview)])),
        loaded,
    })))
}
impl SourceView {
    pub(super) fn export_wmo_minimap(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(asset) = self.inspected.as_ref() else {
            return;
        };
        let Some(preview) = asset.wmo_minimap.clone() else {
            return;
        };
        let global = asset
            .map
            .as_ref()
            .and_then(|(map, _)| map.global_wmo.as_ref());
        let map_entry = self
            .map_entries
            .as_ref()
            .and_then(|entries| entries.get(&asset.id))
            .filter(|_| global.is_some());
        let layout = &preview.layout;
        let meta = serde_json::json!({
            "map_id":map_entry.and_then(|m|m.map_id),"map_name":map_entry.map(|m|m.label.as_str()),
            "wmo_id":layout.id,"ppu":2,"image":{"width":layout.width,"height":layout.height},
            "corners":{"top_left":{"world_x":-layout.min[0]/2.,"world_y":-layout.max[1]/2.},"bottom_right":{"world_x":-layout.max[0]/2.,"world_y":-layout.min[1]/2.}},
            "model_z":{"min":layout.min[2],"max":layout.max[2]},
            "modf":global.map(|p|serde_json::json!({"position":p.position,"rotation":p.rotation,"scale":p.scale})),
        });
        let suggested = format!(
            "file_{}_wmo_minimap.png",
            asset.global_wmo_id.unwrap_or(asset.id)
        );
        let overwrite = self.overwrite;
        let receiver = path.is_none().then(|| {
            let dir = std::env::var_os("USERPROFILE")
                .map(PathBuf::from)
                .map(|p| p.join("Documents"))
                .filter(|p| p.is_dir())
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
            cx.prompt_for_new_path(&dir, Some(&suggested))
        });
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        self.loading = true;
        self.error = None;
        self.export_status = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let picked = match receiver {
                Some(r) => match r.await {
                    Ok(Ok(p)) => Ok(p),
                    Ok(Err(e)) => Err(e.to_string()),
                    Err(e) => Err(e.to_string()),
                },
                None => Ok(path),
            };
            let result = match picked {
                Ok(Some(path)) => {
                    cx.background_spawn(async move {
                        let sidecar = path.with_extension("json");
                        if !path
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
                        {
                            return Err("Choose a PNG output path".to_owned());
                        }
                        if !overwrite && (path.exists() || sidecar.exists()) {
                            return Err("WMO minimap output already exists".to_owned());
                        }
                        write_atomic(&path, overwrite, &token, |f| {
                            write_png(&preview.source, f).map_err(io::Error::other)
                        })
                        .map_err(|e| e.to_string())?;
                        if token.load(Ordering::Relaxed) {
                            return Err("export cancelled".to_owned());
                        }
                        write_atomic(&sidecar, overwrite, &token, |f| {
                            serde_json::to_writer_pretty(f, &meta).map_err(io::Error::other)
                        })
                        .map_err(|e| e.to_string())?;
                        Ok(Some(path))
                    })
                    .await
                }
                Ok(None) => Ok(None),
                Err(e) => Err(e),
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
                    Err(e) => view.error = Some(e),
                }
                cx.notify();
            })
            .ok();
        }));
    }
    pub(super) fn wmo_minimap_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("wmo-minimap-export")
            .role(Role::Button)
            .cursor_pointer()
            .bg(rgb(0x22b549))
            .px_2()
            .py_1()
            .child(self.t("Export WMO Minimap"))
            .on_click(cx.listener(|v, _, _, cx| v.export_wmo_minimap(None, cx)))
    }
}
