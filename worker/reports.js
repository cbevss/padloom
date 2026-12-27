// Reports sent from Padloom: a bug, a device it doesn't know, a battery it can't read, a wrong
// translation. They are private. Nothing here shows a report to the public, and there is no page
// that lists them.
//
// How one is made:
//   1. Padloom asks for a ticket (POST /api/report/ticket). A web page can't: browsers say where
//      a request comes from, and those are refused.
//   2. Padloom opens padloom.app/report?t=<ticket> in the browser. What it filled in follows the
//      # in the link, which browsers keep to themselves, so nothing about the PC is sent yet.
//   3. Pressing Send posts the report with the ticket, which is then used up.
//
// Reading them needs a signature made with a key that isn't here: only its public half is, as
// REPORTS_READER in wrangler.jsonc. tools/reports.mjs does the signing.
//
// Each new report is also handed to the BEV Discord bot, which posts it in the channel its owner
// picked on BEV's admin page. REPORTS_TO in wrangler.jsonc is where BEV is told, and it is told
// only a report's number and a code made for that one hand-over. BEV fetches the report from here
// with the code, so it never has to believe what it was sent, and the code stops working once BEV
// has said the report is posted. While BEV can't take one, it is tried again for a week.

import { DurableObject } from "cloudflare:workers";
import { comes } from "./accounts.js";

const HOUR = 3600e3, DAY = 24 * HOUR;
/** How long a ticket waits to be used. */
const TICKET_LIVES = 6 * HOUR;
/** The most that is taken in a day, so nobody can fill the place up. */
const PER_DAY = 200, PICTURES_PER_DAY = 60;
/** Pictures stop being taken once this much is kept. */
const FULL = 700e6;
const PICTURE_MAX = 1.5e6;
/** How long a report BEV can't take yet is tried for, how long after each try the next one is, and how many go at a time. */
const HAND_FOR = 7 * DAY, HAND_AGAIN = [60e3, 5 * 60e3, 15 * 60e3, 30 * 60e3], HAND_AT_ONCE = 5;

const KINDS = ["bug", "keyboard", "mouse", "controller", "battery", "translation"];
const STATES = ["new", "seen", "done"];
const TICKET = /^[0-9a-f]{32}$/;
const code = () => [...crypto.getRandomValues(new Uint8Array(16))].map((b) => b.toString(16).padStart(2, "0")).join("");

const json = (body, status = 200, more = {}) => new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store", ...more } });

/** Text as it is kept: no control characters but new lines, and no longer than `most`. */
export function clean(text, most) {
  if (typeof text !== "string") return "";
  return text.replace(/\r\n?/g, "\n").replace(/[\u0000-\u0009\u000b-\u001f\u007f-\u009f\u200e\u200f\u202a-\u202e\u2066-\u2069]/g, " ").trim().slice(0, most);
}

/** A picture sent as a data link: its bytes, or null when it is no JPEG or PNG or is too big. */
export function picture(link) {
  const found = typeof link === "string" && link.length < PICTURE_MAX * 1.4 && /^data:image\/(?:jpeg|png);base64,([A-Za-z0-9+/]+=*)$/.exec(link);
  if (!found) return null;
  let bytes;
  try {
    bytes = Uint8Array.from(atob(found[1]), (c) => c.charCodeAt(0));
  } catch {
    return null;
  }
  const jpeg = bytes[0] === 0xff && bytes[1] === 0xd8 && bytes[2] === 0xff;
  const png = bytes[0] === 0x89 && bytes[1] === 0x50 && bytes[2] === 0x4e && bytes[3] === 0x47;
  return (jpeg || png) && bytes.length <= PICTURE_MAX ? { bytes, type: jpeg ? "image/jpeg" : "image/png" } : null;
}

