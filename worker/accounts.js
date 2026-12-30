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
// Signing in to claim a Siege profile (claims.js) is the same with for=claim added in step 1. Then
// Discord is also asked which PlayStation and Xbox accounts are theirs, and the answer is kept for
// that one session, for ten minutes.
//
// Discord needs no secret of Padloom's for this: the exchange is proven with PKCE instead.
// It has to know the address it sends people back to (its developer page, OAuth2, Redirects).

import { DurableObject } from "cloudflare:workers";
import { asks } from "./links.js";
import { CHECK_LIVES, Owned } from "./owned.js";
import { signed } from "./reports.js";
import { Friends } from "./ubisoft.js";

const MINUTE = 60e3, DAY = 24 * 60 * MINUTE;
const DISCORD = "https://discord.com";
/** How long someone has to say yes at Discord, and Padloom to use its code. */
const STARTED_LIVES = 10 * MINUTE, CODE_LIVES = 2 * MINUTE;
/** A session that isn't used for this long ends. */
const SESSION_LIVES = 180 * DAY;
const SESSIONS_EACH = 10, STARTED_MOST = 2000;
/** The connections at Discord that say something about a Siege profile, and the most of them that are kept. */
const CONSOLES = ["playstation", "xbox"], CONNECTIONS_MOST = 10;
const HASH = /^[0-9a-f]{64}$/, TOKEN = /^[A-Za-z0-9_-]{43}$/, ID = /^\d{5,24}$/;

