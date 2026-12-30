use crate::{
    SourceView,
    catalog_ui::{TableContext, read_table},
};
use gpui::{AppContext, Context, IntoElement, Role, div, prelude::*, rgb};
use std::sync::{Arc, atomic::AtomicBool};
use wow_export_core::customization::{hidden_groups, load_options, npc_equipment_targets};

impl SourceView {
    pub(super) fn toggle_npc_equipment(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        if self.npc_equipment_applied {
            self.npc_equipment_applied = false;
            if let Some(model) = self.inspected.as_mut().and_then(|a| a.model.as_mut()) {
                model.hidden = Arc::new(Default::default());
                let (yaw, zoom, pose) = (model.yaw, model.zoom, model.pose);
                self.render_model(yaw, zoom, pose, cx);
            }
            return;
        }
        let Some(display) = self.inspected.as_ref().and_then(|a| a.npc_display) else {
            return;
        };
        let (Some(build), Some(list)) = (self.active_build.clone(), self.listfile.clone()) else {
            self.error = Some("Load a creature catalog with local DBD definitions first".into());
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
        self.stop_animation();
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
                    npc_equipment_targets(display, |table, fields| {
                        read_table(&context, table, fields)
                    })
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok(targets) if targets.is_empty() => {
                        view.error = Some("No supported NPC equipment geometry found".into())
                    }
                    Ok(targets) => {
                        if let Some(model) = view.inspected.as_mut().and_then(|a| a.model.as_mut())
                        {
                            model.hidden = Arc::new(hidden_groups(
                                model.mesh.primitives.iter().map(|p| &p.name),
                                targets,
                            ));
                            view.npc_equipment_applied = true;
                            let (yaw, zoom, pose) = (model.yaw, model.zoom, model.pose);
                            view.render_model(yaw, zoom, pose, cx);
                        }
                    }
                    Err(e) => view.error = Some(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    pub(super) fn npc_equipment_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div().flex().flex_col().gap_1().p_1()
            .child(div().id("npc-equipment").role(Role::Button).cursor_pointer()
                .child(self.t(if self.npc_equipment_applied {"Reset NPC equipment geometry"} else {"Apply NPC equipment geometry"}))
                .on_click(cx.listener(|view,_,_,cx| view.toggle_npc_equipment(cx))))
            .child(div().text_sm().child(self.t("Geometry only; equipment resets manual group visibility. Attachments, textures and helmet rules are not applied.")))
    }

    pub(super) fn load_character_options(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(model) = self.inspected.as_ref().and_then(|a| a.character_model) else {
            return;
        };
        let (Some(build), Some(list)) = (self.active_build.clone(), self.listfile.clone()) else {
            self.error = Some("Load a character catalog with local DBD definitions first".into());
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
        self.stop_animation();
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
                    load_options(model, |table, fields| read_table(&context, table, fields))
                })
                .await;
            this.update(cx, |view, cx| {
                view.loading = false;
                view.cancel_token = None;
                match result {
                    Ok(options) => {
                        view.character_options = options;
                        view.character_choices.clear();
                        view.character_page = 0;
                        if view.character_options.is_empty() {
                            view.error =
                                Some("No customization options available for this model".into());
                        }
                    }
                    Err(e) => view.error = Some(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }
    pub(super) fn cycle_character_choice(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(option) = self.character_options.get(index) else {
            return;
        };
        let previous = self.character_choices.get(&index).copied();
        let next = option
            .choices
            .iter()
            .enumerate()
            .skip(previous.map_or(0, |i| i + 1))
            .find(|(_, choice)| !choice.geosets.is_empty())
            .map(|(i, _)| i);
        if let Some(next) = next {
            self.character_choices.insert(index, next);
        } else {
            self.character_choices.remove(&index);
        }
        let Some(model) = self.inspected.as_mut().and_then(|a| a.model.as_mut()) else {
            return;
        };
        let targets = self
            .character_choices
            .iter()
            .flat_map(|(&i, &j)| self.character_options[i].choices[j].geosets.iter().copied());
        model.hidden = Arc::new(hidden_groups(
            model.mesh.primitives.iter().map(|p| &p.name),
            targets,
        ));
        let (yaw, zoom, pose) = (model.yaw, model.zoom, model.pose);
        self.render_model(yaw, zoom, pose, cx);
    }
    pub(super) fn character_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.character_options.len();
        let pages = count.div_ceil(5).max(1);
        let page = self.character_page.min(pages - 1);
        div().flex().flex_col().gap_1().p_1().bg(rgb(0x3c4147))
            .child(div().id("character-options").role(Role::Button).cursor_pointer().child(self.t("Load character geoset options"))
                .on_click(cx.listener(|v,_,_,cx|v.load_character_options(cx))))
            .when(count>0,|panel|panel
                .child(div().text_sm().child(self.t("Geometry only; choices reset manual group visibility. Materials, dependent choices and equipment are not applied.")))
                .child(div().flex().gap_2().child(self.fmt("Options {0}/{1}", &[&(page+1),&pages]))
                    .child(div().id("character-prev").role(Role::Button).cursor_pointer().child(self.t("Previous")).on_click(cx.listener(move|v,_,_,cx|{v.character_page=page.saturating_sub(1);cx.notify();})))
                    .child(div().id("character-next").role(Role::Button).cursor_pointer().child(self.t("Next")).on_click(cx.listener(move|v,_,_,cx|{v.character_page=(page+1).min(pages-1);cx.notify();}))))
                .children(self.character_options.iter().enumerate().skip(page*5).take(5).map(|(i,option)|{
                    let label=self.character_choices.get(&i).map_or(self.t("Unchanged"),|&j|option.choices[j].name.as_str());
                    let supported=option.choices.iter().filter(|c|!c.geosets.is_empty()).count();
                    div().id(("character-option",i)).role(Role::Button).cursor_pointer().text_sm()
                        .child(self.fmt("{0}: {1} ({2}/{3} geometry choices)", &[&option.name,&label,&supported,&option.choices.len()]))
                        .on_click(cx.listener(move|v,_,_,cx|v.cycle_character_choice(i,cx)))
                })))
    }
}
