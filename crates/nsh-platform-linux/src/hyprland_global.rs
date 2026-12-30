//! FORK PATCH: #3 (see `PATCHES.md`). Hyprland's side of global shortcuts.
//!
//! `xdg-desktop-portal-hyprland` accepts the portal's `BindShortcuts` and
//! fires `Activated`, but binds no key itself: Hyprland runs the
//! `global` dispatcher only for keys the user bound to it, with
//! `bind = CTRL SHIFT, Print, global, <app id>:<shortcut id>` in the
//! config. An app that registers a shortcut would otherwise never hear it
//! until the user wrote that line by hand. This module writes it for the
//! app, over Hyprland's IPC socket, for the shortcuts the portal bound, and
//! takes it away again when the set changes or is cleared.
//!
//! Hyprland's own policy is respected: a chord another bind already holds is
//! not taken (the shortcut is reported as not registered, naming the owner
//! in the log), and a bind left behind by an earlier run of this app, found
//! by the marker in its description, is replaced.
//!
//! Hyprland 0.55+ is configured in Lua (`hl.bind`), earlier versions with
//! `keyword bindd`; both are tried. Off Hyprland nothing here does anything.

use std::{
    cell::RefCell,
    io::{Read, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    time::Duration,
};

use nsh_core::desktop::Shortcut;

/// Hyprland's modifier bits.
const SHIFT: u32 = 1;
const CTRL: u32 = 4;
const ALT: u32 = 8;
const SUPER: u32 = 64;

/// A bind this app made: removed with its chord.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Owned {
    lua: String,
    mods: String,
    key: String,
}

thread_local! {
    static OWNED: RefCell<Vec<Owned>> = const { RefCell::new(Vec::new()) };
}

/// The IPC socket of the running Hyprland, if this is one.
pub(super) fn socket() -> Option<PathBuf> {
    // FORK PATCH: #7
    let signature = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    let runtime = std::env::var("XDG_RUNTIME_DIR").ok()?;
    if signature.trim().is_empty() || runtime.trim().is_empty() {
        return None;
    }
    let path = PathBuf::from(runtime)
        .join("hypr")
        .join(signature)
        .join(".socket.sock");
    path.exists().then_some(path)
}

pub(super) fn send(socket: &PathBuf, request: &str) -> Option<String> {
    // FORK PATCH: #7
    let mut stream = UnixStream::connect(socket).ok()?;
    stream
        .set_read_timeout(Some(Duration::from_millis(500)))
        .ok()?;
    stream
        .set_write_timeout(Some(Duration::from_millis(500)))
        .ok()?;
    stream.write_all(request.as_bytes()).ok()?;
    let mut out = String::new();
    stream.read_to_string(&mut out).ok()?;
    Some(out)
}

fn ok(answer: Option<String>) -> bool {
    answer.is_some_and(|a| a.trim() == "ok")
}

/// The Hyprland modifier mask of `shortcut`.
fn modmask(shortcut: &Shortcut) -> u32 {
    [
        (shortcut.shift, SHIFT),
        (shortcut.ctrl, CTRL),
        (shortcut.alt, ALT),
        (shortcut.meta, SUPER),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .fold(0, |mask, (_, bit)| mask | bit)
}

/// The modifiers as `keyword bind` writes them (`CTRL SHIFT`).
fn mods_text(shortcut: &Shortcut) -> String {
    [
        (shortcut.ctrl, "CTRL"),
        (shortcut.shift, "SHIFT"),
        (shortcut.alt, "ALT"),
        (shortcut.meta, "SUPER"),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, name)| name)
    .collect::<Vec<_>>()
    .join(" ")
}

/// The key's X keysym name, as Hyprland writes keys (`Print`, `F9`, `k`).
fn key_text(shortcut: &Shortcut) -> Option<String> {
    crate::chrome::accelerator(&Shortcut::key(shortcut.key))
}

/// The chord for `hl.bind` (`CTRL + SHIFT + Print`).
fn lua_chord(shortcut: &Shortcut) -> Option<String> {
    let mods = mods_text(shortcut);
    let key = key_text(shortcut)?;
    Some(if mods.is_empty() {
        key
    } else {
        format!("{} + {key}", mods.replace(' ', " + "))
    })
}

