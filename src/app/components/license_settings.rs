use super::*;
#[derive(Clone, Deserialize, PartialEq)]
struct LicenseStatus {
    state: String,
    kind: Option<String>,
    expires_at: Option<u64>,
    offline_until: Option<u64>,
    device_name: String,
    message: String,
}
#[derive(Deserialize)]
struct LicenseResponse {
    ok: bool,
    data: Option<LicenseStatus>,
    error: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LicenseAction {
    operation: String,
    license_key: Option<String>,
    device_name: Option<String>,
}
fn local_date(seconds: u64) -> String {
    js_sys::Date::new(&JsValue::from_f64(seconds as f64 * 1000.0))
        .to_locale_string("default", &JsValue::UNDEFINED)
        .as_string()
        .unwrap_or_default()
}
async fn read_status() -> Result<LicenseStatus, String> {
    let response = serde_wasm_bindgen::from_value::<LicenseResponse>(
        invoke("get_license_status", JsValue::UNDEFINED).await,
    )
    .map_err(|_| "Could not read license status.".to_string())?;
    if !response.ok {
        return Err(response
            .error
            .unwrap_or_else(|| "Could not read license status.".into()));
    }
    response
        .data
        .ok_or_else(|| "Could not read license status.".into())
}
#[component]
pub(super) fn LicenseSettings() -> Element {
    let mut status = use_signal(|| None::<LicenseStatus>);
    let mut key = use_signal(String::new);
    let mut changing_key = use_signal(|| false);
    let mut busy = use_signal(|| false);
    let mut error = use_signal(String::new);
    let mut generation = use_signal(|| 0u64);
    let mut confirm = use_signal(|| false);
    use_future(move || async move {
        loop {
            if !busy() {
                let seen = generation();
                let result = read_status().await;
                if seen == generation() {
                    match result {
                        Ok(s) => status.set(Some(s)),
                        Err(e) => error.set(e),
                    }
                }
            }
            sleep_ms(30000).await;
        }
    });
    let update = move |operation: &'static str| async move {
        if busy() {
            return;
        }
        busy.set(true);
        generation += 1;
        error.set(String::new());
        confirm.set(false);
        let args = LicenseAction {
            operation: operation.into(),
            license_key: if operation == "activate" {
                Some(key.read().trim().to_uppercase())
            } else {
                None
            },
            device_name: if operation == "activate" {
                Some("Windows PC".into())
            } else {
                None
            },
        };
        match serde_wasm_bindgen::to_value(&args) {
            Ok(args) => match serde_wasm_bindgen::from_value::<LicenseResponse>(
                invoke("update_license", args).await,
            ) {
                Ok(r) if r.ok => {
                    status.set(r.data);
                    if operation == "activate" {
                        key.set(String::new());
                        changing_key.set(false);
                    }
                }
                Ok(r) => {
                    error.set(
                        r.error
                            .unwrap_or_else(|| "Could not update your license.".into()),
                    );
                    if let Ok(s) = read_status().await {
                        status.set(Some(s));
                    }
                }
                Err(_) => error.set("Could not read the license response.".into()),
            },
            Err(_) => error.set("Could not submit this license action.".into()),
        }
        busy.set(false);
    };
    let current = status.read().clone();
    let active = current
        .as_ref()
        .is_some_and(|s| matches!(s.state.as_str(), "active_online" | "active_offline"));
    let activated = current.as_ref().is_some_and(|s| s.offline_until.is_some());
    let state_label = current
        .as_ref()
        .map(|s| match s.state.as_str() {
            "active_online" | "active_offline" => "Active",
            "license_expired" => "Expired",
            "license_revoked" | "activation_revoked" => "Inactive",
            "needs_online_check" => "Check needed",
            _ => "Not activated",
        })
        .unwrap_or("Checking…");
    rsx! {
      section { class: "settings-panel license-settings",
        div { class: "panel-heading license-heading",
          div { h3 { "License" } p { if active { "Manage your license" } else { "Have a license key? Activate it here." } } }
          span { class: if active { "license-badge is-active" } else { "license-badge" }, role: "status", "{state_label}" }
        }
        div { class: "license-body",
          if let Some(s) = current {
            if let Some(kind) = s.kind {
              div { class: "license-detail", span { "Plan" } strong { {match kind.as_str() { "daily" => "Day-based", "monthly" => "Monthly", "yearly" => "Yearly", "lifetime" => "Lifetime", _ => "License" }} } }
              div { class: "license-detail", span { "Expires" } strong { {s.expires_at.map(local_date).unwrap_or_else(|| "Never".into())} } }
            }
            if s.state == "needs_online_check" { p { class: "license-help", "Connect to the internet and check your license again." } }
            if activated {
              div { class: "license-actions",
                button { class: "license-secondary", disabled: busy(), onclick: move |_| update("check"), "Check now" }
                button { class: "license-secondary", disabled: busy(), onclick: move |_| changing_key.set(!changing_key()), "Change key" }
                button { class: "license-secondary", disabled: busy(), onclick: move |_| confirm.set(!confirm()), "Deactivate" }
              }
            }
          }
          if confirm() {
            div { class: "license-confirm",
              p { "Deactivate this device? Your recordings and projects will stay here." }
              div { class: "license-actions",
                button { class: "license-secondary", disabled: busy(), onclick: move |_| confirm.set(false), "Cancel" }
                button { class: "license-secondary", disabled: busy(), onclick: move |_| update("deactivate"), "Deactivate device" }
              }
            }
          }
          if !activated || changing_key() {
            form { class: "license-activation", onsubmit: move |e| { e.prevent_default(); update("activate") },
              label { class: "license-input-label", r#for: "license-key", "License key" }
              div { class: "license-input-row",
                input { id: "license-key", r#type: "password", autocomplete: "off", maxlength: 52,
                  placeholder: "Enter your license key", value: key(), disabled: busy(), oninput: move |e| key.set(e.value()) }
                button { class: "license-primary", r#type: "submit", disabled: busy() || key.read().trim().is_empty(),
                  if busy() { "Activating…" } else { "Activate" } }
              }
            }
          }
          if !error.read().is_empty() { p { class: "license-error", role: "alert", "{error}" } }
          if busy() && !changing_key() && activated { span { class: "license-help", role: "status", "Updating…" } }
        }
      }
    }
}
