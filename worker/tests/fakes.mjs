// A made-up world for the Worker's own code to run in: Discord, stats.cc and a service that knows
// which accounts are linked, with stand-ins for what Cloudflare gives it and a clock that only moves
// when it is told to. Nothing here goes out to the internet.
//
// Run the tests with: node --test worker/tests/

import assert from "node:assert/strict";
import { createHash, randomBytes } from "node:crypto";
import { registerHooks } from "node:module";
import { DatabaseSync } from "node:sqlite";
import { mock } from "node:test";

registerHooks({
  resolve: (what, context, next) => (what === "cloudflare:workers" ? { url: "data:text/javascript,export class DurableObject { constructor(ctx, env) { this.ctx = ctx; this.env = env; } }", format: "module", shortCircuit: true } : next(what, context)),
});
mock.timers.enable({ apis: ["Date", "setTimeout"], now: Date.UTC(2026, 11, 27) });

const worker = await import("../index.js");
export const { BANNERS } = await import("../claims.js");
export const { recheck: forgetHidden } = await import("../players.js");

export const SECOND = 1000, MINUTE = 60 * SECOND, SITE = "https://padloom.test";
const UPSTREAM = "https://stats.test/siege/v2", DISCORD = "https://discord.test", LINKS = "https://links.test/linked", UBISOFT = "https://ubisoft.test";
/** The Ubisoft account that is Padloom's own. */
export const FRIEND = { me: "99999999-0000-4000-8000-000000000099", name: "Padloom-Claims" };
export const LOGIN = { email: "claims@example.test", password: "a p\u00e5ssword: made up" };
/** A made-up uuid for each number. */
export const id = (n) => `${String(n).padStart(8, "0")}-0000-4000-8000-${String(n).padStart(12, "0")}`;
const sha256 = (text) => createHash("sha256").update(text).digest("hex");
const secret = () => randomBytes(32).toString("base64url");

/** A Durable Object's SQLite, on Node's own. */
function storage() {
  const db = new DatabaseSync(":memory:");
  let depth = 0;
  const kept = {
    alarm: null,
    sql: {
      exec(text, ...values) {
        const rows = db.prepare(text).all(...values).map((r) => ({ ...r }));
        return { toArray: () => rows, one: () => (assert.equal(rows.length, 1, text), rows[0]), rowsWritten: 1 };
      },
    },
    transactionSync(does) {
      const at = `t${++depth}`;
      db.exec(`SAVEPOINT ${at}`);
      try {
        const said = does();
        db.exec(`RELEASE ${at}`);
        return said;
      } catch (e) {
        db.exec(`ROLLBACK TO ${at}; RELEASE ${at}`);
        throw e;
      } finally {
        depth--;
      }
    },
    getAlarm: async () => kept.alarm,
    setAlarm: async (at) => void (kept.alarm = Number(at)),
  };
  return kept;
}

/** A Durable Object namespace: only what a class defines can be called, everything is copied on the way, and an object can be cleared out of memory. */
function namespace(Class, env) {
  const all = new Map();
  const of = (name) => {
    if (!all.has(name)) all.set(name, { storage: storage(), object: null });
    const kept = all.get(name);
    kept.object ||= new Class({ storage: kept.storage }, env);
    return kept;
  };
  return {
    idFromName: (name) => name,
    get: (name) => new Proxy({}, {
      get: (_, what) => (what === "then" ? undefined : async (...told) => {
        const { object } = of(name);
        assert.ok(!Object.hasOwn(object, what) && typeof object[what] === "function" && what !== "constructor", `${String(what)} can't be called from outside`);
        return structuredClone(await object[what](...structuredClone(told)));
      }),
    }),
    all, of,
    evict: (name) => void (all.get(name).object = null),
  };
}

/** Limits as Cloudflare's are, but only where a test asks for them. */
const limit = (most) => {
  const asked = new Map();
  return { limit: async ({ key }) => ({ success: (asked.set(key, (asked.get(key) || 0) + 1), asked.get(key) <= most) }) };
};

const timedOut = () => Promise.reject(new DOMException("The operation was aborted due to timeout", "TimeoutError"));
const said = (body, status = 200) => new Response(JSON.stringify(body), { status });

