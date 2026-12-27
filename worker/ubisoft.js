// The Ubisoft account that people send a friend request to when they claim a Siege profile
// (claims.js). Only someone signed in to a Ubisoft account can send one from it, so a request that
// comes while a claim waits for it shows whose the account is.
//
// It is an account of Padloom's maker, who signs in to it on Padloom's Admin page. That goes straight
// from their PC to Ubisoft (src/ubisoft.rs). What comes here is the lasting ticket Ubisoft gives for
// "keep me signed in". With that the Worker gets itself a ticket whenever it needs one, whether or
// not the maker's PC is on, and a new lasting one with each.
//
// Where the maker wants the login saved, the email and password come here too. They are only used to
// sign back in once Ubisoft doesn't take the lasting ticket any more. They are kept encrypted, with a
// key made from a secret of the Worker's that isn't in the store, are never given back to anyone, and
// are gone once the maker signs out or Ubisoft says they are wrong. An account that asks for a
// two-step code can't be signed back in to like that. Without a saved login the maker has to sign in
// again, and until then nobody can claim a profile this way.
//
// The addresses are those of Ubisoft Connect. They aren't documented by Ubisoft:
//
//   POST   /v3/profiles/sessions            a ticket, for a lasting one or for one that still holds
//   GET    /v3/profiles/<own>/friends       {friends: [{pid, state}]}, a request that came in having
//                                           the state "PendingReceivedInvite"
//   DELETE /v3/profiles/<own>/friends/<id>  turns a request down
//
// The tickets stay in the accounts' store, and nobody is ever told one.

import { line } from "./accounts.js";

const API = "https://public-ubiservices.ubi.com";
/** The application id Ubisoft wants every question to come with. A lasting ticket is only good for the one it was given for, so src/ubisoft.rs has the same. */
const APP = "4391c956-8943-48eb-8859-07b0778f47b9";
const SECOND = 1000, MINUTE = 60 * SECOND, DAY = 24 * 60 * MINUTE;
/** A ticket is renewed this long before it runs out, and lasts this long when Ubisoft doesn't say. */
const EARLY = 20 * MINUTE, LASTS = 2 * 60 * MINUTE;
/** The friends are read once in this time at most, however many people are waiting. */
const KEPT = 5 * SECOND;
/** How long to leave it after Ubisoft couldn't be asked. */
const REST = { limited: 10 * MINUTE, unreachable: 30 * SECOND };
/** How long to leave it until the saved login is tried again. A wrong password is never tried twice. */
const AGAIN = { limited: 60 * MINUTE, unreachable: 10 * MINUTE, blocked: DAY };
/** What a friend request that came in is called, and one that was accepted since. One that Padloom's account sent is neither. */
const PENDING = /^pendingreceived\w*$/i, FRIENDS = /^friends$/i;
const TICKET = /^[\x21-\x7e]{16,8192}$/;
const text = new TextEncoder(), base64 = (bytes) => btoa(String.fromCharCode(...bytes)), bytesOf = (said) => Uint8Array.from(atob(said), (c) => c.charCodeAt(0));

/** What the login is locked with. With another STATS_CC_KEY it can't be opened any more, and the maker signs in once more. */
async function lock(env) {
  const from = await crypto.subtle.importKey("raw", text.encode(env.STATS_CC_KEY), "HKDF", false, ["deriveKey"]);
  return crypto.subtle.deriveKey({ name: "HKDF", hash: "SHA-256", salt: new Uint8Array(32), info: text.encode("padloom: the saved ubisoft login") }, from, { name: "AES-GCM", length: 256 }, false, ["encrypt", "decrypt"]);
}
async function locked(env, login) {
  const iv = crypto.getRandomValues(new Uint8Array(12));
  return `${base64(iv)}.${base64(new Uint8Array(await crypto.subtle.encrypt({ name: "AES-GCM", iv }, await lock(env), text.encode(JSON.stringify(login)))))}`;
}
/** The login again, or null when it can't be opened. */
async function opened(env, kept) {
  try {
    const [iv, rest] = kept.split(".").map(bytesOf);
    return JSON.parse(new TextDecoder().decode(await crypto.subtle.decrypt({ name: "AES-GCM", iv }, await lock(env), rest)));
  } catch {
    return null;
  }
}
/** An email and a password as they can be, or null. */
const loginOf = (l) => (typeof l?.email === "string" && typeof l.password === "string" && /^[^\s:@]+@[^\s:@]+$/.test(l.email) && l.email.length <= 254 && l.password && l.password.length <= 256 ? { email: l.email, password: l.password } : null);

