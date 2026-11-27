//! UI Automation data shaping with no Win32 types: the compact tree, element matching, and the
//! walks over them (generic in the element type, so tests use fakes).

// why: only the Windows COM code and the tests walk trees
#![cfg_attr(not(windows), allow(dead_code))]

use serde::Serialize;

/// Properties of one UI element.
#[derive(Clone, Default, Debug)]
pub struct Props {
    pub role: String,
    pub name: String,
    pub id: String,
    pub class: String,
    pub rect: (i32, i32, i32, i32), // x, y, width, height
    pub enabled: bool,
    pub focused: bool,
    pub offscreen: bool,
    pub value: Option<String>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// One tree node; serializes to the compact JSON `/ui/tree` serves (empty strings and false
/// flags are left out, `truncated` is set on the root only).
#[derive(Serialize, Default, Debug)]
#[cfg_attr(test, derive(serde::Deserialize), serde(default))]
pub struct Node {
    pub role: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub class: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    #[serde(skip_serializing_if = "is_false")]
    pub enabled: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub focused: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub offscreen: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Node>,
    #[serde(skip_serializing_if = "is_false")]
    pub truncated: bool,
}

impl From<Props> for Node {
    fn from(p: Props) -> Node {
        Node {
            role: p.role,
            name: p.name,
            id: p.id,
            class: p.class,
            x: p.rect.0,
            y: p.rect.1,
            width: p.rect.2,
            height: p.rect.3,
            enabled: p.enabled,
            focused: p.focused,
            offscreen: p.offscreen,
            value: p.value.filter(|v| !v.is_empty()),
            ..Node::default()
        }
    }
}

/// UIA control type id (50000..) to its name.
pub fn role_name(id: i32) -> String {
    const NAMES: [&str; 41] = [
        "Button",
        "Calendar",
        "CheckBox",
        "ComboBox",
        "Edit",
        "Hyperlink",
        "Image",
        "ListItem",
        "List",
        "Menu",
        "MenuBar",
        "MenuItem",
        "ProgressBar",
        "RadioButton",
        "ScrollBar",
        "Slider",
        "Spinner",
        "StatusBar",
        "Tab",
        "TabItem",
        "Text",
        "ToolBar",
        "ToolTip",
        "Tree",
        "TreeItem",
        "Custom",
        "Group",
        "Thumb",
        "DataGrid",
        "DataItem",
        "Document",
        "SplitButton",
        "Window",
        "Pane",
        "Header",
        "HeaderItem",
        "Table",
        "TitleBar",
        "Separator",
        "SemanticZoom",
        "AppBar",
    ];
    usize::try_from(id - 50000)
        .ok()
        .and_then(|i| NAMES.get(i))
        .map_or_else(|| format!("Unknown{id}"), |s| s.to_string())
}

/// Roles whose value is worth reading in a tree dump.
pub fn has_value(role: &str) -> bool {
    matches!(
        role,
        "Edit" | "ComboBox" | "Document" | "Spinner" | "Slider"
    )
}

/// Depth-first tree from `root`, at most `max_depth` levels and `max_nodes` nodes.
pub fn build_tree<E>(
    root: &E,
    props: &dyn Fn(&E) -> Props,
    kids: &dyn Fn(&E) -> Vec<E>,
    max_depth: u32,
    max_nodes: usize,
) -> Node {
    let mut budget = max_nodes.saturating_sub(1);
    let mut truncated = false;
    let mut node = grow(root, props, kids, 0, max_depth, &mut budget, &mut truncated);
    node.truncated = truncated;
    node
}

fn grow<E>(
    e: &E,
    props: &dyn Fn(&E) -> Props,
    kids: &dyn Fn(&E) -> Vec<E>,
    depth: u32,
    max_depth: u32,
    budget: &mut usize,
    truncated: &mut bool,
) -> Node {
    let mut node = Node::from(props(e));
    if depth >= max_depth {
        return node;
    }
    for k in kids(e) {
        if *budget == 0 {
            *truncated = true;
            break;
        }
        *budget -= 1;
        node.children.push(grow(
            &k,
            props,
            kids,
            depth + 1,
            max_depth,
            budget,
            truncated,
        ));
    }
    node
}

/// Fields an element must match: name exact (case-insensitive), role, id.
#[derive(Default, Debug)]
pub struct Query {
    pub name: Option<String>,
    pub role: Option<String>,
    pub id: Option<String>,
}

impl Query {
    /// Whether `p` satisfies every field that is set.
    pub fn matches(&self, p: &Props) -> bool {
        self.name
            .as_ref()
            .is_none_or(|n| n.eq_ignore_ascii_case(&p.name))
            && self
                .role
                .as_ref()
                .is_none_or(|r| r.eq_ignore_ascii_case(&p.role))
            && self.id.as_ref().is_none_or(|i| *i == p.id)
    }
}

/// A named element offered when a query matches nothing.
#[derive(Serialize, Debug, PartialEq)]
pub struct Candidate {
    pub role: String,
    pub name: String,
    pub id: String,
}

const MAX_CANDIDATES: usize = 20;
const MAX_SCAN: usize = 5000;

/// The `nth` descendant (depth-first, root excluded) matching `q`, or up to 20 candidates.
pub fn find_nth<E>(
    root: &E,
    props: &dyn Fn(&E) -> Props,
    kids: &dyn Fn(&E) -> Vec<E>,
    q: &Query,
    nth: usize,
) -> Result<(E, Props), Vec<Candidate>> {
    let mut seen = 0;
    let mut hits = 0;
    let mut cands = Vec::new();
    let mut stack: Vec<E> = kids(root).into_iter().rev().collect();
    while let Some(e) = stack.pop() {
        seen += 1;
        if seen > MAX_SCAN {
            break;
        }
        let p = props(&e);
        if q.matches(&p) {
            if hits == nth {
                return Ok((e, p));
            }
            hits += 1;
        }
        if cands.len() < MAX_CANDIDATES && (!p.name.is_empty() || !p.id.is_empty()) {
            cands.push(Candidate {
                role: p.role,
                name: p.name,
                id: p.id,
            });
        }
        stack.extend(kids(&e).into_iter().rev());
    }
    Err(cands)
}

#[cfg(test)]
#[path = "shape_tests.rs"]
mod tests;
