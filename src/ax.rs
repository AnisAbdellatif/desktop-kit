//! Thin safe wrapper over the macOS Accessibility C API (`AXUIElement`), plus the pixel scale
//! shared by `window` and `uia`. Every element is a retained `CFType`, released on drop.

// the element getters serve `uia`; without that feature only `window` uses a part of them
#![cfg_attr(not(feature = "uia"), allow(dead_code))]

use std::ffi::c_void;

use core_foundation::array::CFArray;
use core_foundation::base::{CFType, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringRef};
use core_graphics::display::{CGDisplayBounds, CGDisplayPixelsWide, CGMainDisplayID};
use core_graphics::geometry::{CGPoint, CGSize};

use crate::{Error, Result, error};

type Raw = *const c_void;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXUIElementCreateApplication(pid: i32) -> Raw;
    fn AXUIElementCreateSystemWide() -> Raw;
    fn AXUIElementCopyAttributeValue(e: Raw, attr: CFStringRef, out: *mut Raw) -> i32;
    fn AXUIElementSetAttributeValue(e: Raw, attr: CFStringRef, v: Raw) -> i32;
    fn AXUIElementIsAttributeSettable(e: Raw, attr: CFStringRef, out: *mut u8) -> i32;
    fn AXUIElementPerformAction(e: Raw, action: CFStringRef) -> i32;
    fn AXUIElementSetMessagingTimeout(e: Raw, secs: f32) -> i32;
    fn AXUIElementGetPid(e: Raw, pid: *mut i32) -> i32;
    fn AXValueGetValue(v: Raw, ty: u32, out: *mut c_void) -> u8;
    fn AXValueCreate(ty: u32, v: *const c_void) -> Raw;
    // private but stable for a decade: AX window -> CGWindowID
    fn _AXUIElementGetWindow(e: Raw, id: *mut u32) -> i32;
}

const K_AX_VALUE_CGPOINT: u32 = 1;
const K_AX_VALUE_CGSIZE: u32 = 2;
const TIMEOUT_SECS: f32 = 2.0;

const NOT_TRUSTED: &str = "Accessibility permission missing: grant it to this program in System Settings > Privacy & Security > Accessibility";

/// `Ok` when this process may use the Accessibility API.
pub(crate) fn trusted() -> Result<()> {
    if unsafe { AXIsProcessTrusted() } != 0 {
        Ok(())
    } else {
        Err(Error::Os(NOT_TRUSTED.into()))
    }
}

/// Physical pixels per point of the main display from its two widths.
pub(crate) fn scale_of(pixels_wide: f64, points_wide: f64) -> f64 {
    if points_wide > 0.0 && pixels_wide > 0.0 {
        pixels_wide / points_wide
    } else {
        1.0
    }
}

// shortcut: main display only; windows on other displays use the main display's scale.
pub(crate) fn backing_scale() -> f64 {
    unsafe {
        let d = CGMainDisplayID();
        scale_of(CGDisplayPixelsWide(d) as f64, CGDisplayBounds(d).size.width)
    }
}

/// Points to physical pixels.
pub(crate) fn px(points: f64, scale: f64) -> i32 {
    (points * scale).round() as i32
}

/// An `AXUIElement`.
#[derive(Clone)]
pub(crate) struct El(CFType);

fn timed(r: Raw) -> El {
    // SAFETY: the Create functions return a +1 reference (or null, handled by the callers' reads)
    unsafe { AXUIElementSetMessagingTimeout(r, TIMEOUT_SECS) };
    El(unsafe { CFType::wrap_under_create_rule(r) })
}

impl El {
    pub fn app(pid: i32) -> El {
        timed(unsafe { AXUIElementCreateApplication(pid) })
    }

    pub fn system_wide() -> El {
        let e = timed(unsafe { AXUIElementCreateSystemWide() });
        // the global timeout: elements of apps we never named an application element for
        // SAFETY: `e` is a live system-wide element
        unsafe { AXUIElementSetMessagingTimeout(e.raw(), TIMEOUT_SECS) };
        e
    }

    fn raw(&self) -> Raw {
        self.0.as_CFTypeRef()
    }

    fn attr(&self, name: &str) -> Option<CFType> {
        let key = CFString::new(name);
        let mut out: Raw = std::ptr::null();
        let rc = unsafe {
            AXUIElementCopyAttributeValue(self.raw(), key.as_concrete_TypeRef(), &mut out)
        };
        (rc == 0 && !out.is_null()).then(|| unsafe { CFType::wrap_under_create_rule(out) })
    }

    pub fn string(&self, name: &str) -> Option<String> {
        Some(self.attr(name)?.downcast::<CFString>()?.to_string())
    }

    pub fn bool(&self, name: &str) -> Option<bool> {
        Some(self.attr(name)?.downcast::<CFBoolean>()?.into())
    }

    /// The attribute rendered as text: strings, numbers and booleans.
    pub fn text(&self, name: &str) -> Option<String> {
        let v = self.attr(name)?;
        if let Some(s) = v.downcast::<CFString>() {
            Some(s.to_string())
        } else if let Some(b) = v.downcast::<CFBoolean>() {
            Some(bool::from(b).to_string())
        } else {
            let n = v.downcast::<CFNumber>()?;
            n.to_i64()
                .map(|i| i.to_string())
                .or_else(|| n.to_f64().map(|f| f.to_string()))
        }
    }

