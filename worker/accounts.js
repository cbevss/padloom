// Signing in to Padloom, which is optional, and what only Padloom's maker may do once signed in.
//
// Someone signs in with Discord, in their browser:
//
//   1. Padloom opens /signin with a port on that PC it is listening on and the hash of a secret
//      it keeps. The browser is sent on to Discord.
//   2. Discord sends it back to /signin/done. The Worker asks Discord who that was, and forgets
//      Discord's answer but for the four things in the accounts table.
//   3. The browser is sent to Padloom's port with a code that works once, for two minutes.
//   4. Padloom gives the code and its secret for a session of its own.
//
// The code only ever goes to the PC the browser is on, and is worth nothing without the secret.
// So a link to /signin sent to someone else signs nobody in anywhere.
//
// Discord needs no secret of Padloom's for this: the exchange is proven with PKCE instead.
// It has to know the address it sends people back to (its developer page, OAuth2, Redirects).

import { DurableObject } from "cloudflare:workers";
import { signed } from "./reports.js";

const MINUTE = 60e3, DAY = 24 * 60 * MINUTE;
const DISCORD = "https://discord.com";
/** How long someone has to say yes at Discord, and Padloom to use its code. */
const STARTED_LIVES = 10 * MINUTE, CODE_LIVES = 2 * MINUTE;
/** A session that isn't used for this long ends. */
const SESSION_LIVES = 180 * DAY;
const SESSIONS_EACH = 10, STARTED_MOST = 2000;
const HASH = /^[0-9a-f]{64}$/, TOKEN = /^[A-Za-z0-9_-]{43}$/, ID = /^\d{5,24}$/;

const json = (body, status = 200) => new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store" } });
const packed = (bytes) => btoa(String.fromCharCode(...bytes)).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
const fresh = () => packed(crypto.getRandomValues(new Uint8Array(32)));
const digest = async (text) => new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text)));
const hashed = async (text) => [...(await digest(text))].map((b) => b.toString(16).padStart(2, "0")).join("");
const line = (text, most) => (typeof text === "string" ? text.replace(/[\p{Cc}\p{Cf}]/gu, "").trim().slice(0, most) : "");