fn lua_string(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .flat_map(|c| match c {
            '\\' | '"' => vec!['\\', c],
            c => vec![c],
        })
        .collect()
}

/// The marker closing the description of a bind this process made: the app
/// and the process, so a bind left by a process that is gone is known.
fn marker(app_id: &str) -> String {
    format!("[nsh:{app_id} pid={}]", std::process::id())
}

/// The app id and process of the marker closing `description`, if it has one.
fn marker_of(description: &str) -> Option<(&str, Option<u32>)> {
    let inner = description.strip_suffix(']')?.rsplit_once("[nsh:")?.1;
    match inner.rsplit_once(" pid=") {
        Some((app, pid)) => Some((app, pid.parse().ok())),
        None => Some((inner, None)),
    }
}

/// Whether the bind described by `description` was left by an earlier run of
/// `app_id`, or by a process that no longer exists.
fn left_behind(description: &str, app_id: &str) -> bool {
    match marker_of(description) {
        Some((app, pid)) => {
            app == app_id
                || pid.is_some_and(|pid| !std::path::Path::new(&format!("/proc/{pid}")).exists())
        }
        None => false,
    }
}

/// A bind of the running Hyprland, from `j/binds`.
#[derive(Debug, PartialEq, Eq)]
struct Bind {
    modmask: u32,
    key: String,
    description: String,
}

fn parse_binds(json: &str) -> Vec<Bind> {
    let Ok(serde_json::Value::Array(list)) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|b| {
            Some(Bind {
                modmask: u32::try_from(b.get("modmask")?.as_u64()?).ok()?,
                key: b.get("key")?.as_str()?.to_owned(),
                description: b
                    .get("description")
                    .and_then(|d| d.as_str())
                    .unwrap_or_default()
                    .to_owned(),
            })
        })
        .collect()
}

/// How the chord stands among Hyprland's binds.
#[derive(Debug, PartialEq, Eq)]
enum Chord {
    Free,
    /// A bind of an earlier run of this app: to be replaced.
    LeftBehind,
    /// Another bind holds it (its description).
    Taken(String),
}

fn classify(binds: &[Bind], mask: u32, key: &str, app_id: &str) -> Chord {
    // Lock bits (caps, num) do not make another chord.
    let same = |b: &&Bind| (b.modmask & !(2 | 16)) == mask && b.key.eq_ignore_ascii_case(key);
    match binds.iter().find(same) {
        None => Chord::Free,
        Some(b) if left_behind(&b.description, app_id) => Chord::LeftBehind,
        Some(b) => Chord::Taken(b.description.clone()),
    }
}

fn unbind(socket: &PathBuf, owned: &Owned) {
    if !ok(send(
        socket,
        &format!("/keyword unbind {}, {}", owned.mods, owned.key),
    )) {
        send(
            socket,
            &format!("/eval hl.unbind(\"{}\")", lua_string(&owned.lua)),
        );
    }
}

/// Takes away the binds this app made.
pub(crate) fn release() {
    let owned = OWNED.with(|o| std::mem::take(&mut *o.borrow_mut()));
    if owned.is_empty() {
        return;
    }
    if let Some(socket) = socket() {
        for bind in &owned {
            unbind(&socket, bind);
        }
    }
}

