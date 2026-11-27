//! xrandr (X11 and XWayland).
#![cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]

use std::process::Command;

use super::*;

pub struct Monitor {
    /// The xrandr output name (`DP-1`).
    pub name: String,
    pub display: Display,
}

/// Connected outputs that have a geometry (`2560x1440+0+0`), with their modes.
pub fn list(scale: u32) -> Vec<Monitor> {
    let Ok(out) = Command::new("xrandr").arg("--query").output() else {
        return Vec::new();
    };
    parse(&String::from_utf8_lossy(&out.stdout), scale)
}

pub(super) fn parse(text: &str, scale: u32) -> Vec<Monitor> {
    let mut monitors: Vec<Monitor> = Vec::new();
    // Whether the output being read is one we keep (its mode lines follow it).
    let mut keep = false;
    for line in text.lines() {
        if !line.starts_with([' ', '\t']) {
            keep = false;
            if !line.contains(" connected") {
                continue;
            }
            let geom = line.split_whitespace().find(|t| {
                t.contains('x') && t.matches('+').count() == 2 && t.as_bytes()[0].is_ascii_digit()
            });
            let parsed = (|| {
                let (size, pos) = geom?.split_once('+')?;
                let (w, h) = size.split_once('x')?;
                let (x, y) = pos.split_once('+')?;
                Some(Display {
                    x: x.parse().ok()?,
                    y: y.parse().ok()?,
                    width: w.parse().ok()?,
                    height: h.parse().ok()?,
                    scale,
                    primary: line.contains(" primary"),
                    modes: Vec::new(),
                })
            })();
            if let (Some(display), Some(name)) = (parsed, line.split_whitespace().next()) {
                monitors.push(Monitor {
                    name: name.to_owned(),
                    display,
                });
                keep = true;
            }
        } else if keep
            && let Some(m) = monitors.last_mut()
            && let Some(tok) = line.split_whitespace().next()
            && let Some((w, h)) = tok.split_once('x')
            && let (Ok(w), Ok(h)) = (w.parse(), h.trim_end_matches('i').parse())
        {
            m.display.modes.push((w, h));
        }
    }
    // Some setups mark no output primary; the first one counts then.
    if !monitors.iter().any(|m| m.display.primary)
        && let Some(m) = monitors.first_mut()
    {
        m.display.primary = true;
    }
    for m in &mut monitors {
        m.display.modes = tidy(std::mem::take(&mut m.display.modes));
    }
    monitors
}

pub fn set(
    monitors: &[Monitor],
    index: usize,
    mode: Option<(u32, u32)>,
    primary: bool,
) -> Result<()> {
    let mut args = vec!["--output".to_owned(), monitors[index].name.clone()];
    if let Some((w, h)) = mode {
        args.extend(["--mode".to_owned(), format!("{w}x{h}")]);
    }
    if primary {
        args.push("--primary".into());
    }
    let out = Command::new("xrandr")
        .args(&args)
        .output()
        .map_err(|e| Error::Os(format!("cannot run xrandr: {e}")))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(Error::Os(
            String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xrandr_output_gives_geometry_and_modes() {
        let text = "Screen 0: minimum 320 x 200, current 4480 x 1440, maximum 16384 x 16384
DP-1 connected primary 2560x1440+0+0 (normal left) 597mm x 336mm
   2560x1440     59.95*+
   1920x1080     60.00 +  50.00
   1920x1080i    60.00
eDP-1 connected 1920x1080+2560+0 (normal left) 344mm x 193mm
   1920x1080     60.00*+
   1280x720      60.00
HDMI-1 disconnected (normal left)
DP-2 connected (normal left)
   1024x768      60.00
";
        let m = parse(text, 100);
        assert_eq!(m.len(), 2);
        assert_eq!((m[0].name.as_str(), m[0].display.primary), ("DP-1", true));
        assert_eq!(m[0].display.modes, [(2560, 1440), (1920, 1080)]);
        assert_eq!((m[1].display.x, m[1].display.modes.len()), (2560, 2));
    }

    #[test]
    fn first_output_is_primary_when_none_is() {
        let m = parse(
            "A connected 100x100+0+0\n   100x100 60.00\nB connected 100x100+100+0\n",
            100,
        );
        assert_eq!(
            m.iter().map(|m| m.display.primary).collect::<Vec<_>>(),
            [true, false]
        );
    }
}
