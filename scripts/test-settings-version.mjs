// Source-wiring checks: no application build, launch, or network access.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const read = path => readFileSync(new URL('../' + path, import.meta.url), 'utf8');
const ui = read('src/app/screens/settings_screen.rs');
const platform = read('src-tauri/src/app/support/platform.rs');
const native = read('src-tauri/src/lib.rs');
const css = read('assets/recorder/03-settings.css');
assert.match(platform, /#\[tauri::command\]\s*fn get_app_version\(app: tauri::AppHandle\) -> String\s*\{\s*app\.package_info\(\)\.version\.to_string\(\)/);
assert.match(native, /generate_handler!\[[\s\S]*get_app_version,/);
assert.match(ui, /use_future\(move \|\| async move[\s\S]*invoke\("get_app_version", JsValue::NULL\)/);
assert.doesNotMatch(ui, /CARGO_PKG_VERSION|Version 0\.\d+\.\d+/,
  'Settings must report the installed native version, not a hardcoded/UI version');
assert.match(ui, /unwrap_or_else\(\|\| "Unavailable"\.to_owned\(\)\)/);
const header = ui.split('header { class: "settings-screen-header"')[1].split('div { class: "settings-page-content"')[0];
assert.match(header, /class: "settings-version"/);
assert.match(header, /Kelios v\{version\}/);
assert.match(header, /Version unavailable/);
assert.doesNotMatch(header, /autosave_status|settings-saved|Saving…|"Saved"/,
  'Settings header must show the version, not routine autosave status');
assert.doesNotMatch(ui, /settings-version-footer/,
  'Version is not duplicated at the bottom');
assert.match(ui, /aria_label: "Application version"/);
assert.match(ui, /autosave_status\.read\(\)\.as_str\(\) == "error"[\s\S]*class: "settings-autosave-error", role: "alert"/,
  'Silent routine saves must not hide persistence errors');
assert.match(ui, /Couldn't save settings/);
assert.match(css, /\.settings-version\s*\{[^}]*color: var\(--text-soft\);[^}]*user-select: text;/);
assert.match(header, /id: "settings-version-header"/);
assert.match(css, /\.settings-page > #settings-version-header\s*\{[^}]*display: flex;[^}]*align-items: center;[^}]*justify-content: space-between;/,
  'Version remains on the right, vertically centered with the title/back button');
assert.match(css, /#settings-version-header > \.settings-save-area\s*\{[^}]*min-height: 36px;[^}]*margin-left: auto;[^}]*align-self: center;[^}]*align-items: center;[^}]*justify-content: flex-end;/);
console.log('PASS: native version replaces Saved in the header; autosave errors remain visible; no duplicate footer.');