/** Where the accounts are kept. There is one of these. Codes and sessions are kept as hashes only. */
export class Accounts extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.sql = ctx.storage.sql;
    this.sql.exec(`CREATE TABLE IF NOT EXISTS accounts (
      id TEXT PRIMARY KEY, name TEXT NOT NULL, shown TEXT NOT NULL, avatar TEXT NOT NULL,
      made INTEGER NOT NULL, seen INTEGER NOT NULL, admin INTEGER NOT NULL DEFAULT 0, blocked INTEGER NOT NULL DEFAULT 0) WITHOUT ROWID`);
    this.sql.exec("CREATE TABLE IF NOT EXISTS sessions (hash TEXT PRIMARY KEY, account TEXT NOT NULL, made INTEGER NOT NULL, seen INTEGER NOT NULL) WITHOUT ROWID");
    this.sql.exec("CREATE INDEX IF NOT EXISTS sessions_by_account ON sessions (account)");
    // Sign-ins under way: first waiting for Discord, then for Padloom to bring the code.
    this.sql.exec("CREATE TABLE IF NOT EXISTS started (state TEXT PRIMARY KEY, proof TEXT NOT NULL, port INTEGER NOT NULL, secret TEXT NOT NULL, made INTEGER NOT NULL) WITHOUT ROWID");
    this.sql.exec("CREATE TABLE IF NOT EXISTS codes (hash TEXT PRIMARY KEY, account TEXT NOT NULL, secret TEXT NOT NULL, made INTEGER NOT NULL) WITHOUT ROWID");
  }

  tidy(now) {
    this.sql.exec("DELETE FROM started WHERE made < ?", now - STARTED_LIVES);
    this.sql.exec("DELETE FROM codes WHERE made < ?", now - CODE_LIVES);
    this.sql.exec("DELETE FROM sessions WHERE seen < ?", now - SESSION_LIVES);
  }

  start(state, proof, port, secret) {
    const now = Date.now();
    this.tidy(now);
    if (this.sql.exec("SELECT COUNT(*) AS n FROM started").one().n >= STARTED_MOST) return false;
    this.sql.exec("INSERT INTO started (state, proof, port, secret, made) VALUES (?, ?, ?, ?, ?)", state, proof, port, secret, now);
    return true;
  }

  /** The sign-in Discord has answered, which can't be answered again. */
  started(state) {
    return this.sql.exec("DELETE FROM started WHERE state = ? AND made >= ? RETURNING proof, port, secret", state, Date.now() - STARTED_LIVES).toArray()[0] || null;
  }

  /** Keeps who Discord says it was, and a code for them. False for someone who is blocked. */
  arrived(who, code, secret) {
    const now = Date.now();
    const { blocked } = this.sql.exec(`INSERT INTO accounts (id, name, shown, avatar, made, seen) VALUES (?, ?, ?, ?, ?, ?)
      ON CONFLICT (id) DO UPDATE SET name = excluded.name, shown = excluded.shown, avatar = excluded.avatar, seen = excluded.seen RETURNING blocked`, who.id, who.name, who.shown, who.avatar, now, now).one();
    if (blocked) return false;
    this.sql.exec("INSERT INTO codes (hash, account, secret, made) VALUES (?, ?, ?, ?)", code, who.id, secret, now);
    return true;
  }

  /** Swaps a code for a session. A code tried with the wrong secret is used up too. */
  trade(code, secret, session) {
    const now = Date.now();
    const [c] = this.sql.exec("DELETE FROM codes WHERE hash = ? AND made >= ? RETURNING account, secret", code, now - CODE_LIVES).toArray();
    if (!c || c.secret !== secret) return null;
    this.sql.exec("INSERT INTO sessions (hash, account, made, seen) VALUES (?, ?, ?, ?)", session, c.account, now, now);
    this.sql.exec("DELETE FROM sessions WHERE account = ? AND hash NOT IN (SELECT hash FROM sessions WHERE account = ? ORDER BY hash = ? DESC, seen DESC LIMIT ?)", c.account, c.account, session, SESSIONS_EACH);
    return this.of(session);
  }

  /** Whose session this is, or null. */
  of(session) {
    const now = Date.now();
    const [a] = this.sql.exec("SELECT id, name, shown, avatar, admin, sessions.seen AS last FROM sessions JOIN accounts ON id = account WHERE hash = ? AND sessions.seen >= ? AND blocked = 0", session, now - SESSION_LIVES).toArray();
    if (!a) return null;
    // Written down once a day at most.
    if (now - a.last > DAY) {
      this.sql.exec("UPDATE sessions SET seen = ? WHERE hash = ?", now, session);
      this.sql.exec("UPDATE accounts SET seen = ? WHERE id = ?", now, a.id);
    }
    return { id: a.id, name: a.name, shown: a.shown, avatar: a.avatar, admin: Boolean(a.admin) };
  }

  leave(session) {
    this.sql.exec("DELETE FROM sessions WHERE hash = ?", session);
  }

  leaveAll(id) {
    this.sql.exec("DELETE FROM sessions WHERE account = ?", id);
    this.sql.exec("DELETE FROM codes WHERE account = ?", id);
  }

  remove(id) {
    this.leaveAll(id);
    return this.sql.exec("DELETE FROM accounts WHERE id = ? RETURNING id", id).toArray().length === 1;
  }

  block(id, blocked) {
    if (blocked) this.leaveAll(id);
    return this.sql.exec("UPDATE accounts SET blocked = ? WHERE id = ? RETURNING id", blocked ? 1 : 0, id).toArray().length === 1;
  }

  /** Only by the holder of the key (tools/accounts.mjs): nobody can be made an admin from Padloom. */
  setAdmin(id, admin) {
    return this.sql.exec("UPDATE accounts SET admin = ? WHERE id = ? RETURNING id", admin ? 1 : 0, id).toArray().length === 1;
  }

  /** Accounts with this in their name, or with this id; the latest to be seen first. */
  find(part, most = 20) {
    const like = `%${part.toLowerCase().replace(/[\\%_]/g, "\\$&")}%`;
    return this.sql.exec(`SELECT id, name, shown, avatar, made, seen, admin, blocked, (SELECT COUNT(*) FROM sessions WHERE account = id) AS sessions
      FROM accounts WHERE id = ? OR LOWER(name) LIKE ? ESCAPE '\\' OR LOWER(shown) LIKE ? ESCAPE '\\' ORDER BY seen DESC LIMIT ?`, part, like, like, most).toArray().map((a) => ({ ...a, admin: Boolean(a.admin), blocked: Boolean(a.blocked) }));
  }

  count() {
    return this.sql.exec("SELECT COUNT(*) AS n FROM accounts").one().n;
  }
}

