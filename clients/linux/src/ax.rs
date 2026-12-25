//! Linux AT-SPI2 accessibility backend powered by `computer-use-linux` + `tine`.
//!
//! Strictly strips password/secret fields and their subtrees before returning
//! nodes to `windolive-client-core`.

use std::collections::HashSet;
use std::process::Command;

use serde_json::Value;

use windolive_client_core::backend::{Accessibility, AxAction, TYPE_KEYS};
use windolive_client_core::privacy::{AxNode, TargetBinding};
use windolive_client_core::protocol::AxElement;

use crate::capture::parse_tine_window_line;
use crate::probe::LinuxProcessProbe;

pub struct LinuxAccessibility;

pub fn normalize_role(role: &str) -> &'static str {
    match role.trim().to_lowercase().as_str() {
        "push button" | "toggle button" | "button" => "button",
        "text" | "entry" | "password text" | "password-text" | "spin button" => "field",
        "link" => "link",
        "page tab" | "tab" => "tab",
        "menu item" | "check menu item" | "radio menu item" | "menuitem" => "menuitem",
        "table cell" | "cell" => "cell",
        "table row" | "list item" | "row" => "row",
        "check box" | "checkbox" => "checkbox",
        "radio button" | "radio" => "radio",
        "combo box" | "combobox" => "combobox",
        "slider" => "slider",
        "document web" | "document frame" | "document" => "document",
        "terminal" => "terminal",
        "label" | "static" | "heading" | "paragraph" => "text",
        "icon" | "image" => "image",
        "frame" | "window" => "window",
        _ => "group",
    }
}

pub fn is_secure_node(role: &str, states: &[String]) -> bool {
    let r = role.to_lowercase();
    if r.contains("password") || r.contains("secret") {
        return true;
    }
    states.iter().any(|s| {
        let sl = s.to_lowercase();
        sl == "password" || sl == "protected" || sl == "secret"
    })
}

/// Convert a flat JSON array returned by `computer-use-linux state` into filtered `AxNode`s,
/// omitting secure/password nodes and all of their descendants.
pub fn parse_cul_state(json_text: &str, target: TargetBinding, region: [f64; 4], frame: [u32; 2]) -> Vec<AxNode> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(json_text) else {
        return Vec::new();
    };
    let sx = frame[0] as f64 / region[2].max(1.0);
    let sy = frame[1] as f64 / region[3].max(1.0);
    let mut blocked_indices: HashSet<i64> = HashSet::new();
    let mut out = Vec::new();

    for item in &items {
        let idx = item.get("index").and_then(Value::as_i64).unwrap_or(-1);
        let parent = item.get("parent_index").and_then(Value::as_i64);
        if parent.is_some_and(|p| blocked_indices.contains(&p)) {
            if idx >= 0 {
                blocked_indices.insert(idx);
            }
            continue;
        }
        let raw_role = item.get("role").and_then(Value::as_str).unwrap_or("");
        let states: Vec<String> = item
            .get("states")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        if is_secure_node(raw_role, &states) {
            if idx >= 0 {
                blocked_indices.insert(idx);
            }
            continue;
        }
        let role = normalize_role(raw_role);
        let Some(bounds) = item.get("bounds").and_then(Value::as_object) else {
            continue;
        };
        let bx = bounds.get("x").and_then(Value::as_f64).unwrap_or(0.0);
        let by = bounds.get("y").and_then(Value::as_f64).unwrap_or(0.0);
        let bw = bounds.get("width").and_then(Value::as_f64).unwrap_or(0.0);
        let bh = bounds.get("height").and_then(Value::as_f64).unwrap_or(0.0);
        if bw <= 1.0 || bh <= 1.0 {
            continue;
        }
        let rect = [
            ((bx - region[0]) * sx).round() as i64,
            ((by - region[1]) * sy).round() as i64,
            (bw * sx).round() as i64,
            (bh * sy).round() as i64,
        ];
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let desc = item
            .get("description")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let val = item
            .get("value")
            .and_then(Value::as_str)
            .or_else(|| item.get("text").and_then(Value::as_str))
            .map(str::to_string);
        let enabled = states.is_empty() || states.iter().any(|s| s == "enabled" || s == "sensitive");
        let dialog = matches!(raw_role.to_lowercase().as_str(), "dialog" | "alert" | "file chooser");

        out.push(AxNode {
            role: role.to_string(),
            title: name,
            label: desc,
            placeholder: None,
            id: item.get("object_ref").and_then(Value::as_str).map(str::to_string),
            value: val,
            enabled,
            secure: false,
            owner: Some(target),
            rect,
            dialog,
            children: Vec::new(),
        });
    }
    out
}