/** Where the reports are kept. There is one of these. */
export class Reports extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.sql = ctx.storage.sql;
    this.sql.exec("CREATE TABLE IF NOT EXISTS tickets (id TEXT PRIMARY KEY, made INTEGER NOT NULL, used INTEGER NOT NULL DEFAULT 0)");
    this.sql.exec(`CREATE TABLE IF NOT EXISTS reports (
      id INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, state TEXT NOT NULL DEFAULT 'new', kind TEXT NOT NULL,
      about TEXT NOT NULL, answers TEXT NOT NULL, details TEXT NOT NULL, contact TEXT NOT NULL, picture BLOB, picture_type TEXT)`);
    // The reports BEV hasn't posted yet, each with its code.
    this.sql.exec("CREATE TABLE IF NOT EXISTS handing (report INTEGER PRIMARY KEY, code TEXT NOT NULL, since INTEGER NOT NULL, tries INTEGER NOT NULL DEFAULT 0, next INTEGER NOT NULL)");
  }

  count(what, ...values) {
    return this.sql.exec(`SELECT COUNT(*) AS n FROM ${what}`, ...values).one().n;
  }

  /** A new ticket, or null when far too many are out already. */
  ticket() {
    const now = Date.now();
    this.sql.exec("DELETE FROM tickets WHERE made < ?", now - TICKET_LIVES);
    if (this.count("tickets") >= PER_DAY * 5) return null;
    const id = code();
    this.sql.exec("INSERT INTO tickets (id, made) VALUES (?, ?)", id, now);
    return id;
  }

  /** "ok", "used", or "none" for one that was never given out or has run out. */
  check(id) {
    if (!TICKET.test(id || "")) return "none";
    const [t] = this.sql.exec("SELECT used FROM tickets WHERE id = ? AND made >= ?", id, Date.now() - TICKET_LIVES).toArray();
    return !t ? "none" : t.used ? "used" : "ok";
  }

  /** Keeps a report and uses up its ticket. */
  async add(ticket, r) {
    const state = this.check(ticket);
    if (state !== "ok") return { kind: state === "used" ? "used" : "no_ticket" };
    const now = Date.now();
    if (this.count("reports WHERE at > ?", now - DAY) >= PER_DAY) return { kind: "full" };
    const pic = r.picture && this.sql.databaseSize < FULL && this.count("reports WHERE at > ? AND picture IS NOT NULL", now - DAY) < PICTURES_PER_DAY ? r.picture : null;
    this.sql.exec("UPDATE tickets SET used = 1 WHERE id = ?", ticket);
    const { id } = this.sql.exec("INSERT INTO reports (at, kind, about, answers, details, contact, picture, picture_type) VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
      now, r.kind, r.about, r.answers, r.details, r.contact, pic ? pic.bytes : null, pic ? pic.type : null).one();
    if (this.env.REPORTS_TO) {
      this.sql.exec("INSERT INTO handing (report, code, since, next) VALUES (?, ?, ?, ?)", id, code(), now, now);
      await this.ctx.storage.setAlarm(now);
    }
    return { id, picture: pic ? "kept" : r.picture ? "left_out" : "none" };
  }

  /** Tells BEV of the reports that are due, oldest first, and sets when to go on. */
  async alarm() {
    const now = Date.now();
    this.sql.exec("DELETE FROM handing WHERE since < ? OR report NOT IN (SELECT id FROM reports)", now - HAND_FOR);
    const due = this.sql.exec("SELECT report, code, tries FROM handing WHERE next <= ? ORDER BY tries, report LIMIT ?", now, HAND_AT_ONCE).toArray();
    for (const h of due) {
      if (await tell(this.env.REPORTS_TO, h.report, h.code)) {
        this.sql.exec("DELETE FROM handing WHERE report = ?", h.report);
        continue;
      }
      // What stopped one most likely stops the rest, so they all wait and BEV isn't asked over and
      // over. The one that was tried goes to the back, so it can't hold the others up.
      const then = Date.now() + HAND_AGAIN[Math.min(h.tries, HAND_AGAIN.length - 1)];
      this.sql.exec("UPDATE handing SET tries = tries + 1 WHERE report = ?", h.report);
      this.sql.exec("UPDATE handing SET next = ? WHERE next < ?", then, then);
      break;
    }
    const { next } = this.sql.exec("SELECT MIN(next) AS next FROM handing").one();
    if (next !== null) await this.ctx.storage.setAlarm(Math.max(next, Date.now() + 2000));
  }

  /** A report being handed over, or null when the code isn't the one made for it. */
  handed(id, given) {
    const [r] = this.sql.exec(`SELECT id, at, kind, about, answers, details, contact, picture IS NOT NULL AS has_picture
      FROM reports JOIN handing ON report = id WHERE id = ? AND code = ?`, id, given).toArray();
    return r ? { ...r, answers: JSON.parse(r.answers), has_picture: Boolean(r.has_picture) } : null;
  }

  /** Reports in the states asked for, oldest first, without their pictures. */
  list(states, after) {
    const marks = states.map(() => "?").join(",");
    return this.sql.exec(`SELECT id, at, state, kind, about, answers, details, contact, picture IS NOT NULL AS has_picture FROM reports WHERE state IN (${marks}) AND id > ? ORDER BY id LIMIT 100`, ...states, after)
      .toArray().map((r) => ({ ...r, answers: JSON.parse(r.answers), has_picture: Boolean(r.has_picture) }));
  }

  counts() {
    return Object.fromEntries(STATES.map((s) => [s, this.count("reports WHERE state = ?", s)]));
  }

  image(id) {
    const [r] = this.sql.exec("SELECT picture, picture_type FROM reports WHERE id = ? AND picture IS NOT NULL", id).toArray();
    return r ? { bytes: r.picture, type: r.picture_type } : null;
  }

  mark(id, state) {
    return this.sql.exec("UPDATE reports SET state = ? WHERE id = ? RETURNING id", state, id).toArray().length === 1;
  }

  remove(id) {
    return this.sql.exec("DELETE FROM reports WHERE id = ? RETURNING id", id).toArray().length === 1;
  }
}

