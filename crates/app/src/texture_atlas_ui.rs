//! On-demand original atlas overlay and full-resolution crop export.
use crate::{
    SourceView,
    assets::{self, ExportFormat},
    catalog_ui::{TableContext, read_table},
};
use gpui::{
    AppContext, Context, IntoElement, PathPromptOptions, Render, Window, div, prelude::*, rgb,
};
use std::{
    io,
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};
use wow_export_core::{
    blp::{Blp, write_png, write_webp},
    texture_atlas::{Atlas, Region, load_atlas},
};

pub(super) struct AtlasTooltip(pub String);
impl Render for AtlasTooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().bg(rgb(0x2c3136)).px_2().py_1().child(self.0.clone())
    }
}

fn region_filename(region: &Region, webp: bool) -> String {
    let name: String = region
        .name
        .chars()
        .take(80)
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!(
        "{}_{}.{}",
        region.id,
        name,
        if webp { "webp" } else { "png" }
    )
}

fn export_regions(
    dir: &Path,
    bytes: &[u8],
    atlas: &Atlas,
    webp: bool,
    overwrite: bool,
    cancel: &AtomicBool,
) -> io::Result<usize> {
    let image = Blp::parse(bytes)?.decode(0, 15)?;
    if image.dimensions() != (atlas.width, atlas.height) {
        return Err(io::Error::other(
            "Texture atlas dimensions do not match image",
        ));
    }
    for region in &atlas.regions {
        let path = dir.join(region_filename(region, webp));
        assets::write_atomic(&path, overwrite, cancel, |file| {
            let crop = image::imageops::crop_imm(
                &image,
                region.left,
                region.top,
                region.width,
                region.height,
            )
            .to_image();
            if webp {
                write_webp(&crop, file)
            } else {
                write_png(&crop, file)
            }
            .map_err(io::Error::other)
        })?;
    }
    Ok(atlas.regions.len())
}

impl SourceView {
    pub(super) fn toggle_atlas(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(asset) = self.inspected.as_mut() else {
            return;
        };
        if asset.atlas.take().is_some() {
            cx.notify();
            return;
        }
        let id = asset.id;
        let Ok(blp) = Blp::parse(&asset.bytes) else {
            return;
        };
        let dimensions = (blp.width, blp.height);
        let (Some(build), Some(list)) = (self.active_build.clone(), self.listfile.clone()) else {
            self.error = Some("Load a CASC listfile before viewing atlas regions".into());
            cx.notify();
            return;
        };
        let dir = self.schema_directory();
        let cache = self.prefs.schema_cache();
        let version = if self.builds.len() == 1 {
            Some(self.builds[0].version.clone())
        } else {
            None
        };
        let locale = self.locale;
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        self.loading = true;
        self.error = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let context = TableContext {
                        build: &build,
                        list: &list,
                        dir: dir.as_deref(),
                        cache: cache.as_deref(),
                        version: version.as_deref(),
                        locale,
                        cancel: &token,
                    };
                    load_atlas(id, dimensions, |table, fields| {
                        read_table(&context, table, fields)
                    })
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok(atlas) => {
                        if let Some(asset) = view.inspected.as_mut().filter(|a| a.id == id) {
                            asset.atlas = Some(Arc::new(atlas));
                        }
                    }
                    Err(error) => view.error = Some(error.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    pub(super) fn export_atlas_regions(&mut self, dir: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(asset) = self.inspected.as_ref() else {
            return;
        };
        let Some(atlas) = asset.atlas.clone() else {
            return;
        };
        let bytes = asset.bytes.clone();
        let webp = self.texture_export_format == ExportFormat::Webp;
        let overwrite = self.overwrite;
        let dir = dir.or_else(|| self.prefs.configured_export_directory());
        let receiver = dir.is_none().then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some(self.t("Select atlas export directory").into()),
            })
        });
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        self.loading = true;
        self.error = None;
        self.export_status = None;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            let picked = match receiver {
                Some(receiver) => match receiver.await {
                    Ok(Ok(paths)) => Ok(paths.and_then(|p| p.into_iter().next())),
                    Ok(Err(error)) => Err(error.to_string()),
                    Err(error) => Err(error.to_string()),
                },
                None => Ok(dir),
            };
            let result = match picked {
                Ok(Some(dir)) => {
                    cx.background_spawn(async move {
                        export_regions(&dir, &bytes, &atlas, webp, overwrite, &token)
                            .map(Some)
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
                    Ok(Some(count)) => {
                        view.export_status = Some(crate::i18n::Notice::new(
                            "Exported {0} atlas regions",
                            &[&count],
                        ))
                    }
                    Ok(None) => {}
                    Err(error) => view.error = Some(error),
                }
                cx.notify();
            })
            .ok();
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn atlas_names_cannot_escape_output_directory() {
        let region = Region {
            id: 7,
            name: "../CON:<\\>".into(),
            left: 0,
            top: 0,
            width: 1,
            height: 1,
        };
        assert_eq!(region_filename(&region, false), "7____CON____.png");
    }
}
