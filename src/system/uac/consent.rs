//! The UAC consent dialog as data: session state from the desktop, and the dialog's fields
//! from its UI Automation tree. No Win32 types, so tests run anywhere.

// why: only the Windows prompt code and the tests use `parse` and the button ids
#![cfg_attr(not(windows), allow(dead_code))]

use serde::Serialize;

use crate::uia::Node;

// Windows 11 consent.exe ("Credential Dialog Xaml Host"), read off the VM's UIA tree: stable
// AutomationIds, language independent. The expanded details add `ExpandedTextLine` ("Program location: ...").
pub(super) const ALLOW_ID: &str = "OkButton";
pub(super) const DENY_ID: &str = "CancelButton";
const PROGRAM_ID: &str = "ProgramName";
const PUBLISHER_ID: &str = "PublisherNameLine";
const FILE_ID: &str = "ExpandedTextLine";

/// "uac" while a consent dialog is up; "locked" on the secure desktop without one or while the
/// lock screen app (LockApp.exe, which still runs on the Default desktop) is in front; else "active".
pub fn session_state(desktop: &str, consent: bool, lock_app: bool) -> &'static str {
    if consent {
        "uac"
    } else if desktop == "Winlogon" || lock_app {
        "locked"
    } else {
        "active"
    }
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Button {
    pub name: String,
    pub id: String,
}

/// What the consent dialog shows.
#[derive(Serialize, Debug)]
pub struct Consent {
    pub program: String,
    pub publisher: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// "consent" (Yes / No) or "credentials" (a user name / password box).
    pub prompt_kind: &'static str,
    pub buttons: Vec<Button>,
    /// Every Text name in the dialog, in tree order, for versions whose AutomationIds differ.
    pub texts: Vec<String>,
}

fn walk<'a>(n: &'a Node, out: &mut Vec<&'a Node>) {
    out.push(n);
    for k in &n.children {
        walk(k, out);
    }
}

pub(super) fn parse(tree: &Node) -> Consent {
    let mut nodes = Vec::new();
    walk(tree, &mut nodes);
    let by_id = |id: &str| nodes.iter().find(|n| n.id == id).map(|n| n.name.clone());
    let role = |r: &'static str| nodes.iter().filter(move |n| n.role == r);
    Consent {
        program: by_id(PROGRAM_ID).unwrap_or_default(),
        publisher: by_id(PUBLISHER_ID).unwrap_or_default(),
        file: by_id(FILE_ID),
        prompt_kind: if role("Edit").next().is_some() {
            "credentials"
        } else {
            "consent"
        },
        buttons: role("Button")
            .map(|n| Button {
                name: n.name.clone(),
                id: n.id.clone(),
            })
            .collect(),
        texts: role("Text")
            .map(|n| n.name.clone())
            .filter(|t| !t.is_empty())
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(json: &str) -> Node {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn session_state_follows_desktop_and_consent_window() {
        assert_eq!(session_state("Default", false, false), "active");
        assert_eq!(session_state("Default", false, true), "locked");
        assert_eq!(session_state("Winlogon", false, false), "locked");
        assert_eq!(session_state("Winlogon", true, false), "uac");
        assert_eq!(session_state("", false, false), "active");
    }

    #[test]
    fn parses_the_collapsed_dialog() {
        let c = parse(&fixture(include_str!(
            "../../../tests/fixtures/consent_tree.json"
        )));
        assert_eq!(c.program, "Windows Command Processor");
        assert_eq!(c.publisher, "Verified publisher: Microsoft Windows");
        assert_eq!((c.file, c.prompt_kind), (None, "consent"));
        let ids: Vec<_> = c
            .buttons
            .iter()
            .map(|b| (b.name.as_str(), b.id.as_str()))
            .collect();
        assert_eq!(
            ids,
            [("Close", "CloseButton"), ("Yes", ALLOW_ID), ("No", DENY_ID)]
        );
        assert!(c.texts.contains(
            &"Do you want to allow this app to make changes to your device?".to_string()
        ));
    }

    #[test]
    fn parses_the_expanded_dialog_with_the_file_path() {
        let c = parse(&fixture(include_str!(
            "../../../tests/fixtures/consent_tree_expanded.json"
        )));
        assert_eq!(
            c.file.as_deref(),
            Some(r#"Program location: "C:\Windows\system32\cmd.exe""#)
        );
        assert_eq!(c.program, "Windows Command Processor");
    }

    #[test]
    fn an_edit_box_means_credentials() {
        let tree =
            fixture(r#"{"role": "Window", "children": [{"role": "Edit", "name": "Password"}]}"#);
        assert_eq!(parse(&tree).prompt_kind, "credentials");
    }
}