export const accounts = (env) => env.ACCOUNTS.get(env.ACCOUNTS.idFromName("accounts"));

async function allowed(limit, request) {
  return !limit || (await limit.limit({ key: request.headers.get("cf-connecting-ip") || "unknown" })).success;
}

const away = (to, cookie) => new Response(null, { status: 302, headers: { location: to, "cache-control": "no-store", "referrer-policy": "no-referrer", ...(cookie ? { "set-cookie": cookie } : {}) } });
/** Keeps a sign-in to the browser it was started in. */
const cookie = (state, lives) => `__Secure-signin=${state}; Path=/signin; Max-Age=${lives}; HttpOnly; Secure; SameSite=Lax`;

/** Who Discord says it was, or null. What Discord gave is used for this one question and then handed back. */
async function whoWas(env, code, proof, to) {
  const at = env.DISCORD_API || DISCORD, form = (fields) => ({ method: "POST", headers: { "content-type": "application/x-www-form-urlencoded" }, body: new URLSearchParams(fields), signal: AbortSignal.timeout(15e3) });
  const got = await fetch(`${at}/api/oauth2/token`, form({ client_id: env.DISCORD_APP, grant_type: "authorization_code", code, redirect_uri: to, code_verifier: proof }));
  if (!got.ok) {
    console.log("Discord wouldn't take the code:", got.status, (await got.text()).slice(0, 200));
    return null;
  }
  const { access_token: token } = await got.json();
  const answer = await fetch(`${at}/api/users/@me`, { headers: { authorization: `Bearer ${token}` }, signal: AbortSignal.timeout(15e3) });
  const user = answer.ok ? await answer.json() : null;
  try { await (await fetch(`${at}/api/oauth2/token/revoke`, form({ client_id: env.DISCORD_APP, token, token_type_hint: "access_token" }))).body?.cancel(); } catch {}
  if (!user || !ID.test(user.id)) return null;
  const name = line(user.username, 40);
  return { id: user.id, name, shown: line(user.global_name, 40) || name, avatar: /^\w{1,64}$/.test(user.avatar || "") ? user.avatar : "" };
}

