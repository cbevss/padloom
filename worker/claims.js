// Claiming a Siege profile in Padloom as one's own. It is optional, and only for show: a mark and a
// look on the profile, and being seen as someone who uses Padloom in a match (presence.js). What
// anyone can see of a player's statistics doesn't depend on it, and it can't change them.
//
// Nobody gets a profile by saying it is theirs, nor by a name that fits. This is what it takes:
//
//   1. They sign in with Discord with for=claim (accounts.js), so Discord tells the Worker which
//      PlayStation and Xbox accounts it has verified as theirs.
//   2. begin: the Worker asks stats.cc which Ubisoft account the profile belongs to, and makes a
//      claim under way for that account, this session and that Ubisoft account, for ten minutes.
//   3. check: the Worker asks links.js which Ubisoft account each of those PlayStation and Xbox
//      accounts is linked to, by its stable id. One of them has to be the one the profile belongs to.
//   4. confirm: all of that is asked again, and the claim is made and the one under way used up, at
//      once (owned.js).
//
// Or, while Padloom's maker is signed in to a Ubisoft account for it (ubisoft.js), by a friend request instead of 3 and 4:
//
//   3. ask: the profile is noted as asked for, by one person at a time, for a quarter of an hour.
//      They send a friend request from that Ubisoft account to the maker's. A request doesn't say who
//      at Padloom it is for, so when somebody else asks for the same one meanwhile it counts for
//      neither, and nobody can ask for the same one again and again. One that was there before doesn't
//      count: it has to go away first, and come again.
//   4. arrived: Padloom asks every few seconds whether it has come. Once it has, by the account's id
//      and not its name, stats.cc is asked again whose the profile is, and the claim is made.
//
// What Padloom sends is only which profile it is about, or which claim under way. When stats.cc or
// the links service can't be asked, nothing is granted, and nothing is taken away either.

import { accounts, allowed, fresh, hashed, line, sessionOf } from "./accounts.js";
import { linked, routes, uuid } from "./links.js";
import { hidden } from "./players.js";
import { clean } from "./reports.js";

const TOKEN = /^[A-Za-z0-9_-]{43}$/, COLOUR = /^#[0-9a-f]{6}$/i, PLATFORM = /^[a-z0-9-]{1,48}$/;
const TYPES = ["ubisoft", "playstation", "xbox"];
/** Those that Discord knows of. */
const CONSOLES = ["playstation", "xbox"];
/** What may be behind a claimed profile: plain colours and patterns that Padloom draws itself. */
export const BANNERS = ["slate", "ember", "ocean", "forest", "violet", "sand", "stripes", "dots", "grid", "waves"];
const NOTE_MOST = 300, PROFILES_MOST = 10, SENT_MOST = 8192;
const STATUS = {
  bad: 400, signin: 401, permission: 403, reauth: 403, not_found: 404, no_connection: 409, mismatch: 409, unverified: 409, revoked: 409, claimed: 409, busy: 409, contested: 409, expired: 410,
  limited: 429, tomorrow: 429, unsupported: 501, provider: 502,
};

const json = (body, status = 200, more = {}) => new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store", ...more } });
export const fail = (error) => json({ error }, STATUS[error], error === "limited" ? { "retry-after": "60" } : {});
/** The answer for what came of something. Nothing at all means that the session has ended. */
export const answer = (said) => (!said ? fail("signin") : said.error ? fail(said.error) : json({ ok: true, ...said }));

/** What was sent, when it is an object with nothing but these fields in it, or null. */
export async function sent(request, fields) {
  try {
    if (Number(request.headers.get("content-length")) > SENT_MOST) return null;
    const text = await request.text(), ask = text.length <= SENT_MOST ? JSON.parse(text) : null;
    return ask && typeof ask === "object" && !Array.isArray(ask) && Object.keys(ask).every((k) => fields.includes(k)) ? ask : null;
  } catch {
    return null;
  }
}

/** Whose a Siege profile is, as stats.cc has it: the Ubisoft account, and every profile that account has. */
async function lookUp({ env, ask }, id, again = false) {
  // Someone who asked not to be shown by Padloom is as good as unknown to it.
  if ((await hidden(env)).has(id)) return { error: "not_found" };
  if (!env.STATS_CC_KEY) return { error: "provider" };
  const got = await ask(`/profile/${id}`, new URLSearchParams(), again);
  let p = null;
  try { p = await got.json(); } catch {}
  if (got.status !== 200) return { error: got.status === 404 ? "not_found" : p?.kind === "rate_limited" ? "limited" : "provider" };
  if (p?.hidden === true) return { error: "not_found" };
  const user = uuid(p?.user_id), read = (o) => ({ id: uuid(o?.id), platform: typeof o?.platform === "string" && PLATFORM.test(o.platform) ? o.platform : "", name: line(o?.username, 64) });
  const own = read(p);
  if (!user || own.id !== id || !own.platform) return { error: "provider" };
  const others = (Array.isArray(p.platform_profiles) ? p.platform_profiles : []).filter((o) => uuid(o?.user_id) === user).map(read).filter((o) => o.id && o.id !== id && o.platform);
  return { user, profile: id, name: own.name, platform: own.platform, profiles: [own, ...others].slice(0, PROFILES_MOST) };
}

