// Offline dark-only appearance guards; desktop rendering is not exercised.
import {readAppModelSources} from './read-editor-panel-sources.mjs';
import assert from 'node:assert/strict';
import {readFileSync, readdirSync, existsSync} from 'node:fs';
const read = path => readFileSync(new URL('../' + path, import.meta.url), 'utf8');
const runtime = read('src/app/utils/runtime.rs');
const preferences = read('src/app/state/preferences.rs');
const settings = read('src/app/screens/settings_screen.rs');
assert.match(runtime, /use_hook\(install_dark_theme\)/, 'All Stylesheets consumers initialize dark mode synchronously');
assert.match(runtime, /set_attribute\("data-theme", "dark"\)/);
assert.match(runtime, /remove_item\("kelios-theme"\)/, 'Clear legacy WebView theme overrides');
assert.doesNotMatch(runtime, /prefers-color-scheme|stored_theme_preference|LIGHT_THEME_CSS/);
assert.doesNotMatch(settings, /label: "Theme"|apply_theme_preference/);
assert.doesNotMatch(settings, /h3 \{ "Appearance" \}|Choose how Kelios looks across its windows/);
assert.doesNotMatch(preferences, /theme: Signal|preferences\.theme|self\.theme/);
assert.match(preferences, /theme: String::from\("dark"\)/, 'Persist only dark in the legacy compatibility field');
assert.match(readAppModelSources(), /theme: String::from\("dark"\)/);
assert.ok(!existsSync(new URL('../assets/light_theme.css', import.meta.url)), 'Do not ship the removed light stylesheet');
for (const name of readdirSync(new URL('../assets/', import.meta.url)).filter(n => n.endsWith('.css'))) {
  const css = read('assets/' + name);
  assert.doesNotMatch(css, /data-theme="light"|color-scheme:\s*light/, name);
}
console.log('PASS: dark-only startup, legacy preference isolation, removed theme selector and light stylesheet guards. Desktop visuals are not exercised.');
