use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Accessibility::*;

use super::shape::{self, Node, Props};
use crate::window::{foreground_hwnd, hwnd as to_hwnd};
use crate::{Error, Result};

/// A UI Automation client with a property cache; make one per thread and reuse it.
pub struct Ui {
    cache: IUIAutomationCacheRequest,
    walker: IUIAutomationTreeWalker,
    auto: IUIAutomation,
}

impl Ui {
    pub fn new() -> Result<Ui> {
        unsafe {
            let auto: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let cache = auto.CreateCacheRequest()?;
            for p in [
                UIA_NamePropertyId,
                UIA_ControlTypePropertyId,
                UIA_AutomationIdPropertyId,
                UIA_ClassNamePropertyId,
                UIA_BoundingRectanglePropertyId,
                UIA_IsEnabledPropertyId,
                UIA_HasKeyboardFocusPropertyId,
                UIA_IsOffscreenPropertyId,
                UIA_IsPasswordPropertyId,
            ] {
                cache.AddProperty(p)?;
            }
            let walker = auto.ControlViewWalker()?;
            Ok(Ui {
                cache,
                walker,
                auto,
            })
        }
    }

    /// The window's element; `None` means the foreground window.
    pub(super) fn root(&self, hwnd: Option<i64>) -> Result<IUIAutomationElement> {
        let h = hwnd.map_or_else(foreground_hwnd, to_hwnd);
        if h.0.is_null() {
            return Err(Error::NotFound("no foreground window".into()));
        }
        unsafe { self.auto.ElementFromHandleBuildCache(h, &self.cache) }
            .map_err(|e| Error::NotFound(format!("no UI Automation element for that window: {e}")))
    }

    pub(super) fn kids(&self, e: &IUIAutomationElement) -> Vec<IUIAutomationElement> {
        let mut out = Vec::new();
        let mut cur = unsafe { self.walker.GetFirstChildElementBuildCache(e, &self.cache) }.ok();
        while let Some(c) = cur {
            cur = unsafe { self.walker.GetNextSiblingElementBuildCache(&c, &self.cache) }.ok();
            out.push(c);
            if out.len() >= 2000 {
                break;
            }
        }
        out
    }

    pub(super) fn props(&self, e: &IUIAutomationElement, with_value: bool) -> Props {
        unsafe {
            let role = shape::role_name(e.CachedControlType().map_or(0, |c| c.0));
            let r = e.CachedBoundingRectangle().unwrap_or_default();
            let password = e.CachedIsPassword().is_ok_and(|b| b.as_bool());
            let value = (with_value && !password && shape::has_value(&role))
                .then(|| {
                    let p = e
                        .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                        .ok()?;
                    p.CurrentValue().ok().map(|v| v.to_string())
                })
                .flatten();
            Props {
                role,
                name: e.CachedName().map(|s| s.to_string()).unwrap_or_default(),
                id: e
                    .CachedAutomationId()
                    .map(|s| s.to_string())
                    .unwrap_or_default(),
                class: e
                    .CachedClassName()
                    .map(|s| s.to_string())
                    .unwrap_or_default(),
                rect: (r.left, r.top, r.right - r.left, r.bottom - r.top),
                enabled: e.CachedIsEnabled().is_ok_and(|b| b.as_bool()),
                focused: e.CachedHasKeyboardFocus().is_ok_and(|b| b.as_bool()),
                offscreen: e.CachedIsOffscreen().is_ok_and(|b| b.as_bool()),
                value,
            }
        }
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
