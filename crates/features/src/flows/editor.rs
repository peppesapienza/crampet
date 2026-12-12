//! The flow's YAML, edited, with Revert and Save under it.

use gpui::prelude::*;
use gpui::{AnyElement, Context, div, px};

use crampet_design_system::Icon;
use crampet_design_system::{
    Button, ButtonKind, Height, SelectableText, Space, Stroke, TextStyle, Theme, TypeStyled,
};

use crate::window::ProjectWindow;

impl ProjectWindow {
    /// The flow file's text. Saving writes the canonical form, so comments aren't kept (O4).
    pub(super) fn yaml_editor(
        &mut self,
        id: &crampet_primitives::FlowId,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let input = self.input(crate::window::inputs::Field::FlowYaml, cx);
        let Some(editor) = self.model.flows.as_mut().and_then(|f| f.editor(id)) else {
            return div().into_any_element();
        };
        let is_saving_now = editor.is_saving();
        if input.read(cx).is_enabled() == is_saving_now {
            input.update(cx, |input, cx| input.set_enabled(!is_saving_now, cx));
        }
        let Some(editor) = self.model.flows.as_mut().and_then(|f| f.editor(id)) else {
            return div().into_any_element();
        };
        let problem = editor.problem().map(|p| p.message.clone());
        let (is_dirty, is_saving, can_save) =
            (editor.is_dirty(), editor.is_saving(), editor.can_save());
        let note: Option<AnyElement> = match problem {
            Some(problem) => Some(
                div()
                    .flex()
                    .gap(Space::XS)
                    .text_style(TextStyle::Callout)
                    .text_color(theme.fail())
                    .child(
                        Icon::TriangleAlertFilled
                            .image()
                            .size(px(14.))
                            .color(theme.fail()),
                    )
                    .child(SelectableText::new("yaml-problem", problem))
                    .into_any_element(),
            ),
            None if is_dirty => Some(
                div()
                    .text_style(TextStyle::Caption)
                    .text_color(theme.ink_subtle())
                    .child("Saved in canonical form; comments aren't kept.")
                    .into_any_element(),
            ),
            None => None,
        };
        let revert_id = id.clone();
        let save_id = id.clone();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id("flow-yaml")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(Space::LG)
                    .py(Space::SM)
                    .child(input),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::SM)
                    .px(Space::LG)
                    .h(Height::BAR)
                    .border_t(Stroke::HAIRLINE)
                    .border_color(theme.hairline())
                    .children(note)
                    .child(div().flex_1())
                    .child(
                        Button::new("revert", "Revert")
                            .kind(ButtonKind::Ghost)
                            .disabled(!is_dirty || is_saving)
                            .on_click(cx.listener(move |window, _, _, cx| {
                                if let Some(editor) = window
                                    .model
                                    .flows
                                    .as_mut()
                                    .and_then(|f| f.editor(&revert_id))
                                {
                                    editor.revert();
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("save", "Save")
                            .kind(ButtonKind::Primary)
                            .disabled(!can_save)
                            .on_click(cx.listener(move |window, _, _, cx| {
                                let id = save_id.clone();
                                let step = window.model.flows_step(|flows| flows.begin_save(&id));
                                let step = step.lens(|window: &mut Self| Some(&mut window.model));
                                window.run(step, cx).detach();
                            })),
                    ),
            )
            .into_any_element()
    }
}
