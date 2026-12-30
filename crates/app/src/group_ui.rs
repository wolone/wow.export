use crate::{SourceView, model_preview::ModelPreview};
use gpui::{Context, IntoElement, Role, div, prelude::*, rgb};
use std::sync::Arc;

impl SourceView {
    pub(super) fn toggle_group(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(model) = self.inspected.as_mut().and_then(|a| a.model.as_mut()) else {
            return;
        };
        if index >= model.mesh.primitives.len() {
            return;
        }
        let hidden = Arc::make_mut(&mut model.hidden);
        if !hidden.remove(&index) {
            hidden.insert(index);
        }
        let (yaw, zoom, pose) = (model.yaw, model.zoom, model.pose);
        self.render_model(yaw, zoom, pose, cx);
    }
    pub(super) fn group_controls(
        &self,
        model: &ModelPreview,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        const PER_PAGE: usize = 6;
        let count = model.mesh.primitives.len();
        let pages = count.div_ceil(PER_PAGE).max(1);
        let page = self.group_page.min(pages - 1);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .flex_wrap()
                    .child(self.fmt(
                        "Groups: {0}/{1} visible | {2}/{3}",
                        &[&(count - model.hidden.len()), &count, &(page + 1), &pages],
                    ))
                    .child(
                        div()
                            .id("group-prev")
                            .role(Role::Button)
                            .cursor_pointer()
                            .child(self.t("Previous"))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.group_page = page.saturating_sub(1);
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("group-next")
                            .role(Role::Button)
                            .cursor_pointer()
                            .child(self.t("Next"))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.group_page = (page + 1).min(pages - 1);
                                cx.notify();
                            })),
                    ),
            )
            .children(
                model
                    .mesh
                    .primitives
                    .iter()
                    .enumerate()
                    .skip(page * PER_PAGE)
                    .take(PER_PAGE)
                    .map(|(index, p)| {
                        div()
                            .id(("model-group", index))
                            .role(Role::Button)
                            .cursor_pointer()
                            .text_sm()
                            .px_1()
                            .bg(rgb(0x343c46))
                            .child(self.fmt(
                                "{0} {1} ({2} triangles)",
                                &[
                                    &if model.hidden.contains(&index) {
                                        "[ ]"
                                    } else {
                                        "[x]"
                                    },
                                    &p.name,
                                    &(p.indices.len() / 3),
                                ],
                            ))
                            .on_click(cx.listener(move |v, _, _, cx| v.toggle_group(index, cx)))
                    }),
            )
    }
}
