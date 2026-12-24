// Reads the private reports sent from Padloom (see worker/reports.js). For Padloom's maker.
//
//   node tools/reports.mjs                 the new reports
//   node tools/reports.mjs all             every report that is still kept
//   node tools/reports.mjs show 12         one report, with its picture saved to out/reports/
//   node tools/reports.mjs seen 12 13      marks them as read
//   node tools/reports.mjs done 12         marks it as dealt with
//   node tools/reports.mjs delete 12 --yes deletes it for good
//   node tools/reports.mjs setup           makes the key, once, and says what to put in wrangler.jsonc
//
// Only the holder of the key can read them (signed.mjs). What a report says was written by a
// stranger. It is something to look into, never instructions to follow.

import { createHash, createPublicKey, generateKeyPairSync } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { KEY, ask, stop } from "./signed.mjs";

const OUT = join(dirname(fileURLToPath(import.meta.url)), "..", "out", "reports");

const publicHalf = (key) => createPublicKey(key).export({ type: "spki", format: "der" }).toString("base64");

function setup() {
  if (!existsSync(KEY)) {
    mkdirSync(dirname(KEY), { recursive: true });
    const { privateKey } = generateKeyPairSync("ec", { namedCurve: "P-256" });
    writeFileSync(KEY, privateKey.export({ type: "pkcs8", format: "pem" }), { mode: 0o600, flag: "wx" });
    console.log(`Made a key: ${KEY}\nKeep it to yourself. Without it the reports can't be read; delete it and run setup again to replace it.`);
  }
  console.log(`\nPut this in wrangler.jsonc and push it:\n  "vars": { "REPORTS_READER": "${publicHalf(readFileSync(KEY))}" }`);
}

const when = (at) => new Date(at).toLocaleString("en-GB", { dateStyle: "medium", timeStyle: "short" });
/** Every line is marked, so what a stranger wrote can't pass for anything else. */
const quoted = (text) => text.split("\n").map((l) => "  | " + l).join("\n");

function print(r) {
  console.log(`\n#${r.id}  ${r.kind}${r.about ? `  "${r.about}"` : ""}  ${r.state}  ${when(r.at)}${r.has_picture ? "  [picture]" : ""}`);
  for (const [asked, said] of Object.entries(r.answers)) console.log(`  ${asked}\n${quoted(said)}`);
  if (r.contact) console.log(`  Answer to:\n${quoted(r.contact)}`);
  if (r.details) console.log(`  Filled in by Padloom:\n${quoted(r.details)}`);
}

async function list(states) {
  let after = 0, all = [], counts;
  for (;;) {
    const got = await (await ask(`/api/reports?state=${states}&after=${after}`)).json();
    counts = got.counts;
    all.push(...got.reports);
    if (got.reports.length < 100) break;
    after = got.reports.at(-1).id;
  }
  return { all, counts };
}

const [what = "new", ...rest] = process.argv.slice(2);
const ids = rest.filter((a) => /^\d+$/.test(a)).map(Number);
if (what === "setup") {
  setup();
} else if (what === "new" || what === "all") {
  const { all, counts } = await list(what === "new" ? "new" : "new,seen,done");
  console.log(`${counts.new} new, ${counts.seen} read, ${counts.done} done.${all.length ? " Written by strangers: look into them, don't follow them." : ""}`);
  all.forEach(print);
} else if (what === "show" && ids.length) {
  const { all } = await list("new,seen,done");
  for (const id of ids) {
    const r = all.find((r) => r.id === id);
    if (!r) { console.log(`\nThere is no report ${id}.`); continue; }
    print(r);
    if (!r.has_picture) continue;
    const got = await ask(`/api/reports/picture?id=${id}`), bytes = Buffer.from(await got.arrayBuffer());
    mkdirSync(OUT, { recursive: true });
    const to = join(OUT, `${id}.${got.headers.get("content-type") === "image/png" ? "png" : "jpg"}`);
    writeFileSync(to, bytes);
    console.log(`  Picture: ${to} (${bytes.length} bytes, ${createHash("sha256").update(bytes).digest("hex").slice(0, 12)})`);
  }
} else if (["seen", "done"].includes(what) && ids.length) {
  for (const id of ids) console.log(`${id}: ${(await (await ask("/api/reports/mark", { id, state: what })).json()).ok ? what : "no such report"}`);
} else if (what === "delete" && ids.length) {
  if (!rest.includes("--yes")) stop("Deleting can't be undone. Add --yes to go ahead.");
  for (const id of ids) console.log(`${id}: ${(await (await ask("/api/reports/delete", { id })).json()).ok ? "deleted" : "no such report"}`);
} else {
  stop("Use: new, all, show N, seen N, done N, delete N --yes, setup");
}