const json = (body, status = 200) => new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store" } });
const packed = (bytes) => btoa(String.fromCharCode(...bytes)).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
export const fresh = () => packed(crypto.getRandomValues(new Uint8Array(32)));
const digest = async (text) => new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text)));
export const hashed = async (text) => [...(await digest(text))].map((b) => b.toString(16).padStart(2, "0")).join("");
export const line = (text, most) => (typeof text === "string" ? text.replace(/[\p{Cc}\p{Cf}]/gu, "").trim().slice(0, most) : "");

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
    // Whether a sign-in is for claiming a Siege profile, and what Discord then said of their connections.
    this.column("started", "claim", "INTEGER NOT NULL DEFAULT 0");
    this.column("codes", "links", "TEXT");
    this.owned = new Owned(ctx.storage);
    this.friends = new Friends(this.sql, env);
  }

  column(table, name, type) {
    if (!this.sql.exec(`SELECT 1 FROM pragma_table_info('${table}') WHERE name = '${name}'`).toArray().length) this.sql.exec(`ALTER TABLE ${table} ADD COLUMN ${name} ${type}`);
  }

  tidy(now) {
    this.sql.exec("DELETE FROM started WHERE made < ?", now - STARTED_LIVES);
    this.sql.exec("DELETE FROM codes WHERE made < ?", now - CODE_LIVES);
    this.sql.exec("DELETE FROM sessions WHERE seen < ?", now - SESSION_LIVES);
    this.owned.tidy(now);
  }

  /** Comes back to clear away what Discord said of someone's connections as soon as it has run out, and to stay signed in at Ubisoft. */
  async wake() {
    const { code } = this.sql.exec("SELECT MIN(made) + ? AS code FROM codes WHERE links IS NOT NULL", CODE_LIVES).one(), ends = [code, this.owned.due(), this.friends.due()].filter((at) => at !== null);
    if (!ends.length) return;
    const at = Math.max(Math.min(...ends), Date.now()) + 1000, set = await this.ctx.storage.getAlarm();
    if (set === null || set > at) await this.ctx.storage.setAlarm(at);
  }

  async alarm() {
    this.tidy(Date.now());
    await this.friends.wake();
    await this.settle();
  }

  /** After sessions or claims have ended: what went with them ends too, and nobody is shown in a match by them any more. */
  async settle() {
    // Where a match can't be told, that runs out by itself in less than a minute.
    await Promise.allSettled(this.owned.ended().map(async ({ session, game }) => inMatch(this.env, game).gone(session)));
    await this.wake();
  }

  start(state, proof, port, secret, claim = false) {
    const now = Date.now();
    this.tidy(now);
    if (this.sql.exec("SELECT COUNT(*) AS n FROM started").one().n >= STARTED_MOST) return false;
    this.sql.exec("INSERT INTO started (state, proof, port, secret, made, claim) VALUES (?, ?, ?, ?, ?, ?)", state, proof, port, secret, now, claim ? 1 : 0);
    return true;
  }

  /** The sign-in Discord has answered, which can't be answered again. */
  started(state) {
    return this.sql.exec("DELETE FROM started WHERE state = ? AND made >= ? RETURNING proof, port, secret, claim", state, Date.now() - STARTED_LIVES).toArray()[0] || null;
  }

  /** Keeps who Discord says it was, and a code for them. False for someone who is blocked. */
  async arrived(who, code, secret, links = null) {
    const now = Date.now();
    const { blocked } = this.sql.exec(`INSERT INTO accounts (id, name, shown, avatar, made, seen) VALUES (?, ?, ?, ?, ?, ?)
      ON CONFLICT (id) DO UPDATE SET name = excluded.name, shown = excluded.shown, avatar = excluded.avatar, seen = excluded.seen RETURNING blocked`, who.id, who.name, who.shown, who.avatar, now, now).one();
    if (blocked) return false;
    this.sql.exec("INSERT INTO codes (hash, account, secret, made, links) VALUES (?, ?, ?, ?, ?)", code, who.id, secret, now, links && JSON.stringify(links));
    if (links) await this.wake();
    return true;
  }

  /** Swaps a code for a session. A code tried with the wrong secret is used up too. */
  async trade(code, secret, session) {
    const now = Date.now();
    const [c] = this.sql.exec("DELETE FROM codes WHERE hash = ? AND made >= ? RETURNING account, secret, links", code, now - CODE_LIVES).toArray();
    if (!c || c.secret !== secret) return null;
    this.sql.exec("INSERT INTO sessions (hash, account, made, seen) VALUES (?, ?, ?, ?)", session, c.account, now, now);
    this.sql.exec("DELETE FROM sessions WHERE account = ? AND hash NOT IN (SELECT hash FROM sessions WHERE account = ? ORDER BY hash = ? DESC, seen DESC LIMIT ?)", c.account, c.account, session, SESSIONS_EACH);
    if (c.links) this.owned.connect(session, JSON.parse(c.links));
    await this.settle();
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

  async leave(session) {
    this.sql.exec("DELETE FROM sessions WHERE hash = ?", session);
    await this.settle();
  }

  out(id) {
    this.sql.exec("DELETE FROM sessions WHERE account = ?", id);
    this.sql.exec("DELETE FROM codes WHERE account = ?", id);
  }

  async leaveAll(id) {
    this.out(id);
    await this.settle();
  }

  async remove(id) {
    this.out(id);
    this.owned.erase(id);
    const was = this.sql.exec("DELETE FROM accounts WHERE id = ? RETURNING id", id).toArray().length === 1;
    await this.settle();
    return was;
  }

  async block(id, blocked) {
    if (blocked) this.out(id);
    const done = this.sql.exec("UPDATE accounts SET blocked = ? WHERE id = ? RETURNING id", blocked ? 1 : 0, id).toArray().length === 1;
    await this.settle();
    return done;
  }

  /** What someone signed in does about the Siege profiles they own: `what` is one of owned.js's. Null once the session has ended. */
  async mine(session, what, ...told) {
    const who = this.of(session);
    if (!who) return null;
    const said = this.owned[what](who.id, session, ...told);
    await this.settle();
    return said;
  }

  /** The Siege profiles the owner of a session has, and whether `profile` is somebody else's, for the match it is in (presence.js). Null once it has ended. */
  async holds(session, match, profile, share = true) {
    const who = this.of(session);
    if (!who) return null;
    const all = this.owned.holds(who.id, session, match, profile, share);
    await this.wake();
    return all;
  }

  claimed(profile) {
    return this.owned.claimed(profile);
  }

  seen(ids) {
    return this.owned.seen(ids);
  }

  /**
   * What goes by the friends of Padloom's Ubisoft account (ubisoft.js), for someone claiming a profile:
   * "ask" before they send a request, "look" whether it has come, and "claim" once it has.
   */
  async friend(session, what, ...told) {
    const who = this.of(session);
    if (!who) return null;
    if (what === "claim") {
      const said = await this.mine(session, "befriend", ...told);
      if (said?.claim) await this.friends.clear(told[0]);
      return said;
    }
    if (what === "look") {
      const [user] = told, now = this.owned.asking(who.id, session, user);
      if (now.error || now.claim || now.asked.state === "here") return now;
      let there;
      try { there = await this.friends.has(user); } catch { return { ...now, late: true }; }
      const said = await this.mine(session, "arrived", user, there, this.friends.kept()?.me || "");
      if (said?.error === "contested") await this.friends.clear(user);
      return said;
    }
    const [hash, target, name] = told;
    let was;
    // Whether one is there already has to be known before it is said that one is to come.
    try { was = await this.friends.has(target.user, true); } catch { return { error: "provider" }; }
    return this.mine(session, "ask", hash, target, name, this.friends.about().name, this.friends.kept()?.me || "", was);
  }

  /** How the Ubisoft account that friend requests go to is doing. */
  ubisoft() {
    return this.friends.about();
  }

  /** The friend requests that account has now, counted. */
  requests() {
    return this.friends.count();
  }

  /** The maker signs that account in, with what Ubisoft gave them for it, or out. */
  async setUbisoft(admin, { out = false, remember, ticket, session }) {
    const said = out === true ? this.friends.signOut() : await this.friends.signIn({ remember: remember ?? null, ticket: ticket ?? null, session: session ?? null });
    this.owned.note(admin, out === true ? "ubisoft_out" : "ubisoft_in", "", said.ok ? "ok" : said.problem);
    await this.wake();
    return said;
  }

  /** What an admin does about claims: reads the disputes, closes one, or takes a claim away. Nobody can be given one. */
  disputes(admin) {
    this.owned.note(admin, "disputes", "", "ok");
    return this.owned.disputes();
  }

  close(admin, id) {
    const done = this.owned.close(id);
    this.owned.note(admin, "close", "", done ? "ok" : "not_found");
    return done;
  }

  async release(admin, user, claimed = null) {
    const done = this.owned.free(user, claimed);
    this.owned.note(admin, "release", user, done ? "ok" : "not_found");
    await this.settle();
    return done;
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
/** Who is using Padloom in one match (presence.js). */
export const inMatch = (env, match) => env.PRESENCE.get(env.PRESENCE.idFromName(match));

/** The address a request came from, or for IPv6 its first half: whoever has one of those has all that begin like it. */
export function comes(request) {
  const at = request.headers.get("cf-connecting-ip") || "unknown";
  if (!at.includes(":") || at.includes(".")) return at;
  const [head, tail] = at.toLowerCase().split("::"), first = head ? head.split(":") : [], last = tail ? tail.split(":") : [];
  return [...first, ...Array(Math.max(0, 8 - first.length - last.length)).fill("0"), ...last].slice(0, 4).map((p) => p.replace(/^0+(?=.)/, "")).join(":");
}

export async function allowed(limit, request) {
  return !limit || (await limit.limit({ key: comes(request) })).success;
}

const away = (to, cookie) => new Response(null, { status: 302, headers: { location: to, "cache-control": "no-store", "referrer-policy": "no-referrer", ...(cookie ? { "set-cookie": cookie } : {}) } });
/** Keeps a sign-in to the browser it was started in. */
const cookie = (state, lives) => `__Secure-signin=${state}; Path=/signin; Max-Age=${lives}; HttpOnly; Secure; SameSite=Lax`;

/** The PlayStation and Xbox accounts Discord has for someone, or null when it couldn't say. */
async function consoles(at, token) {
  try {
    const answer = await fetch(`${at}/api/users/@me/connections`, { headers: { authorization: `Bearer ${token}` }, signal: AbortSignal.timeout(15e3) });
    const all = answer.ok ? await answer.json() : null;
    if (!Array.isArray(all)) return null;
    return all.filter((c) => c && CONSOLES.includes(c.type) && typeof c.id === "string" && /^[\w-]{1,64}$/.test(c.id)).slice(0, CONNECTIONS_MOST)
      .map((c) => ({ type: c.type, id: c.id, name: line(c.name, 64), verified: c.verified === true, revoked: Boolean(c.revoked) }));
  } catch {
    return null;
  }
}

/**
 * Who Discord says it was, or null. What Discord gave is used for this one question and then handed
 * back. When it is to claim a Siege profile, their connections are asked for too, if they allowed it.
 */
async function whoWas(env, code, proof, to, claim) {
  const at = env.DISCORD_API || DISCORD, form = (fields) => ({ method: "POST", headers: { "content-type": "application/x-www-form-urlencoded" }, body: new URLSearchParams(fields), signal: AbortSignal.timeout(15e3) });
  const got = await fetch(`${at}/api/oauth2/token`, form({ client_id: env.DISCORD_APP, grant_type: "authorization_code", code, redirect_uri: to, code_verifier: proof }));
  if (!got.ok) {
    console.log("Discord wouldn't take the code:", got.status, (await got.text()).slice(0, 200));
    return null;
  }
  const { access_token: token, scope } = await got.json();
  let user = null, links = null;
  // Whatever goes wrong from here on, the key is still handed back.
  try {
    const answer = await fetch(`${at}/api/users/@me`, { headers: { authorization: `Bearer ${token}` }, signal: AbortSignal.timeout(15e3) });
    user = answer.ok ? await answer.json() : null;
  } catch {}
  if (user && claim) {
    // Only what was granted counts, not what was asked for.
    const granted = typeof scope === "string" && scope.split(" ").includes("connections"), list = granted ? await consoles(at, token) : [];
    if (list) links = { state: granted ? "ready" : "denied", until: Date.now() + CHECK_LIVES, list };
  }
  try { await (await fetch(`${at}/api/oauth2/token/revoke`, form({ client_id: env.DISCORD_APP, token, token_type_hint: "access_token" }))).body?.cancel(); } catch {}
  if (!user || !ID.test(user.id)) return null;
  const name = line(user.username, 40);
  return { id: user.id, name, shown: line(user.global_name, 40) || name, avatar: /^\w{1,64}$/.test(user.avatar || "") ? user.avatar : "", links };
}

/** Answers /signin and /signin/done, where the browser goes. */
export async function signIn(request, env, url) {
  if (request.method !== "GET") return json({ kind: "method_not_allowed" }, 405);
  const back = `${url.origin}/signin/done`, end = (how) => away(`${url.origin}/signed-in#${how}`, cookie("", 0));
  if (!(await allowed(env.SIGNINS, request))) return end("busy");
  if (url.pathname === "/signin") {
    const port = Number(url.searchParams.get("port")), secret = url.searchParams.get("secret") || "";
    if (!Number.isInteger(port) || port < 1024 || port > 65535 || !HASH.test(secret)) return end("app");
    const state = fresh(), proof = fresh(), claim = url.searchParams.get("for") === "claim" && asks(env);
    if (!(await accounts(env).start(state, proof, port, secret, claim))) return end("busy");
    const ask = new URLSearchParams({ response_type: "code", client_id: env.DISCORD_APP, scope: claim ? "identify connections" : "identify", redirect_uri: back, state, code_challenge: packed(await digest(proof)), code_challenge_method: "S256" });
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
  try { who = await whoWas(env, code, begun.proof, back, Boolean(begun.claim)); } catch {}
  if (!who) return tell({ error: "failed" });
  const once = fresh(), { links, ...them } = who;
  return tell((await accounts(env).arrived(them, await hashed(once), begun.secret, links)) ? { code: once } : { error: "blocked" });
}

/** The session a request comes with, as it is kept, or null. */
export async function sessionOf(request) {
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
