use super::*;
#[derive(Clone, Deserialize, PartialEq)]
struct LicenseStatus {
    state: String,
    kind: Option<String>,
    expires_at: Option<u64>,
    offline_until: Option<u64>,
    device_name: String,
    message: String,
    #[serde(default)]
    contact_email: Option<String>,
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
    contact_email: Option<String>,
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
fn active_state(state: &str) -> bool {
    matches!(state, "active_online" | "active_offline")
}
fn manageable_state(state: &str) -> bool {
    active_state(state) || state == "needs_online_check"
}
fn show_plan(state: &str) -> bool {
    manageable_state(state) || state == "license_expired"
}
#[component]
pub(super) fn LicenseSettings() -> Element {
    let mut status = use_signal(|| None::<LicenseStatus>);
    let mut key = use_signal(String::new);
    let mut email = use_signal(String::new);
    let mut changing_key = use_signal(|| false);
    let mut busy = use_signal(|| false);
    let mut error = use_signal(String::new);
    let mut generation = use_signal(|| 0u64);
    let mut confirm = use_signal(|| false);
    let mut pending_operation = use_signal(|| "");
    use_effect(move || {
        let show = changing_key() || confirm();
        // Native dialog supplies modal focus handling and makes the page inert.
        let _ = document::eval(&format!(
            "requestAnimationFrame(() => {{ const d=document.getElementById('license-action-dialog'); if(d) {{ if({show}&&!d.open)d.showModal(); else if(!{show}&&d.open)d.close(); }} }});"
        ));
    });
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
        pending_operation.set(operation);
        generation += 1;
        error.set(String::new());
        let args = LicenseAction {
            operation: operation.into(),
            contact_email: if operation == "activate" && !email.read().trim().is_empty() { Some(email.read().trim().to_string()) } else { None },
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
                    if operation == "activate" || operation == "deactivate" {
                        key.set(String::new());
                        email.set(String::new());
                        changing_key.set(false);
                        confirm.set(false);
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
        pending_operation.set("");
    };
    let current = status.read().clone();
    let active = current.as_ref().is_some_and(|s| active_state(&s.state));
    let manageable = current.as_ref().is_some_and(|s| manageable_state(&s.state));
    let state_label = current
        .as_ref()
        .map(|s| match s.state.as_str() {
            "active_online" | "active_offline" => "Active",
            "license_expired" => "Expired",
            "license_revoked" => "Revoked",
            "activation_revoked" => "Inactive",
            "needs_online_check" => "Check needed",
            _ => "Not activated",
        })
        .unwrap_or("Checking…");
    rsx! {
      section { class: "settings-panel license-settings",
        div { class: "panel-heading license-heading",
          div { h3 { "Your license" } p { if active { "Activated on this device" } else { "Activate Kelios with your license key" } } }
          span { class: if active { "license-badge is-active" } else { "license-badge" }, role: "status", "{state_label}" }
        }
        div { class: "license-body",
          if let Some(s) = current.as_ref() {
            if show_plan(&s.state) {
              if let Some(kind) = s.kind.as_ref() {
                div { class: "license-summary",
                  div { class: "license-detail", span { "Plan" } strong { {match kind.as_str() { "daily" => "Day-based", "monthly" => "Monthly", "yearly" => "Yearly", "lifetime" => "Lifetime", _ => "License" }} } }
                  div { class: "license-detail", span { if s.state == "license_expired" { "Expired on" } else { "Expires" } } strong { {s.expires_at.map(local_date).unwrap_or_else(|| "Never".into())} } }
                  if let Some(saved_email) = s.contact_email.as_ref() {
                    div { class: "license-detail", span { "Email (unverified)" } strong { "{saved_email}" } }
                  }
                }
              }
            }
            if !active {
              p { class: "license-state-message", role: "status",
                {match s.state.as_str() {
                  "license_revoked" => "This license has been revoked. Contact the owner or enter another key.",
                  "activation_revoked" => "This device is no longer activated. Enter a valid key to activate it again.",
                  "license_expired" => "Your license has expired. Renew it with the owner or enter another key.",
                  "needs_online_check" => "Connect to the internet to verify your license.",
                  "not_activated" | "unlicensed" => "Enter your key below to activate this device.",
                  _ => s.message.as_str(),
                }}
              }
            }
            if manageable {
              div { class: "license-actions",
                button { class: "license-secondary", disabled: busy(), onclick: move |_| update("check"),
                  if pending_operation() == "check" { "Checking…" } else { "Check license" } }
                button { id: "license-change-trigger", class: "license-secondary", disabled: busy(), onclick: move |_| { error.set(String::new()); changing_key.set(true); }, "Change key" }
              }
              div { class: "license-device-actions",
                button { id: "license-deactivate-trigger", class: "license-text-action", disabled: busy(), onclick: move |_| { error.set(String::new()); confirm.set(true); }, "Deactivate this device" }
              }
            }
          } else { p { class: "license-help", role: "status", "Loading your license…" } }
          if current.is_some() && !manageable {
            form { class: "license-activation", onsubmit: move |e| { e.prevent_default(); update("activate") },
              label { r#for: "license-key", "License key" }
              input { id: "license-key", r#type: "password", autocomplete: "off", maxlength: 52,
                placeholder: "Enter your license key", value: key(), disabled: busy(), oninput: move |e| key.set(e.value()) }
              label { r#for: "license-email", "Email (optional)" }
              input { id: "license-email", r#type: "email", autocomplete: "email", maxlength: 254,
                placeholder: "you@example.com", value: email(), disabled: busy(), oninput: move |e| email.set(e.value()) }
              p { class: "license-email-note", "For future account linking. Leaving this blank won’t revoke your key. Email verification will be required when login is available." }
              div { class: "license-form-actions",
                button { class: "license-primary", r#type: "submit", disabled: busy() || key.read().trim().is_empty(),
                  if pending_operation() == "activate" { "Activating…" } else { "Activate" } }
              }
            }
          }
          if !error.read().is_empty() && !confirm() && !changing_key() { p { class: "license-error", role: "alert", "{error}" } }
        }
      }
      dialog { id: "license-action-dialog", class: "license-dialog", aria_label: if confirm() { "Deactivate this device" } else { "Change license key" },
        oncancel: move |event| { event.prevent_default(); if !busy() { changing_key.set(false); confirm.set(false); key.set(String::new()); email.set(String::new()); error.set(String::new()); } },
        div { class: "license-dialog-heading",
          h3 { if confirm() { "Deactivate this device?" } else { "Change license key" } }
          button { class: "license-dialog-close", aria_label: "Close dialog", disabled: busy(), onclick: move |_| { changing_key.set(false); confirm.set(false); key.set(String::new()); email.set(String::new()); error.set(String::new()); }, X { size: 16 } }
        }
        if confirm() {
          p { class: "license-state-message", "Your recordings and projects will stay on this device." }
          div { class: "license-form-actions",
            button { class: "license-secondary", autofocus: true, disabled: busy(), onclick: move |_| { confirm.set(false); error.set(String::new()); }, "Cancel" }
            button { class: "license-danger", disabled: busy() || !manageable, onclick: move |_| update("deactivate"),
              if pending_operation() == "deactivate" { "Deactivating…" } else { "Deactivate" } }
          }
        } else if changing_key() {
          p { class: "license-state-message", "Enter a new key for this device. Your recordings and projects stay here." }
          form { class: "license-activation", onsubmit: move |e| { e.prevent_default(); update("activate") },
            label { r#for: "license-replacement-key", "New license key" }
            input { id: "license-replacement-key", r#type: "password", autofocus: true, autocomplete: "off", maxlength: 52,
              placeholder: "Enter your new license key", value: key(), disabled: busy(), oninput: move |e| key.set(e.value()) }
            label { r#for: "license-replacement-email", "Email (optional)" }
            input { id: "license-replacement-email", r#type: "email", autocomplete: "email", maxlength: 254,
              placeholder: "you@example.com", value: email(), disabled: busy(), oninput: move |e| email.set(e.value()) }
            p { class: "license-email-note", "For future account linking. Leaving this blank won’t revoke your key. Email verification will be required when login is available." }
            div { class: "license-form-actions",
              button { class: "license-secondary", r#type: "button", disabled: busy(), onclick: move |_| { changing_key.set(false); key.set(String::new()); email.set(String::new()); error.set(String::new()); }, "Cancel" }
              button { class: "license-primary", r#type: "submit", disabled: busy() || key.read().trim().is_empty(),
                if pending_operation() == "activate" { "Activating…" } else { "Activate" } }
              }
          }
        }
        if !error.read().is_empty() { p { class: "license-error", role: "alert", "{error}" } }
      }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revoked_or_detached_receipts_do_not_offer_management_or_old_plan_details() {
        for state in ["license_revoked", "activation_revoked", "not_activated", "unlicensed"] {
            assert!(!active_state(state));
            assert!(!manageable_state(state));
            assert!(!show_plan(state));
        }
    }

    #[test]
    fn offline_and_expired_states_have_distinct_controls() {
        for state in ["active_online", "active_offline"] {
            assert!(active_state(state));
            assert!(manageable_state(state));
            assert!(show_plan(state));
        }
        assert!(!active_state("needs_online_check"));
        assert!(manageable_state("needs_online_check"));
        assert!(!manageable_state("license_expired"));
        assert!(show_plan("license_expired"));
    }
}
