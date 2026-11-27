use windows::Win32::UI::Accessibility::*;
use windows::core::{BSTR, Interface};

use super::shape::{self, Act, ActError, Props, Query};
use super::ui::Ui;

fn kit(e: windows::core::Error) -> ActError {
    ActError::Kit(e.into())
}

fn pattern<T: Interface>(
    e: &IUIAutomationElement,
    id: UIA_PATTERN_ID,
    name: &'static str,
) -> Result<T, ActError> {
    unsafe { e.GetCurrentPatternAs::<T>(id) }.map_err(|_| ActError::Unsupported(name))
}

fn perform(e: &IUIAutomationElement, a: &Act) -> Result<(), ActError> {
    unsafe {
        match a {
            Act::Invoke => {
                match pattern::<IUIAutomationInvokePattern>(e, UIA_InvokePatternId, "Invoke") {
                    Ok(p) => p.Invoke(),
                    Err(_) => pattern::<IUIAutomationLegacyIAccessiblePattern>(
                        e,
                        UIA_LegacyIAccessiblePatternId,
                        "Invoke",
                    )?
                    .DoDefaultAction(),
                }
            }
            Act::SetValue(v) => {
                pattern::<IUIAutomationValuePattern>(e, UIA_ValuePatternId, "Value")?
                    .SetValue(&BSTR::from(v.as_str()))
            }
            Act::Toggle => {
                pattern::<IUIAutomationTogglePattern>(e, UIA_TogglePatternId, "Toggle")?.Toggle()
            }
            Act::Select => pattern::<IUIAutomationSelectionItemPattern>(
                e,
                UIA_SelectionItemPatternId,
                "SelectionItem",
            )?
            .Select(),
            Act::Expand => pattern::<IUIAutomationExpandCollapsePattern>(
                e,
                UIA_ExpandCollapsePatternId,
                "ExpandCollapse",
            )?
            .Expand(),
            Act::Collapse => pattern::<IUIAutomationExpandCollapsePattern>(
                e,
                UIA_ExpandCollapsePatternId,
                "ExpandCollapse",
            )?
            .Collapse(),
            Act::Focus => e.SetFocus(),
        }
    }
    .map_err(kit)
}

/// Finds the `nth` element (depth-first, 0-based) of the window (`None` = foreground) that
/// matches `q`, performs `a` on it, and returns its properties.
pub fn act(ui: &Ui, hwnd: Option<i64>, q: &Query, nth: usize, a: Act) -> Result<Props, ActError> {
    let root = ui.root(hwnd)?;
    let (el, props) = shape::find_nth(&root, &|e| ui.props(e, false), &|e| ui.kids(e), q, nth)
        .map_err(|candidates| ActError::NoMatch { candidates })?;
    perform(&el, &a)?;
    Ok(props)
}
