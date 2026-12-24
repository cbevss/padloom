// Asks padloom.app for the things only Padloom's maker may see or change (reports.mjs, players.mjs, accounts.mjs).
//
// The key stays in .padloom-reports in the user's own folder and is never sent: each request is signed
// with it, and the site checks the signature with the public half (REPORTS_READER in wrangler.jsonc).

import { createPrivateKey, sign } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

export const SITE = process.env.PADLOOM_SITE || "https://padloom.app";
export const KEY = process.env.PADLOOM_REPORTS_KEY || join(homedir(), ".padloom-reports", "key.pem");

export const stop = (why) => { console.error(why); process.exit(1); };

export async function ask(path, body) {
  if (!existsSync(KEY)) stop(`There is no key at ${KEY}. Run: node tools/reports.mjs setup`);
  const url = new URL(path, SITE), method = body ? "POST" : "GET", at = String(Date.now()), text = body ? JSON.stringify(body) : "";
  const said = Buffer.from(`${method}\n${url.pathname}${url.search}\n${at}\n${text}`);
  const made = sign("sha256", said, { key: createPrivateKey(readFileSync(KEY)), dsaEncoding: "ieee-p1363" }).toString("base64");
  const got = await fetch(url, { method, body: body ? text : undefined, headers: { "x-padloom-time": at, "x-padloom-sign": made }, signal: AbortSignal.timeout(20000) }).catch((e) => stop(`Couldn't reach ${url.host}: ${e.cause?.code || e.message}`));
  if (got.status === 404 && (path.startsWith("/api/reports?") || path.startsWith("/api/players") || path.startsWith("/api/accounts"))) stop("The site doesn't accept this key. Either this part of it isn't live yet, or REPORTS_READER in wrangler.jsonc isn't this key's public half.");
  return got;
}