const store = (env) => env.REPORTS.get(env.REPORTS.idFromName("reports"));

/** Tells BEV of one report. True once BEV says it has dealt with it. */
async function tell(to, id, given) {
  if (!to) return false;
  try {
    const got = await fetch(to, { method: "POST", redirect: "manual", headers: { "content-type": "application/json", "user-agent": "Padloom-Reports" }, body: JSON.stringify({ id, code: given }), signal: AbortSignal.timeout(60e3) });
    return got.status === 200 && (await got.json()).ok === true;
  } catch {
    return false;
  }
}

const sendPicture = (pic) => (pic ? new Response(pic.bytes, { headers: { "content-type": pic.type, "cache-control": "no-store", "x-content-type-options": "nosniff" } }) : json({ kind: "not_found" }, 404));

/** Whether an address may ask again so soon. */
async function allowed(request, env) {
  if (!env.TICKETS) return true;
  return (await env.TICKETS.limit({ key: comes(request) })).success;
}

/** Whether a request to read was signed by the reader's key in the last five minutes. */
export async function signed(request, url, body, key, now = Date.now()) {
  const at = Number(request.headers.get("x-padloom-time")), sign = request.headers.get("x-padloom-sign") || "";
  if (!key || !Number.isFinite(at) || Math.abs(now - at) > 300e3 || !/^[A-Za-z0-9+/]{86}==$/.test(sign)) return false;
  const bytes = (text) => Uint8Array.from(atob(text), (c) => c.charCodeAt(0));
  try {
    const reader = await crypto.subtle.importKey("spki", bytes(key), { name: "ECDSA", namedCurve: "P-256" }, false, ["verify"]);
    const said = new TextEncoder().encode(`${request.method}\n${url.pathname}${url.search}\n${at}\n${body}`);
    return await crypto.subtle.verify({ name: "ECDSA", hash: "SHA-256" }, reader, bytes(sign), said);
  } catch {
    return false;
  }
}

/** What was posted by the page, tidied and checked, or null when it isn't a report. */
export function read(sent) {
  if (!sent || typeof sent !== "object" || !KINDS.includes(sent.kind)) return null;
  const answers = {};
  if (sent.answers && typeof sent.answers === "object")
    for (const [asked, said] of Object.entries(sent.answers).slice(0, 8)) {
      const [a, s] = [clean(asked, 80), clean(said, 4000)];
      if (a && s) answers[a] = s;
    }
  if (!Object.keys(answers).length) return null;
  return { kind: sent.kind, about: clean(sent.about, 120), answers: JSON.stringify(answers), details: clean(sent.details, 4000), contact: clean(sent.contact, 120), picture: picture(sent.picture) };
}