/**
 * Whether what Discord said proves that the Ubisoft account `user` is theirs: { method }, or { error }
 * with why it doesn't. It takes a connection that Discord has verified and that isn't revoked, whose
 * stable id is linked to that very account.
 */
async function prove(env, user, said) {
  const open = await routes(env);
  if (!CONSOLES.some((type) => open[type])) return { error: "unsupported" };
  if (!said) return { error: "reauth" };
  if (said.state !== "ready") return { error: "permission" };
  if (!said.list.length) return { error: "no_connection" };
  const all = said.list.filter((c) => open[c.type]), good = all.filter((c) => c.verified && !c.revoked);
  if (!all.length) return { error: "unsupported" };
  if (!good.length) return { error: all.some((c) => !c.revoked) ? "unverified" : "revoked" };
  const found = await Promise.allSettled(good.map((c) => linked(env, c.type, c.id)));
  const fits = found.findIndex((f) => f.status === "fulfilled" && f.value !== null && f.value === user);
  if (fits >= 0) return { method: good[fits].type };
  const out = found.find((f) => f.status === "rejected");
  if (out) console.log("What a console account is linked to couldn't be told:", out.reason?.message);
  return { error: out ? "provider" : "mismatch" };
}

/** How a connection stands, for its owner to see. */
const standing = (c) => (c.revoked ? "revoked" : c.verified ? "verified" : "connected");

/** The name a Ubisoft account has in Ubisoft Connect: that of its own profile on PC, which has the account's id. Null where stats.cc has none. */
const nameOf = (target) => target.profiles.find((p) => p.platform === "pc" && p.id === target.user)?.name || null;

/** How far each way of proving a claim is open to someone. A friend request takes a name to look for. */
function ways(open, said, name) {
  return TYPES.map((type) => {
    if (type === "ubisoft") return { type, state: open.ubisoft && name ? "friend" : "unavailable" };
    const all = (said?.list || []).filter((c) => c.type === type).map(standing);
    return { type, state: !open[type] ? "unavailable" : !said ? "unknown" : said.state !== "ready" ? "denied" : ["verified", "connected", "revoked"].find((s) => all.includes(s)) || "missing" };
  });
}

/** What someone's own connections are told as: never their stable ids. */
const shown = (said) => said && { state: said.state, until: said.until, list: said.list.map((c) => ({ type: c.type, name: c.name, state: standing(c) })) };

const keyOf = async (id) => (typeof id === "string" && TOKEN.test(id) ? await hashed(id) : null);

async function begin({ profile }, at) {
  const id = uuid(profile);
  if (!id) return { error: "bad" };
  const target = await lookUp(at, id);
  if (target.error) return target;
  const token = fresh(), made = await at.mine("begin", await hashed(token), target), open = await routes(at.env);
  return made && { id: token, until: made.until, target: { profile: id, user: target.user, name: target.name, platform: target.platform }, claimed: made.claimed, routes: ways(open, made.connections, nameOf(target)),
    ...(open.ubisoft && nameOf(target) ? { friend: { from: nameOf(target), asked: made.asked } } : {}) };
}

/** Notes that someone is about to send a friend request from the account of a claim under way. */
async function askFriend({ id }, at) {
  if (!(await routes(at.env)).ubisoft) return { error: "unsupported" };
  const key = await keyOf(id), open = key ? await at.mine("open", key) : { error: "bad" };
  if (!open || open.error) return open;
  const target = await lookUp(at, open.profile, true);
  if (target.error) return target;
  if (target.user !== open.user) return { error: "mismatch" };
  return nameOf(target) ? at.friend("ask", key, target, nameOf(target)) : { error: "unsupported" };
}

/** Looks whether the friend request someone said they would send has come, and makes the claim when it has. */
async function arrived({ user }, at) {
  const id = uuid(user), said = id ? await at.friend("look", id) : { error: "bad" };
  if (!said || said.error || said.claim || said.asked.state !== "here") return said;
  const target = await lookUp(at, said.asked.profile, true);
  // It has come, so only whose the profile is has to be asked again.
  if (target.error === "provider" || target.error === "limited") return { asked: said.asked, late: true };
  if (target.error) return target;
  return target.user === id ? at.friend("claim", id, target) : { error: "mismatch" };
}

async function check({ id }, at) {
  const key = await keyOf(id), open = key ? await at.mine("open", key) : { error: "bad" };
  if (!open || open.error) return open;
  const found = await at.mine("judged", key, "check", await prove(at.env, open.user, open.connections));
  return found?.method ? { state: "match", method: found.method } : found;
}