/** Everything there is. `linked: false` is how padloom.app is set up today: with nobody to ask what is linked. */
export function world({ linked = true, limits = {} } = {}) {
  const cache = new Map(), waits = [];
  const w = {
    /** Discord users by id, each with the connections Discord has for them. */
    users: new Map(),
    /** What stats.cc knows, by profile id. */
    profiles: new Map(),
    /** What the links service knows: "playstation:<stable id>" to a Ubisoft account. */
    links: new Map(),
    /** How each of them is doing: "ok", "down", "late", "odd", or for Discord "silent" about who it is. */
    discord: "ok", stats: "ok", linker: "ok", ubisoft: "ok",
    /** The friends of Padloom's Ubisoft account, by id, each with how it stands. And the tickets Ubisoft takes. */
    friends: new Map(), tickets: new Set(), remembered: new Set(), lasting: true,
    /** What its password is, how Ubisoft takes it ("ok", "code", "blocked", "limited"), and how often it was given. */
    password: LOGIN.password, login: "ok", logins: 0,
    /** Discord's keys given out and handed back, and all that was asked of anyone. */
    tokens: new Map(), revoked: [], asked: [], codes: new Map(),
  };
  const env = w.env = {
    STATS_CC_KEY: "made-up", STATS_CC_API: UPSTREAM, DISCORD_API: DISCORD, DISCORD_APP: "1", UBISOFT_API: UBISOFT, NAMES_KEPT_HOURS: "720",
    ...(linked ? { PLATFORM_LINKS: LINKS, PLATFORM_LINKS_KEY: "links-key" } : {}),
    ...Object.fromEntries(Object.entries(limits).map(([name, most]) => [name, limit(most)])),
    ASSETS: { fetch: async () => new Response("a page") },
  };
  Object.assign(env, { ACCOUNTS: namespace(worker.Accounts, env), PLAYERS: namespace(worker.Players, env), PRESENCE: namespace(worker.Presence, env) });
  forgetHidden();

  globalThis.caches = { default: {
    match: async (r) => { const hit = cache.get(r.url); return hit && hit.until > Date.now() ? new Response(hit.text, { status: hit.status }) : undefined; },
    put: async (r, a) => void cache.set(r.url, { text: await a.text(), status: a.status, until: Date.now() + 1000 * Number(/max-age=(\d+)/.exec(a.headers.get("cache-control"))[1]) }),
  } };

  const discord = (path, options) => {
    const form = options.body instanceof URLSearchParams ? Object.fromEntries(options.body) : {}, token = (options.headers.authorization || "").replace("Bearer ", "");
    if (path === "/api/oauth2/token") {
      const given = w.codes.get(form.code);
      w.codes.delete(form.code);
      if (!given || createHash("sha256").update(form.code_verifier).digest("base64url") !== given.challenge) return said({ error: "invalid_grant" }, 400);
      const key = secret();
      w.tokens.set(key, given);
      return said({ access_token: key, token_type: "Bearer", refresh_token: secret(), scope: given.scope });
    }
    if (path === "/api/oauth2/token/revoke") return w.revoked.push(form.token), w.tokens.delete(form.token), said({});
    const given = w.tokens.get(token);
    if (!given) return said({ message: "401: Unauthorized" }, 401);
    const user = w.users.get(given.user);
    if (path === "/api/users/@me" && w.discord === "silent") return timedOut();
    if (path === "/api/users/@me") return said({ id: given.user, username: user.name, global_name: user.shown, avatar: null, email: "nobody@example.test" });
    if (path === "/api/users/@me/connections") {
      if (w.discord === "down") return said({ message: "Internal" }, 500);
      if (w.discord === "late") return timedOut();
      if (w.discord === "odd") return said({ list: [] });
      return given.scope.split(" ").includes("connections") ? said(user.connections) : said({ message: "Missing Access" }, 401);
    }
    return assert.fail(`Discord has no ${path}`);
  };
  const stats = (path) => {
    if (w.stats === "down") return said({ kind: "internal" }, 500);
    if (w.stats === "late") return timedOut();
    if (w.stats === "odd") return new Response("<html>");
    const p = w.profiles.get(path.replace("/siege/v2/profiles/", ""));
    return p ? said(p) : said({ kind: "unknown_profile" }, 404);
  };
  const linker = (options) => {
    assert.equal(options.headers.authorization, "Bearer links-key");
    const ask = JSON.parse(options.body);
    assert.deepEqual(Object.keys(ask).sort(), ["id", "type"], "only a type and a stable id are ever asked about");
    if (w.linker === "down") return said({}, 503);
    if (w.linker === "late") return timedOut();
    if (w.linker === "odd") return said({ ...ask, ubisoft: "Nordwind" });
    if (w.linker === "other") return said({ ...ask, id: "someone-else", ubisoft: w.links.get(`${ask.type}:${ask.id}`) ?? null });
    return said({ ...ask, ubisoft: w.links.get(`${ask.type}:${ask.id}`) ?? null });
  };
  const ubisoft = (path, options) => {
    const { authorization = "", "ubi-appid": app, "ubi-sessionid": session } = options.headers;
    assert.match(app, /^[0-9a-f-]{36}$/);
    if (w.ubisoft === "down") return said({ httpCode: 503 }, 503);
    if (w.ubisoft === "late") return timedOut();
    if (w.ubisoft === "odd") return new Response("<html>");
    if (path === "/v3/profiles/sessions") {
      assert.deepEqual([options.method, JSON.parse(options.body)], ["POST", { rememberMe: true }]);
      if (w.ubisoft === "limited") return said({ httpCode: 429 }, 429);
      const [, kind, text] = /^(rm_v1|Ubi_v1) t=(\S+)$/.exec(authorization) || [], [, plain] = /^Basic (\S+)$/.exec(authorization) || [];
      if (plain) {
        w.logins++;
        if (w.login === "blocked") return said({ httpCode: 409 }, 409);
        if (w.login === "limited") return said({ httpCode: 429 }, 429);
        if (Buffer.from(plain, "base64").toString() !== `${LOGIN.email}:${w.password}`) return said({ httpCode: 401, message: "Invalid credentials" }, 401);
        if (w.login === "code") return said({ ticket: null, twoFactorAuthenticationTicket: secret() });
      } else if (!(kind === "rm_v1" ? w.remembered : w.tickets).has(text) || w.ubisoft === "refused") return said({ httpCode: 401, message: "Invalid credentials" }, 401);
      const ticket = secret(), remember = secret();
      w.tickets.add(ticket);
      w.remembered.add(remember);
      return said({ ticket, sessionId: "a-session", profileId: FRIEND.me, userId: FRIEND.me, nameOnPlatform: FRIEND.name, expiration: new Date(Date.now() + 180 * MINUTE).toISOString(), rememberMeTicket: w.lasting ? remember : null });
    }
    if (!w.tickets.has(authorization.replace("Ubi_v1 t=", "")) || session !== "a-session") return said({ httpCode: 401, message: "Invalid ticket" }, 401);
    if (w.ubisoft === "friendless") return said({ httpCode: 403 }, 403);
    if (options.method === "GET" && path === `/v3/profiles/${FRIEND.me}/friends`) return said({ friends: [...w.friends].map(([pid, state]) => ({ pid: pid.toUpperCase(), state, isFavorite: false })) });
    const [, gone] = new RegExp(`^/v3/profiles/${FRIEND.me}/friends/(.+)$`).exec(path) || [];
    if (options.method === "DELETE" && gone) return w.friends.delete(gone) ? new Response(null, { status: 200 }) : said({ httpCode: 404 }, 404);
    return assert.fail(`Ubisoft has no ${options.method} ${path}`);
  };
  globalThis.fetch = async (to, options = {}) => {
    const url = new URL(to);
    w.asked.push({ host: url.host, path: url.pathname, method: options.method || "GET", how: options.headers?.authorization?.split(" ")[0], body: options.body });
    if (url.origin === DISCORD) return discord(url.pathname, options);
    if (url.origin === new URL(UPSTREAM).origin) return stats(url.pathname);
    if (url.href === LINKS) return linker(options);
    if (url.origin === UBISOFT) return ubisoft(url.pathname, options);
    return assert.fail(`Nobody is to be asked at ${url}`);
  };

  /** One request, as it comes in from the internet. */
  w.go = async (path, { method = "GET", token, body, cookie, address = "203.0.113.1" } = {}) => {
    const request = new Request(SITE + path, { method, body: body === undefined ? undefined : typeof body === "string" ? body : JSON.stringify(body),
      headers: { "cf-connecting-ip": address, ...(token ? { authorization: `Bearer ${token}` } : {}), ...(cookie ? { cookie } : {}) } });
    const got = await worker.default.fetch(request, env, { waitUntil: (p) => waits.push(p) });
    await Promise.all(waits.splice(0));
    return got;
  };
  /** What an address under /api/ says: its status, and everything else at the top. */
  w.api = async (path, body, token, more = {}) => {
    const got = await w.go(`/api/${path}`, { method: body === undefined ? "GET" : "POST", body, token, ...more }), text = await got.text();
    // Whatever is asked, nobody is ever told a stable id or a key of Discord's.
    for (const never of [...[...w.users.values()].flatMap((u) => u.connections.map((c) => c.id)), ...w.tokens.keys(), ...w.revoked, ...w.tickets, ...w.remembered, "links-key", LOGIN.email, LOGIN.password]) assert.ok(!text.includes(never), `${path} gave away ${never}`);
    return { status: got.status, ...JSON.parse(text) };
  };

  w.user = (name, connections = []) => {
    const user = String(100000000000000000n + BigInt(w.users.size + 1));
    w.users.set(user, { name: name.toLowerCase(), shown: name, connections });
    return user;
  };
  /** The browser's part of signing in. Gives back how Padloom was told it went. `grants` is what they allow at Discord. */
  w.browse = async (user, { claim = false, grants, denies = false, kept = secret(), ask = "" } = {}) => {
    const start = await w.go(`/signin?port=50000&secret=${sha256(kept)}${claim ? "&for=claim" : ""}${ask}`), to = new URL(start.headers.get("location"));
    if (to.origin !== DISCORD) return { page: to.href };
    const scope = to.searchParams.get("scope"), code = secret();
    w.codes.set(code, { user, scope: grants ?? scope, challenge: to.searchParams.get("code_challenge") });
    const back = new URLSearchParams({ state: to.searchParams.get("state"), ...(denies ? { error: "access_denied" } : { code }) });
    const done = await w.go(`/signin/done?${back}`, { cookie: start.headers.get("set-cookie").split(";")[0] });
    return { scope, kept, ...Object.fromEntries(new URL(done.headers.get("location")).searchParams) };
  };
  /** Signs someone in, and gives back the session as Padloom has it. */
  w.signIn = async (user, how = {}) => {
    const { code, kept, error, page } = await w.browse(user, how);
    assert.ok(code, `signing in ended with ${error || page}`);
    const got = await w.api("account/session", { code, secret: kept });
    assert.equal(got.status, 200);
    return got.token;
  };

  /** Lets time go by, with the alarms that fall in it. */
  w.wait = async (ms) => {
    for (const until = Date.now() + ms; ; ) {
      const due = [env.ACCOUNTS, env.PLAYERS].flatMap((n) => [...n.all.keys()].map((name) => ({ n, name, at: n.of(name).storage.alarm }))).filter((a) => a.at !== null && a.at <= until).sort((a, b) => a.at - b.at)[0];
      mock.timers.tick(Math.max(0, (due ? due.at : until) - Date.now()));
      if (!due) return;
      const { storage: at, object } = due.n.of(due.name);
      at.alarm = null;
      await object.alarm();
    }
  };

  /** Rows of a table of the accounts' store, as they lie there. */
  w.rows = (table, where = "") => env.ACCOUNTS.of("accounts").storage.sql.exec(`SELECT * FROM ${table} ${where}`).toArray();
  w.count = (table) => w.rows(table).length;
  /** Everything the accounts' store has, as text. */
  w.everything = () => JSON.stringify(["accounts", "sessions", "started", "codes", "claims", "claim_profiles", "connections", "verifications", "playing", "disputes", "asks", "audit", "ubisoft"].map((t) => [t, w.rows(t)]));
  return w;
}

/** A Siege profile as stats.cc gives it, with everything else that account has. */
export function siege(user, profile, platform, username, others = []) {
  const all = [{ id: profile, user_id: user, platform, username }, ...others];
  return { id: profile, user_id: user, platform, username, level: 100, hidden: false, platform_profiles: all, ranked_season_records: { s1: { rank_points: 2500, kills: 9 } } };
}

export const psn = (id, name, more = {}) => ({ id, name, type: "playstation", verified: true, two_way_link: false, visibility: 1, ...more });
export const xbox = (id, name, more = {}) => ({ id, name, type: "xbox", verified: true, two_way_link: false, visibility: 0, ...more });

/** All the way from signing in to owning a profile. */
export async function own(w, user, profile) {
  const token = await w.signIn(user, { claim: true });
  const begun = await w.api("claims/begin", { profile }, token);
  assert.equal(begun.status, 200, JSON.stringify(begun));
  const checked = await w.api("claims/check", { id: begun.id }, token);
  assert.equal(checked.state, "match", JSON.stringify(checked));
  const done = await w.api("claims/confirm", { id: begun.id }, token);
  assert.equal(done.status, 200, JSON.stringify(done));
  return { token, claim: done.claim, id: begun.id };
}