/** Answers /api/report/ (making one) and /api/reports (reading them), or null for anything else. */
export async function reports(request, env, url) {
  if (url.pathname === "/api/report/ticket") {
    if (request.method !== "POST") return json({ kind: "method_not_allowed" }, 405);
    // A web page asking has these; Padloom doesn't.
    if (request.headers.has("origin") || request.headers.has("sec-fetch-site") || !/^Padloom\/\d/.test(request.headers.get("user-agent") || "")) return json({ kind: "only_from_padloom" }, 403);
    if (!(await allowed(request, env))) return json({ kind: "rate_limited" }, 429, { "retry-after": "60" });
    const ticket = await store(env).ticket();
    return ticket ? json({ ticket }) : json({ kind: "full" }, 429, { "retry-after": "3600" });
  }
  if (url.pathname === "/api/report/send") {
    if (request.method !== "POST") return json({ kind: "method_not_allowed" }, 405);
    if (request.headers.get("origin") !== url.origin) return json({ kind: "only_from_padloom" }, 403);
    if (!(await allowed(request, env))) return json({ kind: "rate_limited" }, 429, { "retry-after": "60" });
    if (Number(request.headers.get("content-length") || Infinity) > PICTURE_MAX * 1.4 + 60e3) return json({ kind: "too_big" }, 413);
    let sent = null;
    try { sent = await request.json(); } catch {}
    const report = read(sent);
    if (!report) return json({ kind: "nothing_said" }, 400);
    const kept = await store(env).add(typeof sent.ticket === "string" ? sent.ticket : "", report);
    return kept.id ? json(kept) : json(kept, kept.kind === "full" ? 429 : 403);
  }
  // BEV fetching the report it was just told of.
  if (url.pathname === "/api/report/handed" || url.pathname === "/api/report/handed/picture") {
    const given = request.headers.get("x-padloom-code") || "", id = Number(url.searchParams.get("id")) || 0;
    const report = request.method === "GET" && TICKET.test(given) && id > 0 ? await store(env).handed(id, given) : null;
    if (!report) return json({ kind: "not_found" }, 404);
    if (!url.pathname.endsWith("picture")) return json(report);
    return sendPicture(await store(env).image(id));
  }
  if (url.pathname === "/api/reports" || url.pathname.startsWith("/api/reports/")) {
    const body = request.method === "POST" ? await request.text() : "";
    if (!(await signed(request, url, body, env.REPORTS_READER))) return json({ kind: "not_found" }, 404);
    const kept = store(env);
    if (request.method === "GET" && url.pathname === "/api/reports") {
      const states = (url.searchParams.get("state") || "new").split(",").filter((s) => STATES.includes(s));
      if (!states.length) return json({ kind: "bad_state" }, 400);
      return json({ counts: await kept.counts(), reports: await kept.list(states, Number(url.searchParams.get("after")) || 0) });
    }
    if (request.method === "GET" && url.pathname === "/api/reports/picture") {
      return sendPicture(await kept.image(Number(url.searchParams.get("id")) || 0));
    }
    if (request.method === "POST" && (url.pathname === "/api/reports/mark" || url.pathname === "/api/reports/delete")) {
      let ask = {};
      try { ask = JSON.parse(body) || {}; } catch {}
      const id = Number(ask.id) || 0;
      if (url.pathname.endsWith("delete")) return json({ ok: await kept.remove(id) });
      return STATES.includes(ask.state) ? json({ ok: await kept.mark(id, ask.state) }) : json({ kind: "bad_state" }, 400);
    }
    return json({ kind: "not_found" }, 404);
  }
  return null;
}

/** padloom.app/report: the form for someone Padloom sent, and where to find it for anyone else. */
export async function page(request, env, url) {
  if (request.method !== "GET" && request.method !== "HEAD") return json({ kind: "method_not_allowed" }, 405);
  let state = url.searchParams.get("why") === "busy" ? "busy" : "none";
  const ticket = url.searchParams.get("t");
  if (ticket) {
    try { state = await store(env).check(ticket); } catch { state = "busy"; }
  }
  const got = await env.ASSETS.fetch(new URL("/report", url.origin));
  const html = (await got.text()).replace('data-state="none"', `data-state="${state}"`);
  return new Response(html, {
    status: state === "ok" ? 200 : 403,
    headers: {
      "content-type": "text/html; charset=utf-8", "cache-control": "no-store", "x-robots-tag": "noindex", "referrer-policy": "no-referrer", "x-content-type-options": "nosniff",
      "content-security-policy": "default-src 'none'; img-src 'self' data: blob:; style-src 'unsafe-inline' https://fonts.googleapis.com; font-src https://fonts.gstatic.com; script-src 'unsafe-inline'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
    },
  });
}