async function confirm({ id }, at) {
  const key = await keyOf(id), open = key ? await at.mine("open", key) : { error: "bad" };
  if (!open || open.error) return open;
  // It has to have been checked before, and all of it is asked once more.
  if (!open.method) return { error: "bad" };
  const target = await lookUp(at, open.profile, true);
  const found = target.error ? target : target.user !== open.user ? { error: "mismatch" } : await prove(at.env, open.user, open.connections);
  if (found.error) return at.mine("judged", key, "confirm", found);
  return at.mine("commit", key, found.method, target);
}

async function recheck({ user }, at) {
  const id = uuid(user), held = id ? await at.mine("held", id) : { error: "bad" };
  if (!held || held.error) return held;
  // What it was proven by can't be asked about now, so nothing else can show that it doesn't hold.
  let found = CONSOLES.includes(held.method) && (await routes(at.env))[held.method] ? await prove(at.env, id, held.connections) : { error: "unsupported" }, target = null;
  if (found.method) {
    target = await lookUp(at, held.profile, true);
    if (target.error) found = { error: target.error === "limited" ? "limited" : "provider" };
    else if (target.user !== id) found = { error: "mismatch" };
  }
  return at.mine("rechecked", id, found, found.method ? target : null);
}

/** Only how a profile looks. Nothing that says anything about how someone plays is taken. */
async function look(ask, at) {
  const id = uuid(ask.user), set = {};
  if ("accent" in ask) set.accent = ask.accent === null ? null : typeof ask.accent === "string" && COLOUR.test(ask.accent) ? ask.accent.toUpperCase() : undefined;
  if ("banner" in ask) set.banner = ask.banner === null || BANNERS.includes(ask.banner) ? ask.banner : undefined;
  if ("hidden" in ask) set.hidden = typeof ask.hidden === "boolean" ? ask.hidden : undefined;
  const said = Object.values(set);
  return id && said.length && !said.includes(undefined) ? at.mine("look", id, set) : { error: "bad" };
}

async function recover({ profile, note = "" }, at) {
  const id = uuid(profile);
  return id && typeof note === "string" && [...note].length <= NOTE_MOST ? at.mine("dispute", id, clean(note, SENT_MOST)) : { error: "bad" };
}

const about = (what) => async ({ user }, at) => (uuid(user) ? at.mine(what, uuid(user)) : { error: "bad" });

/** What may be asked for, with the fields each takes. A field that isn't one of them is refused, so nobody can think it counted. */
const ASKS = {
  begin: [begin, "profile"], check: [check, "id"], confirm: [confirm, "id"], recheck: [recheck, "user"], recover: [recover, "profile", "note"],
  main: [about("main"), "user"], remove: [about("drop"), "user"], ask: [askFriend, "id"], arrived: [arrived, "user"], unask: [about("unask"), "user"], look: [look, "user", "accent", "banner", "hidden"],
};
/** Those that have others asked, or an admin read something. One account can do them less often than the rest, from however many addresses. */
const COSTLY = ["begin", "check", "confirm", "recheck", "recover", "ask"];

/** Which of up to ten profiles have been claimed, and whether any can be, for anyone who asks. Says nothing about who by. */
async function open(env, url) {
  const ids = (url.searchParams.get("ids") || "").split(",").map(uuid);
  if (ids.length > PROFILES_MOST || ids.includes(null)) return fail("bad");
  const shut = await hidden(env);
  return json({ ok: true, routes: await routes(env), owned: await accounts(env).seen(ids.filter((id) => !shut.has(id))) });
}

/** Answers /api/claims. `ask` asks for one of the Siege answers Padloom may have (index.js): its path, its question, and whether it has to be asked anew. */
export async function claims(request, env, url, ask) {
  if (!(await allowed(env.CLAIMS, request))) return fail("limited");
  const what = url.pathname.slice("/api/claims".length).slice(1);
  try {
    if (what === "public" && request.method === "GET") return await open(env, url);
    const session = await sessionOf(request), kept = accounts(env), who = session && (await kept.of(session));
    if (!who) return fail("signin");
    // Each of these looks at the session again, so nothing is done for one that has ended meanwhile.
    const mine = (...told) => kept.mine(session, ...told);
    if (!what && request.method === "GET") {
      const list = await mine("list");
      return answer(list && { routes: await routes(env), connections: shown(list.connections), claims: list.claims, asked: list.asked });
    }
    if (request.method !== "POST" || !Object.hasOwn(ASKS, what)) return fail("not_found");
    const limit = COSTLY.includes(what) ? env.SIGNINS : env.CLAIMS;
    if (limit && !(await limit.limit({ key: `claims ${who.id}` })).success) return fail("limited");
    const [does, ...fields] = ASKS[what], told = await sent(request, fields);
    return answer(told ? await does(told, { env, ask, mine, friend: (what, ...rest) => kept.friend(session, what, ...rest) }) : { error: "bad" });
  } catch (e) {
    console.log("A claim couldn't be dealt with:", e?.message);
    return fail("provider");
  }
}
