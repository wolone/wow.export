//! WMO doodad-set selection, loading and preview.
use crate::{ModelPreview, SourceView};
use gpui::{Context, IntoElement, Role, div, prelude::*, rgb};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::{Arc, atomic::AtomicBool},
};
use wow_export_core::model::{
    M2, Mesh,
    doodads::{Doodads, Reference},
};

use crate::{
    assets::write_atomic,
    model_export::{
        ModelExportOptions, ModelFormat, export_model, export_optional_collision, export_wmo_groups,
    },
    model_preview::selected_mesh,
    sources::ActiveBuild,
};
use gpui::PathPromptOptions;
use std::path::{Path, PathBuf};
use wow_export_storage::listfile::Listfile;

fn resolve_reference(
    reference: &Reference,
    build: &ActiveBuild,
    list: Option<&Listfile>,
) -> Option<u32> {
    match reference {
        Reference::File(id) => Some(*id),
        Reference::Name(name) => build.resolve_name(name, list),
    }
}
pub(super) fn load_doodad(
    file: u32,
    reference: &Reference,
    build: &ActiveBuild,
    list: Option<&Listfile>,
    locale: u32,
    token: &AtomicBool,
) -> io::Result<Mesh> {
    let read = |id| build.read_file(id, locale, token);
    let bytes = read(file)?;
    if bytes.starts_with(b"MD21") {
        let model = M2::parse(&bytes)?;
        model.mesh(&read(model.skin_ids[0])?)
    } else if bytes.starts_with(b"MD20") {
        let name = match reference {
            Reference::Name(name) => Some(name.as_str()),
            _ => list.and_then(|l| l.name(file)),
        }
        .ok_or_else(|| io::Error::other("legacy doodad name unavailable"))?;
        wow_export_core::model::legacy_mesh(
            &bytes,
            name,
            |name| build.resolve_name(name, list),
            read,
        )
        .map(|(mesh, _)| mesh)
    } else if bytes.starts_with(b"M3DT") || bytes.starts_with(b"MES3") {
        wow_export_core::model::m3_mesh(&bytes)
    } else {
        Err(io::Error::other("unsupported WMO child model"))
    }
}

