//! The inspector's sections for the flows screen and a flow.

use std::time::SystemTime;

use gpui::prelude::*;
use gpui::{AnyElement, div};

use crampet_design_system::{
    InspectorRow, InspectorSection, SelectableText, SelectorGradeBadge, Space, StatusBadge,
    TextStyle, Theme, TypeStyled,
};
use crampet_flows::Grade;
use crampet_workspace::flows::{FlowRow, FlowsModel};

use crate::presentation::{brief, grade_badge, grade_basis, relative, result_title, result_tone};

const GRADES: [Grade; 5] = [Grade::A, Grade::B, Grade::C, Grade::D, Grade::F];

/// The inspector's selector debt: how many flows have each grade as their weakest.
pub fn grades_section(model: &FlowsModel, theme: Theme) -> AnyElement {
    InspectorSection::new("Weakest Selector")
        .children(GRADES.iter().map(|grade| {
            // `InspectorRow` takes a text label; this one has the grade's badge in it.
            div()
                .flex()
                .items_center()
                .gap(Space::MD)
                .w_full()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::SM)
                        .text_color(theme.ink_subtle())
                        .child(SelectorGradeBadge::new(grade_badge(*grade)))
                        .child(grade_basis(*grade)),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .text_color(theme.ink())
                        .child(model.flow_count(*grade).to_string()),
                )
        }))
        .into_any_element()
}

/// The inspector beside a flow: how it last ran and what it needs to run.
pub fn inspector_sections(row: &FlowRow, theme: Theme) -> Vec<AnyElement> {
    let mut last_run = InspectorSection::new("Last Run");
    match &row.last_result {
        Some(result) => {
            last_run = last_run
                .child(InspectorRow::new(
                    "Result",
                    StatusBadge::new(result_title(result.status), result_tone(result.status)),
                ))
                .child(InspectorRow::new(
                    "Finished",
                    relative(result.finished_at, SystemTime::now(), true),
                ))
                .child(InspectorRow::new("Duration", brief(result.duration)));
            if let Some(stopped) = &result.stopped_at {
                last_run = last_run.child(InspectorRow::new(
                    "Stopped At",
                    div().code().child(stopped.to_string()),
                ));
            }
        }
        None => {
            last_run = last_run.child(div().text_color(theme.ink_subtle()).child("Never run"));
        }
    }
    let names = |id: &'static str, names: Vec<String>| -> AnyElement {
        if names.is_empty() {
            div()
                .text_style(TextStyle::Body)
                .child("none")
                .into_any_element()
        } else {
            div()
                .code()
                .text_right()
                .child(SelectableText::new(id, names.join("\n")))
                .into_any_element()
        }
    };
    let environments = if row.flow.environments.is_empty() {
        "any".to_owned()
    } else {
        list(&row.flow.environments)
    };
    vec![
        last_run.into_any_element(),
        InspectorSection::new("Needs")
            .child(InspectorRow::new(
                "Variables",
                names("variable-names", row.flow.value_names()),
            ))
            .child(InspectorRow::new(
                "Secrets",
                // Their names; a flow holds no values.
                names("secret-names", row.flow.secret_names()),
            ))
            .child(InspectorRow::new("Environments", environments))
            .into_any_element(),
    ]
}

/// `a, b and c`, as `formatted()` lists in English.
pub fn list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [first, second] => format!("{first} and {second}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    }
}