export class Friends {
  constructor(sql, env) {
    this.sql = sql;
    this.env = env;
    // `remember` is the lasting ticket. Without one, `ticket` is renewed by itself for as long as it holds.
    // `login` is the saved one, locked. With neither ticket but a login it is about to sign back in.
    this.sql.exec(`CREATE TABLE IF NOT EXISTS ubisoft (
      n INTEGER PRIMARY KEY CHECK (n = 1), me TEXT, name TEXT, ticket TEXT, session TEXT, remember TEXT, ends INTEGER NOT NULL, got INTEGER NOT NULL, problem TEXT, rest INTEGER NOT NULL DEFAULT 0, login TEXT) WITHOUT ROWID`);
  }

  kept() {
    return this.sql.exec("SELECT * FROM ubisoft").toArray()[0] || null;
  }

  /** Whether the account is signed in, by what name, what was wrong the last time it was asked for, and whether it can sign back in by itself. */
  about() {
    const k = this.kept();
    return { on: Boolean(k && (k.remember || k.ticket)), name: k?.name || null, problem: k?.problem || null, saved: Boolean(k?.login) };
  }

  /** When the ticket has to be renewed so that being signed in lasts, or null. A lasting one is used once a day. */
  due() {
    const k = this.kept();
    if (k?.login && !k.remember && !k.ticket) return k.rest;
    return !k || !(k.remember || k.ticket) ? null : Math.max(k.problem ? k.rest + REST.limited : 0, k.remember ? k.got + DAY : k.ends - EARLY);
  }

  asked(path, method, headers, body) {
    return fetch(`${this.env.UBISOFT_API || API}/v3/profiles/${path}`, {
      method, body, redirect: "manual", signal: AbortSignal.timeout(10e3),
      headers: { "ubi-appid": APP, "ubi-requestedplatformtype": "uplay", "content-type": "application/json", accept: "application/json", "user-agent": "Padloom", ...headers },
    });
  }

  /** A new session for a login, for the lasting ticket, or for the one there is, or { problem }. */
  async open({ remember, ticket, session }, login = null) {
    try {
      const as = login ? { authorization: `Basic ${base64(text.encode(`${login.email}:${login.password}`))}` } : remember ? { authorization: `rm_v1 t=${remember}` } : { authorization: `Ubi_v1 t=${ticket}`, "ubi-sessionid": session };
      const got = await this.asked("sessions", "POST", as, JSON.stringify({ rememberMe: true }));
      if ([403, 409].includes(got.status) && login) return { problem: "blocked" };
      if (got.status !== 200) return { problem: got.status === 429 ? "limited" : [400, 401, 403, 409].includes(got.status) ? "refused" : "unreachable" };
      const s = await got.json(), me = String(s?.profileId || s?.userId || "").toLowerCase(), name = line(s?.nameOnPlatform, 40);
      if (!s?.ticket || !s.sessionId || !me || !name) return { problem: s?.twoFactorAuthenticationTicket ? (login ? "code" : "refused") : "unreachable" };
      return { me, name, ticket: s.ticket, session: s.sessionId, remember: s.rememberMeTicket || (login ? null : remember) || null, ends: Date.parse(s.expiration) || Date.now() + LASTS };
    } catch {
      return { problem: "unreachable" };
    }
  }

  keep(k, login) {
    this.put({ ...k, got: Date.now(), problem: null, rest: 0, login });
  }

  put(k) {
    this.sql.exec("DELETE FROM ubisoft");
    this.sql.exec("INSERT INTO ubisoft (n, me, name, ticket, session, remember, ends, got, problem, rest, login) VALUES (1, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)", k.me, k.name, k.ticket, k.session, k.remember, k.ends, k.got, k.problem, k.rest, k.login);
  }

  async renew() {
    const was = this.kept();
    if (!was || !(was.remember || was.ticket || was.login)) throw new Error("signed out");
    if (was.rest > Date.now()) throw new Error(was.problem);
    let got = was.remember || was.ticket ? await this.open(was) : { problem: "refused" };
    // Signed out by Ubisoft: back in with the saved login, where there is one.
    const back = got.problem === "refused" && Boolean(was.login);
    if (back) {
      const login = await opened(this.env, was.login);
      got = login ? await this.open({}, login) : { problem: "refused" };
      // The same login never leads to another account than the one people are told to add.
      if (!got.problem && got.me !== was.me) got = { problem: "refused" };
    }
    const now = this.kept();
    // Signed out, or in to another account, meanwhile.
    if (now?.got !== was.got || now.me !== was.me) throw new Error("signed out");
    if (!got.problem) {
      this.keep(got, was.login);
      return this.kept();
    }
    console.log(back ? "Padloom's Ubisoft account couldn't be signed back in to:" : "Padloom's Ubisoft account couldn't be signed in to:", got.problem);
    if (back && AGAIN[got.problem]) this.sql.exec("UPDATE ubisoft SET ticket = NULL, session = NULL, remember = NULL, problem = ?, rest = ?", got.problem, Date.now() + AGAIN[got.problem]);
    else if (back || got.problem === "refused") this.sql.exec("UPDATE ubisoft SET ticket = NULL, session = NULL, remember = NULL, login = NULL, problem = ?", got.problem);
    else this.sql.exec("UPDATE ubisoft SET problem = ?, rest = ?", got.problem, Date.now() + REST[got.problem]);
    throw new Error(got.problem);
  }

