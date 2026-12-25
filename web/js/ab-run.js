// A–B's analyses: both sides, one after the other, and the comparison of their results.
//
// The view, which app.js keeps and ab.js draws: {a, b, workA, workB, scale, cmp, work}
//   a, b          each side's result (analyzeSide), or null: the side has no code
//   workA, workB  the elements per iteration it was weighed with (ab-work.js)
//   scale         iterations of A per iteration of B (the traces' windows)
//   cmp           the comparison (ab-diff.js compareResponses)
//   work          B does another amount of work per iteration (steps.js compareSteps) and no counts were given; else null

import { ok } from './ab-format.js';
import { compareResponses } from './ab-diff.js';
import { compareSteps } from './steps.js';
import { cannotRun, noData } from './caveats.js';
import { branchLabels, analyzedText } from './branch-label.js';
import { toHex } from './hex-input.js';

/** Weighs a view with the counts in `state` (again, when they change): sets its workA, workB, scale, cmp and work. */
export function weigh(view, state) {
  view.workA = state.aWork;
  view.workB = state.bWork;
  view.scale = state.bWork / state.aWork;
  view.cmp = compareResponses(view.a?.response, view.b?.response, { workA: state.aWork, workB: state.bWork });
  // B does another amount of work per iteration, and no counts were given: said, never applied by itself
  const work = view.cmp.tp && !view.cmp.perElement && !view.a.invalid && !view.b.invalid ? compareSteps(view.a.response, view.b.response) : null;
  view.work = work?.known === 'differ' ? work : null;
  return view;
}

/**
 * One side's result. side: 'a' | 'b'; input: {bytes, arch}; about: what the page knows of the side ({text: the code in
 * its box, mode: its input format, source: its analyzed assembly lines or null, loop: the loop picked}), read when the
 * analysis is done.
 */
async function analyzeSide(side, input, { api, analyzeFn, current, about }) {
  const hex = toHex(input.bytes);
  const t0 = performance.now();
  let response;
  try {
    response = await analyzeFn(hex, input.arch);
  } catch (e) {
    if (e?.name === 'CancelledError' || !current()) throw e;
    response = { error: e?.message ?? String(e) };
  }
  const experimental = !!api.archItems().get(input.arch)?.experimental;
  const { text, mode, source, loop } = about(side);
  const code = analyzedText(source);
  const done = ok(response);
  return {
    side, response, hex, code, text, loop,
    shown: done ? branchLabels(response.rows, source) : null,
    // code this CPU cannot run (caveats.js): its number is no result, and A–B no comparison
    invalid: done ? cannotRun(response, { arch: input.arch, code }) : null,
    noData: done ? noData(response, { arch: input.arch }) : 0,
    elapsedMs: performance.now() - t0, byteCount: input.bytes.length,
    archKey: input.arch, archTitle: api.archTitle(input.arch, experimental), experimental,
    inputMode: mode,
  };
}

/**
 * Analyzes both sides: the view, not weighed yet, or null if a newer run came in. One side failing does not stop the other.
 * inputs: {a, b}, each {bytes, arch} or null; context: {api (ab.js), analyzeFn(hex, archKey) -> response, current(), about(side)}
 */
export async function analyzeSides(inputs, context) {
  const a = inputs.a ? await analyzeSide('a', inputs.a, context) : null;
  if (!context.current()) return null;
  const b = inputs.b ? await analyzeSide('b', inputs.b, context) : null;
  return { a, b };
}
