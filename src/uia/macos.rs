//! macOS Accessibility (AXUIElement) behind the same `Ui` / `tree` / `act` API as the other
//! backends. Rects are physical pixels of the main display.

use super::shape::{self, Act, ActError, Node, Props, Query};
use crate::ax::{self, El};
use crate::{Error, Result, window};

/// The Accessibility API, once the process is trusted.
pub struct Ui {
    scale: f64,
}

/// `AXRole` without its "AX" prefix, mapped to the names the other backends use.
fn role_name(ax_role: &str) -> String {
    match ax_role {
        "AXTextField" | "AXTextArea" | "AXSecureTextField" | "AXComboBox" => "Edit".into(),
        "AXStaticText" => "Text".into(),
        "AXCheckBox" => "CheckBox".into(),
        "AXRadioButton" => "RadioButton".into(),
        "AXPopUpButton" => "ComboBox".into(),
        "AXScrollArea" => "Pane".into(),
        // AXMenuItem, AXButton, AXWindow, AXGroup and the rest keep their stripped name
        r => r.strip_prefix("AX").unwrap_or(r).into(),
    }
}

fn first_non_empty(e: &El, attrs: &[&str]) -> String {
    attrs
        .iter()
        .filter_map(|a| e.string(a))
        .find(|s| !s.is_empty())
        .unwrap_or_default()
}

impl Ui {
    pub fn new() -> Result<Ui> {
        ax::trusted()?;
        Ok(Ui {
            scale: ax::backing_scale(),
        })
    }

    fn props(&self, e: &El, with_value: bool) -> Props {
        let raw = e.string("AXRole").unwrap_or_default();
        let secure = raw == "AXSecureTextField"
            || e.string("AXSubrole").as_deref() == Some("AXSecureTextField");
        let role = role_name(&raw);
        let (x, y) = e.point("AXPosition").unwrap_or_default();
        let (w, h) = e.size("AXSize").unwrap_or_default();
        let mut name = first_non_empty(e, &["AXTitle", "AXDescription"]);
        if name.is_empty() && role == "Edit" && !secure {
            name = first_non_empty(e, &["AXPlaceholderValue"]);
        }
        let value = (with_value && !secure && shape::has_value(&role))
            .then(|| e.text("AXValue").unwrap_or_default());
        Props {
            name,
            id: e.string("AXIdentifier").unwrap_or_default(),
            class: e.string("AXSubrole").unwrap_or_default(),
            role,
            rect: (
                ax::px(x, self.scale),
                ax::px(y, self.scale),
                ax::px(w, self.scale),
                ax::px(h, self.scale),
            ),
            enabled: e.bool("AXEnabled").unwrap_or(true),
            focused: e.bool("AXFocused").unwrap_or(false),
            offscreen: w <= 0.0 || h <= 0.0,
            value,
        }
    }

    fn kids(&self, e: &El) -> Vec<El> {
        e.elements("AXChildren")
    }

    /// The AX window `hwnd` (`None` = foreground).
    fn root(&self, hwnd: Option<i64>) -> Result<El> {
        let id = hwnd
            .or_else(window::foreground_hwnd)
            .ok_or_else(|| Error::NotFound("no foreground window".into()))?;
        window::ax_window(id)
    }

    fn perform(&self, e: &El, a: &Act) -> std::result::Result<(), ActError> {
        let settable = |attr: &'static str, what: &'static str| {
            e.settable(attr)
                .then_some(())
                .ok_or(ActError::Unsupported(what))
        };
        match a {
            Act::Invoke | Act::Toggle => e.perform("AXPress")?,
            Act::SetValue(v) => {
                settable("AXValue", "Value")?;
                e.set_string("AXValue", v)?;
            }
            Act::Select => {
                if e.settable("AXSelected") {
                    e.set_bool("AXSelected", true)?;
                } else {
                    e.perform("AXPress")?;
                }
            }
            Act::Expand | Act::Collapse => {
                settable("AXDisclosing", "ExpandCollapse")?;
                e.set_bool("AXDisclosing", *a == Act::Expand)?;
            }
            Act::Focus => e.set_bool("AXFocused", true)?,
        }
        Ok(())
    }
}

/// The element tree of a window (`None` = foreground), at most `max_depth` levels and
/// `max_nodes` nodes deep-first; the root's `truncated` says whether the budget cut it short.
pub fn tree(ui: &Ui, hwnd: Option<i64>, max_depth: u32, max_nodes: usize) -> Result<Node> {
    let root = ui.root(hwnd)?;
    Ok(shape::build_tree(
        &root,
        &|e| ui.props(e, true),
        &|e| ui.kids(e),
        max_depth,
        max_nodes,
    ))
}

/// Finds the `nth` element (depth-first, 0-based) of the window (`None` = foreground) that
/// matches `q`, performs `a` on it, and returns its properties.
pub fn act(
    ui: &Ui,
    hwnd: Option<i64>,
    q: &Query,
    nth: usize,
    a: Act,
) -> std::result::Result<Props, ActError> {
    let root = ui.root(hwnd)?;
    let (el, props) = shape::find_nth(&root, &|e| ui.props(e, false), &|e| ui.kids(e), q, nth)
        .map_err(|candidates| ActError::NoMatch { candidates })?;
    ui.perform(&el, &a)?;
    Ok(props)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles() {
        for (ax, want) in [
            ("AXTextField", "Edit"),
            ("AXTextArea", "Edit"),
            ("AXSecureTextField", "Edit"),
            ("AXComboBox", "Edit"),
            ("AXStaticText", "Text"),
            ("AXCheckBox", "CheckBox"),
            ("AXRadioButton", "RadioButton"),
            ("AXPopUpButton", "ComboBox"),
            ("AXMenuItem", "MenuItem"),
            ("AXButton", "Button"),
            ("AXWindow", "Window"),
            ("AXGroup", "Group"),
            ("AXScrollArea", "Pane"),
            ("AXSlider", "Slider"),
            ("Weird", "Weird"),
            ("", ""),
        ] {
            assert_eq!(role_name(ax), want, "{ax}");
        }
    }

    #[test]
    #[ignore = "needs Accessibility permission and a foreground window"]
    fn live_tree() {
        let ui = Ui::new().unwrap();
        let n = tree(&ui, None, 4, 200).unwrap();
        println!("{}", serde_json::to_string_pretty(&n).unwrap());
    }
}
