// Deployment of the static site (web/dist, made by web/build.sh) as an assets-only Cloudflare Worker:
//   cd web && npm ci && ./build.sh && ./node_modules/.bin/cf deploy ./dist
// (the pinned CLI of package.json: the cf on the PATH may be older and not take a directory; a release builds with the live
// build's engine files, WUICA_LEGACY_DIR, and deploys with scripts/release.sh: docs/PORTING.md, "Releases")
// The page runs entirely in the browser; the Worker only serves files.
import { defineConfig } from "cf/config";

export default defineConfig({
  worker: {
    name: "wuica",
    compatibilityDate: "2026-11-22",
    domains: ["wuica.jacen.li"],
    assets: { notFoundHandling: "404-page" },
  },
});