/** Answers /signin and /signin/done, where the browser goes. */
export async function signIn(request, env, url) {
  if (request.method !== "GET") return json({ kind: "method_not_allowed" }, 405);
  const back = `${url.origin}/signin/done`, end = (how) => away(`${url.origin}/signed-in#${how}`, cookie("", 0));
  if (!(await allowed(env.SIGNINS, request))) return end("busy");
  if (url.pathname === "/signin") {
    const port = Number(url.searchParams.get("port")), secret = url.searchParams.get("secret") || "";
    if (!Number.isInteger(port) || port < 1024 || port > 65535 || !HASH.test(secret)) return end("app");
    const state = fresh(), proof = fresh();
    if (!(await accounts(env).start(state, proof, port, secret))) return end("busy");
    const ask = new URLSearchParams({ response_type: "code", client_id: env.DISCORD_APP, scope: "identify", redirect_uri: back, state, code_challenge: packed(await digest(proof)), code_challenge_method: "S256" });
    return away(`${env.DISCORD_API || DISCORD}/oauth2/authorize?${ask}`, cookie(state, STARTED_LIVES / 1000));
  }
  const state = url.searchParams.get("state") || "";
  if (!TOKEN.test(state) || !(request.headers.get("cookie") || "").split(/; */).includes(`__Secure-signin=${state}`)) return end("again");
  const begun = await accounts(env).started(state);
  if (!begun) return end("again");
  // From here on Padloom is told how it went, on the port it is listening on.
  const tell = (what) => away(`http://127.0.0.1:${begun.port}/signin?${new URLSearchParams(what)}`, cookie("", 0));
  const code = url.searchParams.get("code");
  if (!code) return tell({ error: url.searchParams.get("error") === "access_denied" ? "denied" : "failed" });
  let who = null;
  try { who = await whoWas(env, code, begun.proof, back); } catch {}
  if (!who) return tell({ error: "failed" });
  const once = fresh();
  return tell((await accounts(env).arrived(who, await hashed(once), begun.secret)) ? { code: once } : { error: "blocked" });
}

/** The session a request comes with, as it is kept, or null. */
async function sessionOf(request) {
  const [, token] = /^Bearer ([A-Za-z0-9_-]{43})$/.exec(request.headers.get("authorization") || "") || [];
  return token ? await hashed(token) : null;
}

/** The admin a request comes from, or null. */
export async function adminOf(request, env) {
  const session = await sessionOf(request), who = session && (await accounts(env).of(session));
  return who?.admin ? who : null;
}

/** Answers /api/account/, which Padloom asks once someone is signing in or signed in. */
export async function account(request, env, url) {
  if (!(await allowed(url.pathname === "/api/account/session" ? env.SIGNINS : env.SEARCHES, request))) return json({ kind: "rate_limited" }, 429);
  const kept = accounts(env);
  if (url.pathname === "/api/account/session" && request.method === "POST") {
    let sent = {};
    try { sent = (await request.json()) || {}; } catch {}
    if (!TOKEN.test(sent.code) || !TOKEN.test(sent.secret)) return json({ kind: "bad_code" }, 400);
    const token = fresh(), who = await kept.trade(await hashed(sent.code), await hashed(sent.secret), await hashed(token));
    return who ? json({ token, account: who }) : json({ kind: "bad_code" }, 400);
  }
  const session = await sessionOf(request), who = session && (await kept.of(session));
  if (!who) return json({ kind: "signed_out" }, 401);
  if (url.pathname === "/api/account" && request.method === "GET") return json({ account: who });
  if (url.pathname === "/api/account/leave" && request.method === "POST") {
    await kept.leave(session);
    return json({ ok: true });
  }
  if (url.pathname === "/api/account/delete" && request.method === "POST") return json({ ok: await kept.remove(who.id) });
  return json({ kind: "not_found" }, 404);
}

/** What an admin asks for one account. They can't shut themselves out. */
export async function treat(env, admin, id, what) {
  if (!ID.test(id || "") || id === admin.id) return false;
  const kept = accounts(env);
  if (what === "leave") await kept.leaveAll(id);
  else if (what === "block" || what === "unblock") return kept.block(id, what === "block");
  else if (what === "delete") return kept.remove(id);
  else return false;
  return true;
}

/** Answers /api/accounts for the holder of the key (tools/accounts.mjs). Null for anyone else. */
export async function owner(request, env, url) {
  const body = request.method === "POST" ? await request.text() : "";
  if (!(await signed(request, url, body, env.REPORTS_READER))) return null;
  const kept = accounts(env);
  if (request.method === "GET" && url.pathname === "/api/accounts") return { count: await kept.count(), accounts: await kept.find(url.searchParams.get("find") || "", 100) };
  if (request.method !== "POST" || url.pathname !== "/api/accounts/admin") return null;
  let ask = {};
  try { ask = JSON.parse(body) || {}; } catch {}
  return { ok: ID.test(ask.id || "") && (await kept.setAdmin(ask.id, ask.admin === true)) };
}
