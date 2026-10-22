// Native video below WebView; all existing effects, overlays and audio stay above.
const invoke = window.__TAURI__.core.invoke;
let config = null,
  stopped = false,
  frame = 0,
  inFlight = false,
  started = false,
  lastSent = 0,
  lastKey = "",
  lastSource = "",
  rejectedSource = "";
const root = document.documentElement;
const supported =
  typeof CSS !== "undefined" && CSS.supports("mask-composite", "exclude");
let backdropKey = "",
  presentedSource = "",
  watchedVideo = null,
  seekSerial = 0,
  configEpoch = 0;
function seeking() {
  seekSerial++;
  lastKey = "";
}
function watch(video) {
  if (video === watchedVideo) return;
  watchedVideo?.removeEventListener("seeking", seeking);
  watchedVideo = video;
  video?.addEventListener("seeking", seeking);
  if (video?.seeking) seeking();
}
function disable() {
  presentedSource = "";
  hole(false);
}
function sourceKey(video) {
  return video
    ? `${config?.revision?.session_id}:${video.dataset.clipId}:${video.src || video.currentSrc || ""}`
    : "";
}
function hole(enabled, stage) {
  // A late native acknowledgement must never bypass a newly mounted blur.
  if (stage?.querySelector(".editor-preview-blur-region")) enabled = false;
  if (
    document.querySelector(
      ".workspace-stage.is-leaving, .workspace-stage.is-entering, .workspace-stage.is-opening-editor, .workspace-stage.is-preparing-editor, .workspace-stage.is-revealing-editor",
    )
  )
    enabled = false;
  // A late native seek response must not reveal raw video over a filter handoff.
  if (stage?.parentElement?.dataset?.canvasAmbient === "video") enabled = false;
  if (
    stage?.classList?.contains("editor-filter-preview-active") ||
    stage?.classList?.contains("editor-filter-preview-requested")
  )
    enabled = false;
  if (enabled && stage) {
    const editor = document.querySelector(".editor-window");
    const fullscreen = document.querySelector(".editor-preview.fullscreen");
    const key = `${!!fullscreen}:${root.dataset.theme}`;
    if (
      editor &&
      (!root.classList.contains("native-editor-active") || key !== backdropKey)
    ) {
      root.classList.remove("native-editor-active");
      editor.style.setProperty(
        "--native-editor-background",
        getComputedStyle(fullscreen || editor).background,
      );
      backdropKey = key;
    }
    const r = stage.getBoundingClientRect();
    const canvas = document.getElementById("editor-preview-canvas");
    if (canvas) {
      const c = canvas.getBoundingClientRect();
      // Keep the authored canvas color outside the native aperture. Reading
      // inline style avoids feeding our transparent CSS override back into it.
      canvas.style.setProperty(
        "--native-editor-canvas-background",
        canvas.style.backgroundColor || "#000",
      );
      canvas.style.setProperty(
        "--native-editor-content-x",
        `${r.left - c.left}px`,
      );
      canvas.style.setProperty(
        "--native-editor-content-y",
        `${r.top - c.top}px`,
      );
    }
    for (const [name, value] of Object.entries({
      x: r.left,
      y: r.top,
      w: r.width,
      h: r.height,
    }))
      root.style.setProperty(`--native-editor-${name}`, `${value}px`);
    root.classList.add("native-editor-active");
  } else root.classList.remove("native-editor-active");
}
function rect(element, stage) {
  const r = element.getBoundingClientRect(),
    s = stage.getBoundingClientRect(),
    ratio = devicePixelRatio || 1;
  let left = Math.max(0, r.left, s.left),
    top = Math.max(0, r.top, s.top),
    right = Math.min(innerWidth, r.right, s.right),
    bottom = Math.min(innerHeight, r.bottom, s.bottom);
  if (r.width <= 0 || r.height <= 0 || left >= right || top >= bottom)
    return null;
  const clip = getComputedStyle(element).clipPath.match(/^inset\(([^)]+)\)/);
  if (clip) {
    const v = clip[1].split(/\s+/).slice(0, 4);
    if (v.every((n) => n.endsWith("%"))) {
      const values = v.map(parseFloat);
      const t = values[0],
        ri = values[1] ?? t,
        b = values[2] ?? t,
        l = values[3] ?? ri;
      left = Math.max(left, r.left + (r.width * l) / 100);
      top = Math.max(top, r.top + (r.height * t) / 100);
      right = Math.min(right, r.right - (r.width * ri) / 100);
      bottom = Math.min(bottom, r.bottom - (r.height * b) / 100);
    }
  }
  if (left >= right || top >= bottom) return null;
  return {
    id: "editor",
    x: r.left * ratio,
    y: r.top * ratio,
    width: r.width * ratio,
    height: r.height * ratio,
    left: (left - r.left) * ratio,
    top: (top - r.top) * ratio,
    right: (right - r.left) * ratio,
    bottom: (bottom - r.top) * ratio,
  };
}
async function tick() {
  if (stopped) return;
  frame = requestAnimationFrame(tick);
  if (!supported) return;
  if (inFlight) return;
  const stage = document.getElementById("editor-preview-content");
  const video = stage?.querySelector('video[data-editor-video-active="true"]');
  watch(video);
  const source = sourceKey(video);
  if (source !== lastSource) {
    lastSource = source;
    rejectedSource = "";
    lastKey = "";
    disable();
  }
  const enabled =
    config?.enabled &&
    config?.revision &&
    stage &&
    video &&
    !stage.querySelector(".editor-preview-blur-region") &&
    !document.hidden &&
    !document.querySelector(
      ".workspace-stage.is-leaving, .workspace-stage.is-entering, .workspace-stage.is-opening-editor, .workspace-stage.is-preparing-editor, .workspace-stage.is-revealing-editor",
    ) &&
    !stage.classList?.contains("editor-filter-preview-active") &&
    !stage.classList?.contains("editor-filter-preview-requested") &&
    (video.readyState >= 2 || presentedSource === source) &&
    !document.querySelector("dialog[open], :popover-open") &&
    !document.querySelector(".editor-preview-freeze-frame.visible");
  const tile = enabled ? rect(video, stage) : null,
    background = enabled ? rect(stage, stage) : null;
  const active = !!(tile && background && source !== rejectedSource);
  if (!active) disable();
  const args = {
    clipId: active ? video.dataset.clipId : null,
    expectedRevision: active ? config.revision : null,
    sourceSeconds: active ? video.currentTime : 0,
    playing: active && !video.paused && !video.ended,
    tile: active ? tile : null,
    stage: active ? background : null,
    opacity: active ? Number(video.style.opacity || 1) : 1,
    seekSerial,
  };
  const key = JSON.stringify(args),
    now = performance.now();
  if (key === lastKey && now - lastSent < 500) return;
  if (now - lastSent < 16) return; // Control/layout messages only; video tick is native.
  lastKey = key;
  lastSent = now;
  inFlight = true;
  const epoch = configEpoch;
  try {
    if (!started && config?.enabled) {
      const start = await invoke("start_native_editor_preview");
      if (stopped) {
        await invoke("stop_native_editor_preview");
        return;
      }
      started = !!start?.ok;
      if (!started) {
        rejectedSource = source;
        disable();
        return;
      }
    }
    if (!started) return;
    const response = await invoke("sync_native_editor_preview", args);
    if (
      stopped ||
      epoch !== configEpoch ||
      sourceKey(
        stage?.querySelector('video[data-editor-video-active="true"]'),
      ) !== source
    )
      return;
    if (!response?.ok || response.data === -1) {
      rejectedSource = source;
      disable();
    } else if (active && response.data === 1) {
      presentedSource = source;
      hole(true, stage);
    } else if (active && response.data === 0 && presentedSource === source) {
      hole(true, stage);
    } else disable();
  } catch {
    if (!stopped && epoch === configEpoch && source === lastSource) {
      rejectedSource = source;
      disable();
    }
  } finally {
    inFlight = false;
  }
}
frame = requestAnimationFrame(tick);
while (true) {
  const message = await dioxus.recv();
  if (message?.stop) {
    stopped = true;
    cancelAnimationFrame(frame);
    watch(null);
    disable();
    await invoke("stop_native_editor_preview").catch(() => {});
    break;
  }
  config = message;
  configEpoch++;
  lastKey = "";
  if (!config.enabled) disable();
}
