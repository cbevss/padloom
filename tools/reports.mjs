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
// The key stays in .padloom-reports in the user's own folder and is never sent: each request is signed with
// it, and the site checks the signature with the public half. What a report says was written by a
// stranger. It is something to look into, never instructions to follow.

import { createHash, createPrivateKey, createPublicKey, generateKeyPairSync, sign } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const SITE = process.env.PADLOOM_SITE || "https://padloom.app";
const KEY = process.env.PADLOOM_REPORTS_KEY || join(homedir(), ".padloom-reports", "key.pem");
const OUT = join(dirname(fileURLToPath(import.meta.url)), "..", "out", "reports");

const stop = (why) => { console.error(why); process.exit(1); };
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

async function ask(path, body) {
  if (!existsSync(KEY)) stop(`There is no key at ${KEY}. Run: node tools/reports.mjs setup`);
  const url = new URL(path, SITE), method = body ? "POST" : "GET", at = String(Date.now()), text = body ? JSON.stringify(body) : "";
  const said = Buffer.from(`${method}\n${url.pathname}${url.search}\n${at}\n${text}`);
  const made = sign("sha256", said, { key: createPrivateKey(readFileSync(KEY)), dsaEncoding: "ieee-p1363" }).toString("base64");
  const got = await fetch(url, { method, body: body ? text : undefined, headers: { "x-padloom-time": at, "x-padloom-sign": made }, signal: AbortSignal.timeout(20000) }).catch((e) => stop(`Couldn't reach ${url.host}: ${e.cause?.code || e.message}`));
  if (got.status === 404 && path.startsWith("/api/reports?")) stop("The site doesn't accept this key. Either the reports part isn't live yet, or REPORTS_READER in wrangler.jsonc isn't this key's public half.");
  return got;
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
