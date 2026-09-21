(() => {
  if (document.title !== "Dioxus Build" || window.__keliosDevBundleWait) return;

  window.__keliosDevBundleWait = window.setInterval(async () => {
    try {
      const response = await fetch(window.location.pathname, { cache: "no-store" });
      const html = await response.text();
      if (html.includes("wasm/kelios-ui.js")) {
        window.clearInterval(window.__keliosDevBundleWait);
        window.__keliosDevBundleWait = undefined;
        window.location.reload();
      }
    } catch (_) {
      // The development server may briefly be unavailable while rebuilding.
    }
  }, 250);
})();
