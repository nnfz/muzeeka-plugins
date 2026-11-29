mod muzeeka_plugin;

use std::os::raw::c_int;
use std::sync::Mutex;

use muzeeka_plugin::{MuzeekaHost, MUZEEKA_PLUGIN_ABI};
use serde_json::{json, Value};

static HOST: Mutex<Option<MuzeekaHost>> = Mutex::new(None);

const DEFAULT_PORT: u64 = 8765;

fn port_from(value: &Value) -> Option<u64> {
    let raw = value.get("value").unwrap_or(value);
    let port = match raw {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.trim().parse::<u64>().ok(),
        _ => None,
    }?;
    if (1024..=65535).contains(&port) {
        Some(port)
    } else {
        None
    }
}

#[no_mangle]
pub extern "C" fn muzeeka_plugin_abi() -> u32 {
    MUZEEKA_PLUGIN_ABI
}

#[no_mangle]
pub extern "C" fn muzeeka_plugin_start(host: *const MuzeekaHost) -> c_int {
    if host.is_null() {
        return 1;
    }
    let host = unsafe { *host };

    let port = host
        .call("settings.get", &json!({ "key": "port" }).to_string())
        .ok()
        .and_then(|v| port_from(&v))
        .unwrap_or(DEFAULT_PORT);

    let payload = json!({
        "port": port,
        "staticDir": "ui",
        "mount": ["player-api"]
    });

    match host.call("http.serve", &payload.to_string()) {
        Ok(_) => {
            let _ = host.call(
                "log.info",
                &json!({ "message": format!("remote started on port {port}") }).to_string(),
            );
        }
        Err(err) => {
            let _ = host.call(
                "log.error",
                &json!({ "message": format!("http.serve failed: {err}") }).to_string(),
            );
            return 2;
        }
    }

    if let Ok(mut slot) = HOST.lock() {
        *slot = Some(host);
    }
    0
}

#[no_mangle]
pub extern "C" fn muzeeka_plugin_stop() {
    let host = HOST.lock().ok().and_then(|mut slot| slot.take());
    if let Some(host) = host {
        let _ = host.call("http.stop", "{}");
    }
}