  /** Everyone who needs a new ticket at the same time waits for the same one. */
  renewed() {
    return (this.renewing ||= this.renew().finally(() => (this.renewing = null)));
  }

  /** Renews the ticket when it is time to. */
  async wake() {
    const due = this.due();
    if (due !== null && due <= Date.now()) try { await this.renewed(); } catch {}
  }

  /** Asks something about the account's friends, once more with a new ticket when the one there was isn't taken any more. */
  async friends(method, who = "") {
    for (let again = true; ; again = false) {
      let k = this.kept();
      if (!k?.ticket || k.ends - Date.now() < MINUTE) k = await this.renewed();
      const got = await this.asked(`${k.me}/friends${who && `/${who}`}`, method, { authorization: `Ubi_v1 t=${k.ticket}`, "ubi-sessionid": k.session });
      if (got.status !== 401 || !again) return got;
      if (this.kept()?.ticket === k.ticket) await this.renewed();
    }
  }

  async read() {
    const from = (this.turn = (this.turn || 0) + 1);
    const got = await this.friends("GET");
    if (got.status !== 200) throw new Error(`Ubisoft answered ${got.status} about friends.`);
    const said = await got.json(), list = Array.isArray(said) ? said : said?.friends;
    if (!Array.isArray(list)) throw new Error("Ubisoft said something else about friends.");
    const all = new Map(list.map((f) => [String(f?.pid || f?.profileId || "").toLowerCase(), String(f?.state || "")]));
    // One that was asked for earlier and took longer knows less.
    if (!(this.last?.from > from)) this.last = { at: Date.now(), from, all };
    return all;
  }

  /** Whether a friend request from an account is there. `anew` is for what can't go by an answer from a moment ago. Throws when it can't be told. */
  async has(user, anew = false) {
    const recent = !anew && this.last && Date.now() - this.last.at < KEPT;
    const all = recent ? this.last.all : anew ? await this.read() : await (this.reading ||= this.read().finally(() => (this.reading = null)));
    const state = all.get(user) || "";
    return PENDING.test(state) || FRIENDS.test(state);
  }

  /** Turns down a request that has done its work, so the same account can send one again some day. One that the maker has accepted stays. */
  async clear(user) {
    try {
      if (!PENDING.test((this.last?.all || (await this.read())).get(user) || "")) return;
      const got = await this.friends("DELETE", user);
      if (!got.ok) console.log("A friend request couldn't be cleared away:", got.status);
    } catch {}
    this.last = null;
  }

  /**
   * Takes over the account the maker has just signed in to, once it is certain that its friends can be read.
   * A login to be saved is tried at once: `unsaved` is why it wasn't, when it doesn't work from here.
   */
  async signIn({ remember = null, ticket = null, session = null, login = null }) {
    const good = (t) => typeof t === "string" && TICKET.test(t);
    if (remember === null ? !good(ticket) || !good(session) : !good(remember)) return { ok: false, problem: "refused" };
    const got = await this.open({ remember, ticket, session });
    if (got.problem) return { ok: false, problem: got.problem };
    let saved = null, unsaved = null;
    if (login !== null) {
      const said = loginOf(login), back = said ? await this.open({}, said) : { problem: "refused" };
      // Without the key there is nothing to lock it with.
      unsaved = back.problem || (back.me !== got.me ? "refused" : this.env.STATS_CC_KEY ? null : "unreachable");
      if (!unsaved) {
        saved = await locked(this.env, said);
        Object.assign(got, back);
      }
    }
    const was = this.kept();
    this.keep(got, saved);
    this.last = null;
    try {
      await this.read();
      return { ok: true, ...this.about(), unsaved };
    } catch {
      this.sql.exec("DELETE FROM ubisoft");
      if (was) this.put(was);
      return { ok: false, problem: "friends" };
    }
  }

  signOut() {
    this.sql.exec("DELETE FROM ubisoft");
    this.last = null;
    return { ok: true };
  }
}