/// Binds each of `shortcuts` (the portal's id and the shortcut) to the
/// `global` dispatcher of `app_id`, replacing the binds made before, and
/// returns the ids that are bound. Everything is bound when this is not
/// Hyprland: the portal's answer stands.
pub(crate) fn apply(app_id: &str, shortcuts: &[(String, Shortcut)]) -> Vec<String> {
    release();
    let Some(socket) = socket() else {
        return shortcuts.iter().map(|(id, _)| id.clone()).collect();
    };
    let marker = marker(app_id);
    let mut binds = send(&socket, "j/binds")
        .map(|j| parse_binds(&j))
        .unwrap_or_default();
    let mut bound = Vec::new();
    for (id, shortcut) in shortcuts {
        let (Some(key), Some(chord)) = (key_text(shortcut), lua_chord(shortcut)) else {
            continue;
        };
        let mask = modmask(shortcut);
        let mods = mods_text(shortcut);
        let owned = Owned {
            lua: chord.clone(),
            mods: mods.clone(),
            key: key.clone(),
        };
        match classify(&binds, mask, &key, app_id) {
            Chord::Taken(owner) => {
                log::warn!(
                    "nsh: {} is already bound in Hyprland ({owner})",
                    shortcut.label()
                );
                continue;
            }
            Chord::LeftBehind => {
                unbind(&socket, &owned);
                binds.retain(|b| {
                    !((b.modmask & !(2 | 16)) == mask && b.key.eq_ignore_ascii_case(&key))
                });
            }
            Chord::Free => {}
        }
        let target = format!("{app_id}:{id}");
        let description = format!("{} {marker}", shortcut.label());
        let keyword = format!(
            "/keyword bindd {mods}, {key}, {}, global, {target}",
            description.replace(',', ";")
        );
        let lua = format!(
            "/eval hl.bind(\"{}\", hl.dsp.global(\"{}\"), {{ description = \"{}\" }})",
            lua_string(&chord),
            lua_string(&target),
            lua_string(&description)
        );
        if ok(send(&socket, &keyword)) || ok(send(&socket, &lua)) {
            OWNED.with(|o| o.borrow_mut().push(owned));
            binds.push(Bind {
                modmask: mask,
                key,
                description,
            });
            bound.push(id.clone());
        } else {
            log::warn!("nsh: Hyprland refused the bind of {}", shortcut.label());
        }
    }
    bound
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sc(text: &str) -> Shortcut {
        Shortcut::parse(text, false).unwrap()
    }

    #[test]
    fn chords_are_written_as_hyprland_reads_them() {
        let print = sc("ctrl+shift+print");
        assert_eq!(modmask(&print), CTRL | SHIFT);
        assert_eq!(mods_text(&print), "CTRL SHIFT");
        assert_eq!(key_text(&print).as_deref(), Some("Print"));
        assert_eq!(lua_chord(&print).as_deref(), Some("CTRL + SHIFT + Print"));
        assert_eq!(lua_chord(&sc("f9")).as_deref(), Some("F9"));
        assert_eq!(modmask(&sc("win+alt+k")), SUPER | ALT);
        assert_eq!(lua_chord(&sc("ctrl+k")).as_deref(), Some("CTRL + k"));
    }

    #[test]
    fn a_chord_held_by_another_bind_is_taken_ours_is_replaced() {
        let binds = parse_binds(
            r#"[
              {"modmask": 1, "key": "Print", "description": "Screenshot"},
              {"modmask": 4, "key": "F9", "description": "Ctrl+F9 [nsh:com.example.app pid=1]"},
              {"modmask": 8, "key": "F9", "description": "Alt+F9 [nsh:com.example.other pid=999999999]"},
              {"modmask": 64, "key": "F9", "description": "Super+F9 [nsh:com.example.other pid=1]"},
              {"modmask": 20, "key": "Print", "description": "num-locked"}
            ]"#,
        );
        let app = "com.example.app";
        assert_eq!(
            classify(&binds, SHIFT, "Print", app),
            Chord::Taken("Screenshot".into())
        );
        // An earlier run of this app, and another app whose process is gone, are replaced.
        assert_eq!(classify(&binds, CTRL, "F9", app), Chord::LeftBehind);
        assert_eq!(classify(&binds, ALT, "F9", app), Chord::LeftBehind);
        // Another app that is still running (pid 1) keeps its chord.
        assert!(matches!(
            classify(&binds, SUPER, "F9", app),
            Chord::Taken(_)
        ));
        assert_eq!(
            classify(&binds, CTRL, "Print", app),
            Chord::Taken("num-locked".into())
        );
        assert_eq!(classify(&binds, ALT, "Print", app), Chord::Free);
        assert_eq!(marker_of("x [nsh:a.b pid=7]"), Some(("a.b", Some(7))));
        assert_eq!(marker_of("x [nsh:a.b]"), Some(("a.b", None)));
    }

    #[test]
    fn off_hyprland_every_shortcut_stays_bound() {
        if socket().is_none() {
            let list = [("ctrl+k".to_owned(), sc("ctrl+k"))];
            assert_eq!(apply("com.example.app", &list), ["ctrl+k"]);
        }
    }
}