    pub fn element(&self, name: &str) -> Option<El> {
        let v = self.attr(name)?;
        (v.type_of() == El::type_id()).then_some(El(v))
    }

    pub fn elements(&self, name: &str) -> Vec<El> {
        let Some(arr) = self.attr(name).and_then(|v| v.downcast_into::<CFArray>()) else {
            return Vec::new();
        };
        arr.get_all_values()
            .into_iter()
            // SAFETY: array elements are CF objects; we retain our own reference
            .map(|v| unsafe { CFType::wrap_under_get_rule(v) })
            .filter(|v| v.type_of() == El::type_id())
            .map(El)
            .collect()
    }

    fn type_id() -> core_foundation::base::CFTypeID {
        unsafe extern "C" {
            fn AXUIElementGetTypeID() -> core_foundation::base::CFTypeID;
        }
        unsafe { AXUIElementGetTypeID() }
    }

    fn value<T: Default>(&self, name: &str, ty: u32) -> Option<T> {
        let v = self.attr(name)?;
        let mut out = T::default();
        let ok = unsafe { AXValueGetValue(v.as_CFTypeRef(), ty, (&mut out as *mut T).cast()) };
        (ok != 0).then_some(out)
    }

    /// AXPosition in points.
    pub fn point(&self, name: &str) -> Option<(f64, f64)> {
        let p: CGPoint = self.value(name, K_AX_VALUE_CGPOINT)?;
        Some((p.x, p.y))
    }

    /// AXSize in points.
    pub fn size(&self, name: &str) -> Option<(f64, f64)> {
        let s: CGSize = self.value(name, K_AX_VALUE_CGSIZE)?;
        Some((s.width, s.height))
    }

    pub fn settable(&self, name: &str) -> bool {
        let key = CFString::new(name);
        let mut ok = 0u8;
        let rc = unsafe {
            AXUIElementIsAttributeSettable(self.raw(), key.as_concrete_TypeRef(), &mut ok)
        };
        rc == 0 && ok != 0
    }

    pub fn set(&self, name: &str, v: &CFType) -> Result<()> {
        let key = CFString::new(name);
        let rc = unsafe {
            AXUIElementSetAttributeValue(self.raw(), key.as_concrete_TypeRef(), v.as_CFTypeRef())
        };
        code(&format!("set {name}"), rc)
    }

    /// Sets AXPosition and AXSize (points).
    pub fn set_frame(&self, (x, y): (f64, f64), (w, h): (f64, f64)) -> Result<()> {
        let pos = CGPoint { x, y };
        let size = CGSize {
            width: w,
            height: h,
        };
        let make = |ty: u32, v: *const c_void| {
            let raw = unsafe { AXValueCreate(ty, v) };
            (!raw.is_null())
                .then(|| unsafe { CFType::wrap_under_create_rule(raw) })
                .ok_or_else(|| error::os("AXValueCreate", "failed"))
        };
        // size first: a window that grows past the screen edge is clamped when moved first
        self.set(
            "AXSize",
            &make(K_AX_VALUE_CGSIZE, (&size as *const CGSize).cast())?,
        )?;
        self.set(
            "AXPosition",
            &make(K_AX_VALUE_CGPOINT, (&pos as *const CGPoint).cast())?,
        )?;
        self.set(
            "AXSize",
            &make(K_AX_VALUE_CGSIZE, (&size as *const CGSize).cast())?,
        )
    }

    pub fn set_bool(&self, name: &str, v: bool) -> Result<()> {
        self.set(name, &CFBoolean::from(v).as_CFType())
    }

    pub fn set_string(&self, name: &str, v: &str) -> Result<()> {
        self.set(name, &CFString::new(v).as_CFType())
    }

    pub fn perform(&self, action: &str) -> Result<()> {
        let a = CFString::new(action);
        code(action, unsafe {
            AXUIElementPerformAction(self.raw(), a.as_concrete_TypeRef())
        })
    }

    pub fn pid(&self) -> Option<i32> {
        let mut pid = 0;
        (unsafe { AXUIElementGetPid(self.raw(), &mut pid) } == 0).then_some(pid)
    }

    /// The CGWindowID of an AX window.
    pub fn window_id(&self) -> Option<u32> {
        let mut id = 0u32;
        (unsafe { _AXUIElementGetWindow(self.raw(), &mut id) } == 0).then_some(id)
    }
}

fn code(what: &str, rc: i32) -> Result<()> {
    match rc {
        0 => Ok(()),
        -25211 => Err(Error::Os(NOT_TRUSTED.into())),
        rc => Err(error::os(what, format!("AX error {rc}"))),
    }
}

/// The pid of the application that has keyboard focus.
pub(crate) fn focused_pid() -> Option<i32> {
    El::system_wide().element("AXFocusedApplication")?.pid()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaling() {
        assert_eq!(scale_of(3024.0, 1512.0), 2.0);
        assert_eq!(scale_of(0.0, 1512.0), 1.0);
        assert_eq!(scale_of(1920.0, 0.0), 1.0);
        assert_eq!(px(100.5, 2.0), 201);
        assert_eq!(px(-10.0, 1.5), -15);
    }
}
