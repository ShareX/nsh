//! FORK PATCH: #12. What reads the tray status follows what the platform reports.

use nsh_core::{desktop::TrayStatus, element::desktop::tray_status, prelude::*};
use nsh_testing::Headless;

#[component]
fn Probe() -> impl IntoElement {
    view().child(text(move || format!("{:?}", tray_status())))
}

#[test]
fn a_component_follows_the_tray_status() {
    let mut app = Headless::start(nsh_engine::EngineConfig::new(
        nsh_engine::Root::of::<Probe>(),
    ))
    .unwrap();
    app.wait_for("Unknown").unwrap();
    for status in [TrayStatus::Unavailable, TrayStatus::Available] {
        app.set_tray_status(status).unwrap();
        app.wait_for(&format!("{status:?}")).unwrap();
    }
}
