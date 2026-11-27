use super::*;

// fake element: (name, role, children)
struct F(&'static str, &'static str, Vec<F>);

fn props(e: &&F) -> Props {
    Props {
        name: e.0.into(),
        role: e.1.into(),
        enabled: true,
        ..Props::default()
    }
}
fn kids<'a>(e: &&'a F) -> Vec<&'a F> {
    e.2.iter().collect()
}

fn sample() -> F {
    F(
        "win",
        "Window",
        vec![
            F("File", "MenuItem", vec![F("Save", "MenuItem", vec![])]),
            F("", "Edit", vec![]),
            F("Save", "Button", vec![]),
            F("Save", "Button", vec![]),
        ],
    )
}

#[test]
fn tree_json_omits_empty_strings_and_false_booleans() {
    let s = sample();
    let t = build_tree(&&s, &props, &kids, 8, 400);
    let j = serde_json::to_value(&t).unwrap();
    assert_eq!(j["role"], "Window");
    assert!(j.get("truncated").is_none() && j.get("id").is_none() && j.get("focused").is_none());
    assert_eq!(j["enabled"], true);
    let edit = &j["children"][1];
    assert!(edit.get("name").is_none() && edit.get("children").is_none());
}

#[test]
fn tree_respects_depth_and_node_budget() {
    let s = sample();
    let shallow = build_tree(&&s, &props, &kids, 1, 400);
    assert!(shallow.children.iter().all(|c| c.children.is_empty()));
    let capped = build_tree(&&s, &props, &kids, 8, 3);
    // depth-first: root, File, Save use up the budget of 3
    assert_eq!(
        (capped.children.len(), capped.children[0].children.len()),
        (1, 1)
    );
    assert!(capped.truncated);
    assert!(!build_tree(&&s, &props, &kids, 8, 400).truncated);
}

#[test]
fn find_nth_matches_all_fields_case_insensitively() {
    let s = sample();
    let q = Query {
        name: Some("SAVE".into()),
        role: Some("button".into()),
        id: None,
    };
    assert!(find_nth(&&s, &props, &kids, &q, 0).is_ok());
    assert!(find_nth(&&s, &props, &kids, &q, 1).is_ok());
    assert!(find_nth(&&s, &props, &kids, &q, 2).is_err());
    let any = Query {
        name: Some("save".into()),
        ..Query::default()
    };
    let (_, p) = find_nth(&&s, &props, &kids, &any, 0).unwrap();
    assert_eq!(p.role, "MenuItem"); // depth-first: the menu item comes first
}

#[test]
fn find_nth_lists_candidates_when_nothing_matches() {
    let s = sample();
    let q = Query {
        name: Some("nope".into()),
        ..Query::default()
    };
    let cands = find_nth(&&s, &props, &kids, &q, 0).err().unwrap();
    assert_eq!(cands.len(), 4);
    assert_eq!(
        cands[0],
        Candidate {
            role: "MenuItem".into(),
            name: "File".into(),
            id: String::new()
        }
    );
}

#[test]
fn role_names_cover_the_known_range() {
    assert_eq!(role_name(50000), "Button");
    assert_eq!(role_name(50004), "Edit");
    assert_eq!(role_name(50040), "AppBar");
    assert_eq!(role_name(49999), "Unknown49999");
    assert_eq!(role_name(50041), "Unknown50041");
}
