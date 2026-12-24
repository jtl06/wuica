// Requests the files that every visit needs with the page instead of after all its scripts have run and the manifest has answered:
// the links that web/tools/manifest.mjs writes (the analyzer and the configurations of this build, by their hashed names) become
// preloads. Not in the HTML itself, because mock mode loads no analyzer (app.js MOCK). Low priority: scripts and styles first.
(function () {
  if (new URLSearchParams(location.search).get('mock') === '1') return;
  document.querySelectorAll('link[rel="wuica-early"]').forEach(function (l) { /** @type {HTMLLinkElement} */ (l).rel = 'preload'; });
})();