pub struct WmoPreview {
    pub data: Arc<Doodads>,
    pub base: Arc<Mesh>,
    pub selected: BTreeSet<usize>,
    page: usize,
}
impl WmoPreview {
    pub fn new(bytes: &[u8], model: &ModelPreview) -> io::Result<Option<Self>> {
        Ok(Doodads::parse(bytes)?.map(|data| Self {
            data: Arc::new(data),
            base: model.mesh.clone(),
            selected: BTreeSet::new(),
            page: 0,
        }))
    }
}
impl SourceView {
    pub(super) fn toggle_wmo_doodad_set(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(asset) = self.inspected.as_ref() else {
            return;
        };
        let (Some(wmo), Some(model), Some(build)) =
            (&asset.wmo_doodads, &asset.model, self.active_build.clone())
        else {
            return;
        };
        if index >= wmo.data.sets.len() {
            return;
        }
        let mut selected = wmo.selected.clone();
        if !selected.remove(&index) {
            selected.insert(index);
        }
        let data = wmo.data.clone();
        let base = wmo.base.clone();
        let hidden = Arc::new(
            model
                .hidden
                .iter()
                .copied()
                .filter(|&i| i < base.primitives.len())
                .collect(),
        );
        let (yaw, zoom, options) = (model.yaw, model.zoom, model.options);
        let id = asset.id;
        let list = self.listfile.clone();
        let locale = self.locale;
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        self.loading = true;
        self.error = None;
        cx.notify();
        self.task=Some(cx.spawn(async move |this,cx|{
            let result=cx.background_spawn(async move {
                let read=|id|build.read_file(id,locale,&token);
                let mut combined=(*base).clone();
                let mut grouped=BTreeMap::<u32,Vec<usize>>::new();
                let mut skipped=0;
                let mut instances=BTreeSet::new();
                for &set in &selected { instances.extend(data.sets[set].instances.clone()); }
                for (rank,index) in instances.into_iter().enumerate() {
                    if rank>=4096 {skipped+=1;continue;}
                    let placement=&data.placements[index];
                    let Some(file)=placement.model.as_ref().and_then(|r|resolve_reference(r,&build,list.as_deref())) else{skipped+=1;continue;};
                    grouped.entry(file).or_default().push(index);
                }
                // Read each unique mesh once; retain only one child mesh at a time.
                for (file,indices) in grouped {
                    if token.load(std::sync::atomic::Ordering::Relaxed){return Err(io::Error::new(io::ErrorKind::Interrupted,"WMO doodad loading cancelled"));}
                    let reference=data.placements[indices[0]].model.as_ref().unwrap();
                    let Ok(child)=load_doodad(file,reference,&build,list.as_deref(),locale,&token) else{skipped+=indices.len();continue;};
                    for index in indices {
                        if token.load(std::sync::atomic::Ordering::Relaxed){return Err(io::Error::new(io::ErrorKind::Interrupted,"WMO doodad loading cancelled"));}
                        if combined.append_doodad(child.clone(),&data.placements[index],&format!("{index}_{file}")).is_err(){skipped+=1;}
                    }
                }
                let mut preview=ModelPreview::with_textures(Arc::new(combined),read);
                preview.hidden=hidden;preview.options=options;
                Ok::<_,io::Error>((preview,selected,skipped))
            }).await;
            this.update(cx,|view,cx|{
                view.loading=false;view.cancel_token=None;
                match result{
                    Ok((preview,selected,skipped))=>{
                        if let Some(asset)=view.inspected.as_mut().filter(|asset|asset.id==id) && let Some(wmo)=asset.wmo_doodads.as_mut(){
                            wmo.selected=selected;
                            if let Some(old)=asset.model.replace(preview){view.retired_images.push(old.image);}
                            view.retired_images.extend(std::mem::replace(&mut asset.ribbon,crate::model_ui::texture_ribbon(asset.model.as_ref().unwrap())).into_iter().map(|(_,image)|image));
                            if let Some((_,texture))=asset.ribbon_texture.take(){view.retired_images.push(texture.image);}
                            if skipped>0 {view.error=Some(format!("{skipped} WMO doodad instances unavailable or over preview budget"));}
                            view.group_page=0;
                            view.render_model(yaw,zoom,None,cx);
                        }
                    }
                    Err(e)=>view.error=Some(e.to_string()),
                }
                cx.notify();
            }).ok();
        }));
    }
    pub(super) fn export_global_wmo(&mut self, directory: Option<PathBuf>, cx: &mut Context<Self>) {
        if self
            .inspected
            .as_ref()
            .is_some_and(|asset| asset.global_wmo_id.is_some())
        {
            if self
                .inspected
                .as_ref()
                .is_some_and(|asset| asset.wmo_doodads.is_some())
            {
                self.export_wmo_scene(directory, cx);
            } else {
                self.export_model(ModelFormat::Obj, directory, cx);
            }
        }
    }
    pub(super) fn export_wmo_scene(&mut self, directory: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(asset) = self.inspected.as_ref() else {
            return;
        };
        let (Some(wmo), Some(model), Some(build)) =
            (&asset.wmo_doodads, &asset.model, self.active_build.clone())
        else {
            return;
        };
        let selected = if asset.global_wmo_id.is_some() {
            asset
                .map
                .as_ref()
                .and_then(|(map, _)| map.global_wmo.as_ref())
                .map(|global| usize::from(global.doodad_set))
                .filter(|&index| index < wmo.data.sets.len())
                .into_iter()
                .collect()
        } else {
            wmo.selected.clone()
        };
        if selected.is_empty() {
            if asset.global_wmo_id.is_some() {
                self.export_model(ModelFormat::Obj, directory, cx);
            }
            return;
        }
        let base = selected_mesh(wmo.base.clone(), &model.hidden);
        if base.primitives.is_empty() {
            self.error = Some("Select at least one model group to export".into());
            cx.notify();
            return;
        }
        let id = asset.global_wmo_id.unwrap_or(asset.id);
        let data = wmo.data.clone();
        let list = self.listfile.clone();
        let locale = self.locale;
        let overwrite = self.overwrite;
        let include_collision = self.model_export_collision;
        let model_options = self.prefs.model_options;
        let split = self.prefs.split_wmo_groups;
        let token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(token.clone());
        let directory = directory.or_else(|| self.prefs.configured_export_directory());
        let receiver = directory.is_none().then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some(self.t("Select model export directory").into()),
            })
        });
        self.loading = true;
        self.error = None;
        self.export_status = None;
        cx.notify();
        self.task=Some(cx.spawn(async move|this,cx|{
            let picked=match receiver{
                Some(receiver)=>match receiver.await{Ok(Ok(Some(paths)))=>Ok(paths.into_iter().next()),Ok(Ok(None))=>Ok(None),Ok(Err(e))=>Err(e.to_string()),Err(e)=>Err(e.to_string())},
                None=>Ok(directory),
            };
            let result=match picked{
                Ok(Some(directory))=>cx.background_spawn(async move{
                    export_scene(&directory,id,&base,&data,&selected,&build,list.as_deref(),locale,overwrite,include_collision,model_options,split,&token)
                    .map(Some).map_err(|e|e.to_string())
                }).await,
                Ok(None)=>Ok(None),Err(e)=>Err(e),
            };
            this.update(cx,|view,cx|{
                view.loading=false;view.cancel_token=None;
                match result{
                    Ok(Some((path,models,rows,skipped,missing)))=>view.export_status=Some(crate::i18n::Notice::new("Exported {0} | Models: {1} | Placements: {2} | Skipped: {3} | Missing textures/collision: {4}",&[&path.display(),&models,&rows,&skipped,&missing])),
                    Ok(None)=>{},Err(e)=>view.error=Some(e),
                }
                cx.notify();
            }).ok();
        }));
    }
    pub(super) fn child_collision_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("wmo-child-collision")
            .role(Role::Button)
            .cursor_pointer()
            .px_2()
            .py_1()
            .bg(rgb(if self.model_export_collision {
                0x22b549
            } else {
                0x3c4147
            }))
            .child(format!(
                "{} {}",
                if self.model_export_collision {
                    "[x]"
                } else {
                    "[ ]"
                },
                self.t("Export child M2 collision OBJ")
            ))
            .on_click(cx.listener(|view, _, _, cx| {
                if !view.loading {
                    view.model_export_collision = !view.model_export_collision;
                    cx.notify();
                }
            }))
    }
    pub(super) fn wmo_controls(
        &self,
        wmo: &WmoPreview,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let pages = wmo.data.sets.len().div_ceil(6).max(1);
        let page = wmo.page.min(pages - 1);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .p_1()
            .bg(rgb(0x3c4147))
            .when(!wmo.selected.is_empty(), |panel| {
                panel.child(self.child_collision_button(cx)).child(
                    div()
                        .id("wmo-export-scene")
                        .role(Role::Button)
                        .cursor_pointer()
                        .bg(rgb(0x22b549))
                        .child(self.t("Export WMO scene (OBJ + CSV)"))
                        .on_click(cx.listener(|v, _, _, cx| v.export_wmo_scene(None, cx))),
                )
            })
            .child(div().text_sm().child(self.fmt(
                "Doodad sets {0}/{1}",
                &[&wmo.selected.len(), &wmo.data.sets.len()],
            )))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        div()
                            .id("wmo-prev")
                            .role(Role::Button)
                            .cursor_pointer()
                            .child(self.t("Previous"))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                if let Some(w) =
                                    v.inspected.as_mut().and_then(|a| a.wmo_doodads.as_mut())
                                {
                                    w.page = page.saturating_sub(1);
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("wmo-next")
                            .role(Role::Button)
                            .cursor_pointer()
                            .child(self.t("Next"))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                if let Some(w) =
                                    v.inspected.as_mut().and_then(|a| a.wmo_doodads.as_mut())
                                {
                                    w.page = (page + 1).min(pages - 1);
                                }
                                cx.notify();
                            })),
                    ),
            )
            .children(wmo.data.sets.iter().enumerate().skip(page * 6).take(6).map(
                |(index, set)| {
                    div()
                        .id(("wmo-set", index))
                        .role(Role::Button)
                        .cursor_pointer()
                        .text_sm()
                        .child(self.fmt(
                            "{0} {1} ({2} instances)",
                            &[
                                &if wmo.selected.contains(&index) {
                                    "[x]"
                                } else {
                                    "[ ]"
                                },
                                &set.name,
                                &set.instances.len(),
                            ],
                        ))
                        .on_click(
                            cx.listener(move |v, _, _, cx| v.toggle_wmo_doodad_set(index, cx)),
                        )
                },
            ))
    }
}
// Export a separate root mesh and one OBJ/MTL per unique child, then write
// original native placement transforms for successful child exports only.
#[allow(clippy::too_many_arguments)]
pub(super) fn export_scene(
    directory: &Path,
    id: u32,
    base: &Mesh,
    data: &Doodads,
    selected: &BTreeSet<usize>,
    build: &ActiveBuild,
    list: Option<&Listfile>,
    locale: u32,
    overwrite: bool,
    include_collision: bool,
    model_options: ModelExportOptions,
    split: bool,
    token: &AtomicBool,
) -> io::Result<(PathBuf, usize, usize, usize, usize)> {
    let csv = directory.join(format!("file_{id}_ModelPlacementInformation.csv"));
    if !overwrite && csv.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "WMO placement CSV already exists",
        ));
    }
    let check = || {
        if token.load(std::sync::atomic::Ordering::Relaxed) {
            Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "WMO scene export cancelled",
            ))
        } else {
            Ok(())
        }
    };
    let read = |file| build.read_file(file, locale, token);
    check()?;
    let root = if split {
        export_wmo_groups(directory, id, base, model_options, overwrite, token, read)
    } else {
        export_model(
            directory,
            id,
            base,
            ModelFormat::Obj,
            model_options,
            overwrite,
            token,
            read,
        )
    }?;
    let mut missing = root.missing_textures;
    let child_dir = directory.join("models");
    std::fs::create_dir_all(&child_dir)?;
    let mut resolved = BTreeMap::<usize, u32>::new();
    let mut exported = BTreeMap::<u32, Option<String>>::new();
    let mut skipped = 0;
    let mut rows = Vec::new();
    for &set_index in selected {
        let set = &data.sets[set_index];
        for index in set.instances.clone() {
            check()?;
            let p = &data.placements[index];
            let Some(reference) = p.model.as_ref() else {
                skipped += 1;
                continue;
            };
            let Some(file) = resolved
                .get(&index)
                .copied()
                .or_else(|| resolve_reference(reference, build, list))
            else {
                skipped += 1;
                continue;
            };
            resolved.insert(index, file);
            let path = exported.entry(file).or_insert_with(|| {
                match load_doodad(file, reference, build, list, locale, token).and_then(|mesh| {
                    export_model(
                        &child_dir,
                        file,
                        &mesh,
                        ModelFormat::Obj,
                        model_options,
                        overwrite,
                        token,
                        read,
                    )
                }) {
                    Ok(report) => {
                        missing += report.missing_textures;
                        if include_collision
                            && read(file)
                                .and_then(|bytes| {
                                    export_optional_collision(
                                        &child_dir, file, &bytes, overwrite, token,
                                    )
                                })
                                .is_err()
                        {
                            missing += 1;
                        }
                        Some(format!("models/file_{file}.obj"))
                    }
                    Err(_) => None,
                }
            });
            if let Some(path) = path {
                rows.push((index, set_index, file, path.clone()));
            } else {
                skipped += 1;
            }
        }
    }
    check()?;
    write_atomic(&csv, overwrite, token, |f| {
        wow_export_core::model::doodads::write_placements(
            rows.iter().map(|(index, set, file, path)| {
                (
                    &data.placements[*index],
                    path.as_str(),
                    data.sets[*set].name.as_str(),
                    *file,
                )
            }),
            f,
        )
    })?;
    Ok((
        csv,
        exported.values().filter(|p| p.is_some()).count(),
        rows.len(),
        skipped,
        missing,
    ))
}
