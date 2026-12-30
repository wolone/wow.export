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
                    let Some(file)=placement.model.as_ref().and_then(|r|match r{Reference::File(id)=>Some(*id),Reference::Name(name)=>build.resolve_name(name,list.as_deref())}) else{skipped+=1;continue;};
                    grouped.entry(file).or_default().push(index);
                }
                // Read each unique mesh once; retain only one child mesh at a time.
                for (file,indices) in grouped {
                    if token.load(std::sync::atomic::Ordering::Relaxed){return Err(io::Error::new(io::ErrorKind::Interrupted,"WMO doodad loading cancelled"));}
                    let child=(|| {
                        let bytes=read(file).ok()?;
                        if bytes.starts_with(b"MD21"){
                            let model=M2::parse(&bytes).ok()?;
                            model.mesh(&read(model.skin_ids[0]).ok()?).ok()
                        }else if bytes.starts_with(b"MD20"){
                            let name=match data.placements[indices[0]].model.as_ref()?{Reference::Name(name)=>Some(name.as_str()),_=>list.as_ref()?.name(file)}?;
                            wow_export_core::model::legacy_mesh(&bytes,name,|name|build.resolve_name(name,list.as_deref()),read).ok().map(|(mesh,_)|mesh)
                        }else{None}
                    })();
                    let Some(child)=child else{skipped+=indices.len();continue;};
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