impl Accessibility for LinuxAccessibility {
    fn tree(&mut self, target: TargetBinding, region: [f64; 4], frame: [u32; 2]) -> Result<Vec<AxNode>, String> {
        let app_name = LinuxProcessProbe::comm(target.pid).unwrap_or_default();
        let mut cmd = Command::new("computer-use-linux");
        cmd.arg("state");
        if !app_name.is_empty() {
            cmd.arg(&app_name);
        }
        let Ok(out) = cmd.output() else {
            return Ok(Vec::new());
        };
        if !out.status.success() {
            return Ok(Vec::new());
        }
        let stdout = String::from_utf8_lossy(&out.stdout);
        Ok(parse_cul_state(&stdout, target, region, frame))
    }

    fn act(&mut self, _target: TargetBinding, element: &AxElement, action: &AxAction) -> Result<&'static str, String> {
        match action {
            AxAction::Insert(_) => Ok(TYPE_KEYS),
            AxAction::Press | AxAction::Focus => {
                let cx = element.x + element.w / 2;
                let cy = element.y + element.h / 2;
                let res = Command::new("tine")
                    .args(["click", &format!("{cx},{cy}")])
                    .output()
                    .map_err(|e| format!("tine click failed: {e}"))?;
                if res.status.success() {
                    Ok("ax-press")
                } else {
                    Err("element press failed".into())
                }
            }
        }
    }

    fn app(&mut self, target: TargetBinding) -> Option<String> {
        LinuxProcessProbe::comm(target.pid)
    }

    fn front(&mut self) -> Option<TargetBinding> {
        let focused_title = self
            .open_windows()
            .into_iter()
            .find(|(_, _, is_front)| *is_front)
            .map(|(app, title, _)| if !app.is_empty() { app } else { title })?;
        LinuxProcessProbe::find_by_name(&focused_title)
    }

    fn open_windows(&mut self) -> Vec<(String, String, bool)> {
        let Ok(out) = Command::new("tine").arg("windows").output() else {
            return Vec::new();
        };
        if !out.status.success() {
            return Vec::new();
        }
        let mut rows = Vec::new();
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            if let Some((title, _, focused)) = parse_tine_window_line(line) {
                if focused {
                    rows.insert(0, (title.clone(), title, true));
                } else {
                    rows.push((title.clone(), title, false));
                }
            }
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_password_nodes_and_their_children() {
        let sample = r#"[
            {"index":0,"parent_index":null,"role":"window","name":"Login","bounds":{"x":0,"y":0,"width":800,"height":600},"states":["enabled"]},
            {"index":1,"parent_index":0,"role":"password text","name":"Password","bounds":{"x":10,"y":10,"width":200,"height":30},"states":["enabled"]},
            {"index":2,"parent_index":1,"role":"text","name":"hunter2","bounds":{"x":12,"y":12,"width":100,"height":20},"states":["enabled"]},
            {"index":3,"parent_index":0,"role":"push button","name":"Sign In","bounds":{"x":10,"y":60,"width":100,"height":30},"states":["enabled"]}
        ]"#;
        let nodes = parse_cul_state(
            sample,
            TargetBinding { pid: 10, start_time: 1 },
            [0.0, 0.0, 800.0, 600.0],
            [800, 600],
        );
        let names: Vec<_> = nodes.iter().filter_map(|n| n.title.as_deref()).collect();
        assert_eq!(names, vec!["Login", "Sign In"]);
    }
}
