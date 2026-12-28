// The Ubisoft account that people send a friend request to when they claim a Siege profile
// (claims.js). Only someone signed in to a Ubisoft account can send one from it, so a request that
// comes while a claim waits for it shows whose the account is.
//
// It is an account of Padloom's maker, who signs in to it on Ubisoft's own page, which Padloom's Admin
// page opens for them (src/ubisoft.rs). What comes here is the lasting ticket Ubisoft gives for "Keep
// me logged in". With that the Worker gets itself a ticket whenever it needs one, whether or not the
// maker's PC is on, and a new lasting one with each.
//
// The email and password never come here, and would be of no use: Ubisoft's check for programs turns
// away everything but its own page that signs in with them. It leaves the tickets alone. Once Ubisoft
// doesn't take the lasting one any more the maker has to sign in again, and until then nobody can
// claim a profile this way.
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
const REST = { limited: 10 * MINUTE, unreachable: 30 * SECOND, blocked: 60 * MINUTE };
/** What a friend request that came in is called, and one that was accepted since. One that Padloom's account sent is neither. */
const PENDING = /^pendingreceived\w*$/i, FRIENDS = /^friends$/i;
const TICKET = /^[\x21-\x7e]{16,8192}$/;
/** Whether an answer is that of Ubisoft's check for programs, which says nothing about the ticket. */
const checked = (got) => got.status === 403 && (got.headers.has("x-datadome") || !/json/i.test(got.headers.get("content-type") || ""));

export class Friends {
  constructor(sql, env) {
    this.sql = sql;
    this.env = env;
    // `remember` is the lasting ticket. Without one, `ticket` is renewed by itself for as long as it holds.
    this.sql.exec(`CREATE TABLE IF NOT EXISTS ubisoft (
      n INTEGER PRIMARY KEY CHECK (n = 1), me TEXT, name TEXT, ticket TEXT, session TEXT, remember TEXT, ends INTEGER NOT NULL, got INTEGER NOT NULL, problem TEXT, rest INTEGER NOT NULL DEFAULT 0) WITHOUT ROWID`);
  }

  kept() {
    return this.sql.exec("SELECT * FROM ubisoft").toArray()[0] || null;
  }

  /** Whether the account is signed in, by what name, and what was wrong the last time it was asked for. */
  about() {
    const k = this.kept();
    return { on: Boolean(k && (k.remember || k.ticket)), name: k?.name || null, problem: k?.problem || null };
  }

  /** When the ticket has to be renewed so that being signed in lasts, or null. A lasting one is used once a day. */
  due() {
    const k = this.kept();
    return !k || !(k.remember || k.ticket) ? null : Math.max(k.problem ? k.rest + REST.limited : 0, k.remember ? k.got + DAY : k.ends - EARLY);
  }

  asked(path, method, headers, body) {
    return fetch(`${this.env.UBISOFT_API || API}/v3/profiles/${path}`, {
      method, body, redirect: "manual", signal: AbortSignal.timeout(10e3),
      headers: { "ubi-appid": APP, "ubi-requestedplatformtype": "uplay", "content-type": "application/json", accept: "application/json", "user-agent": "Padloom", ...headers },
    });
  }

  /** A new session for the lasting ticket, or for the one there is, or { problem }. */
  async open({ remember, ticket, session }) {
    try {
      const as = remember ? { authorization: `rm_v1 t=${remember}` } : { authorization: `Ubi_v1 t=${ticket}`, "ubi-sessionid": session };
      const got = await this.asked("sessions", "POST", as, JSON.stringify({ rememberMe: true }));
      if (checked(got)) return { problem: "blocked" };
      if (got.status !== 200) return { problem: got.status === 429 ? "limited" : [400, 401, 403, 409].includes(got.status) ? "refused" : "unreachable" };
      const s = await got.json(), me = String(s?.profileId || s?.userId || "").toLowerCase(), name = line(s?.nameOnPlatform, 40);
      if (!s?.ticket || !s.sessionId || !me || !name) return { problem: s?.twoFactorAuthenticationTicket ? "refused" : "unreachable" };
      return { me, name, ticket: s.ticket, session: s.sessionId, remember: s.rememberMeTicket || remember || null, ends: Date.parse(s.expiration) || Date.now() + LASTS };
    } catch {
      return { problem: "unreachable" };
    }
  }

  keep(k) {
    this.put({ ...k, got: Date.now(), problem: null, rest: 0 });
  }

  put(k) {
    this.sql.exec("DELETE FROM ubisoft");
    this.sql.exec("INSERT INTO ubisoft (n, me, name, ticket, session, remember, ends, got, problem, rest) VALUES (1, ?, ?, ?, ?, ?, ?, ?, ?, ?)", k.me, k.name, k.ticket, k.session, k.remember, k.ends, k.got, k.problem, k.rest);
  }

  async renew() {
    const was = this.kept();
    if (!was || !(was.remember || was.ticket)) throw new Error("signed out");
    if (was.rest > Date.now()) throw new Error(was.problem);
    const got = await this.open(was);
    const now = this.kept();
    // Signed out, or in to another account, meanwhile.
    if (now?.got !== was.got || now.me !== was.me) throw new Error("signed out");
    if (!got.problem) {
      this.keep(got);
      return this.kept();
    }
    console.log("Padloom's Ubisoft account couldn't be signed in to:", got.problem);
    if (got.problem === "refused") this.sql.exec("UPDATE ubisoft SET ticket = NULL, session = NULL, remember = NULL, problem = ?", got.problem);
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

  /** The friends as they were a moment ago at most, asked for once for everyone who wants them. Throws when it can't be told. */
  async lately() {
    if (this.last && Date.now() - this.last.at < KEPT) return this.last.all;
    return (this.reading ||= this.read().finally(() => (this.reading = null)));
  }

  /** Whether a friend request from an account is there. `anew` is for what can't go by an answer from a moment ago. Throws when it can't be told. */
  async has(user, anew = false) {
    const state = (await (anew ? this.read() : this.lately())).get(user) || "";
    return PENDING.test(state) || FRIENDS.test(state);
  }

  /** For the maker to see that requests get here: how many wait, how many are friends, and what Ubisoft calls the rest. Says nothing of whose they are. Null when it can't be told. */
  async count() {
    if (!this.about().on) return null;
    try {
      const all = [...(await this.lately()).values()], rest = all.filter((s) => !PENDING.test(s) && !FRIENDS.test(s));
      return { waiting: all.filter((s) => PENDING.test(s)).length, friends: all.filter((s) => FRIENDS.test(s)).length, other: rest.length, called: [...new Set(rest.map((s) => line(s, 40) || "nothing"))].slice(0, 5) };
    } catch {
      return null;
    }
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

  /** Takes over the account the maker has just signed in to, once it is certain that its friends can be read. */
  async signIn({ remember = null, ticket = null, session = null }) {
    const good = (t) => typeof t === "string" && TICKET.test(t);
    if (remember === null ? !good(ticket) || !good(session) : !good(remember)) return { ok: false, problem: "refused" };
    const got = await this.open({ remember, ticket, session });
    if (got.problem) return { ok: false, problem: got.problem };
    const was = this.kept();
    this.keep(got);
    this.last = null;
    try {
      await this.read();
      return { ok: true, ...this.about() };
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
