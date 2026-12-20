//! FORK PATCH: #7 (see `PATCHES.md`). Focus an app window after a tray
//! menu click when the panel cannot supply an XDG activation token.

use gtk4::{self as gtk, prelude::*};
use serde_json::Value;

use crate::hyprland_global::{send, socket};

fn select_client_address(clients_json: &str, pid: u32, title: Option<&str>) -> Option<String> {
    let clients: Vec<Value> = serde_json::from_str(clients_json).ok()?;
    let title = title.filter(|title| !title.is_empty());
    for client in &clients {
        if client["pid"].as_u64() != Some(u64::from(pid))
            || client["mapped"].as_bool() != Some(true)
        {
            continue;
        }
        let Some(address) = client["address"].as_str().filter(|address| {
            address.strip_prefix("0x").is_some_and(|hex| {
                !hex.is_empty() && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
        }) else {
            continue;
        };
        match title {
            Some(expected) if client["title"].as_str() == Some(expected) => {
                return Some(address.to_owned());
            }
            Some(_) => {}
            None => return Some(address.to_owned()),
        }
    }
    None
}

pub(crate) fn available() -> bool {
    socket().is_some()
}

pub(crate) fn focus_window(window: &gtk::Window) -> bool {
    focus_window_title(window.title().as_deref())
}

fn focus_window_title(title: Option<&str>) -> bool {
    let Some(socket) = socket() else {
        return false;
    };
    let Some(address) = send(&socket, "j/clients")
        .and_then(|json| select_client_address(&json, std::process::id(), title))
    else {
        return false;
    };
    let Some(answer) = send(&socket, &format!("/dispatch focuswindow address:{address}")) else {
        return false;
    };
    // Hyprland sessions using Lua config expect a Lua dispatcher expression.
    answer.trim() == "ok"
        || send(
            &socket,
            &format!(r#"/dispatch hl.dsp.focus({{ window = "address:{address}" }})"#),
        )
        .is_some_and(|answer| answer.trim() == "ok")
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLIENTS: &str = r#"[
        {"pid": 42, "mapped": true, "title": "ShareX", "address": "0xabc"},
        {"pid": 42, "mapped": true, "title": "Tool dialog", "address": "0xDef"}
    ]"#;

    #[test]
    fn prefers_the_exact_title_for_the_same_pid() {
        assert_eq!(
            select_client_address(CLIENTS, 42, Some("Tool dialog")).as_deref(),
            Some("0xDef"),
        );
    }

    #[test]
    fn returns_none_for_unmatched_non_empty_title() {
        for title in [Some("tool dialog"), Some("Renamed"), Some("Settings")] {
            assert_eq!(select_client_address(CLIENTS, 42, title), None);
        }
    }

    #[test]
    fn falls_back_to_the_first_mapped_client_of_the_pid() {
        for title in [None, Some("")] {
            assert_eq!(
                select_client_address(CLIENTS, 42, title).as_deref(),
                Some("0xabc"),
            );
        }
    }

    #[test]
    fn ignores_unmapped_clients_and_other_processes() {
        let json = r#"[
            {"pid": 42, "mapped": false, "title": "Tool dialog", "address": "0x111"},
            {"pid": 43, "mapped": true, "title": "Tool dialog", "address": "0x222"},
            {"pid": 42, "mapped": true, "title": "ShareX", "address": "0xabc"}
        ]"#;
        assert_eq!(select_client_address(json, 42, Some("Tool dialog")), None);
        assert_eq!(
            select_client_address(json, 42, Some("ShareX")).as_deref(),
            Some("0xabc"),
        );
        assert_eq!(
            select_client_address(json, 42, None).as_deref(),
            Some("0xabc"),
        );
        assert_eq!(select_client_address(json, 44, None), None);
    }

    #[test]
    fn rejects_malformed_json_and_addresses() {
        assert_eq!(select_client_address("{}", 42, None), None);
        assert_eq!(select_client_address("[", 42, None), None);
        for address in ["", "abc", "0x", "0xzz", "0xabc ", "0xabc\n/dispatch"] {
            let json = serde_json::json!([{"pid": 42, "mapped": true, "address": address}]);
            assert_eq!(select_client_address(&json.to_string(), 42, None), None);
        }
    }

    #[test]
    fn off_hyprland_focus_is_a_no_op() {
        if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none() {
            assert!(!available());
            assert!(!focus_window_title(Some("ShareX")));
        }
    }
}
