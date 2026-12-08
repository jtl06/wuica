// The simulation window (minCycles): the one place the page and the npm package (lib/web, copy-web.mjs) take its default
// from. As DEFAULT_MIN_CYCLES of crates/wuica-core (src/sim/mod.rs), which the WebAssembly module uses when a request has none.

// wuica's default: at least this many cycles are simulated. Not uiCA's: wuica's output equals uiCA's at equal options, so
// minCycles REFERENCE_MIN_CYCLES gives uiCA's result. A longer window makes the result depend less on where the window ends
// (docs/ACCURACY.md, "The simulation window").
export const DEFAULT_MIN_CYCLES = 1000;

// uiCA's default window (-minCycles of the reference): the window of the reference's fixtures when a case names none.
export const REFERENCE_MIN_CYCLES = 500;
