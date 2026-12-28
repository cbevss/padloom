// What an admin signed in to Padloom can do: find a Siege player or a Padloom account, and choose
// what happens with them, settle who owns a Siege profile, and
// sign in the Ubisoft account that friend requests go to. Everyone else is told there is
// nothing here.
//
// Who is an admin is set with the key on the maker's own PC (tools/accounts.mjs), never from here.

import { accounts, adminOf, treat } from "./accounts.js";
import { uuid } from "./links.js";
import { AT_ONCE, LEAST, closest, people, players, recheck } from "./players.js";

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
/** The most players shown for one search. */
const SHOWN = 10;
/** A page of a leaderboard names a hundred players, and some may be known. With this many new ones it is enough, and after this many pages too. */
const ENOUGH = 80, PAGES = 5;

const json = (body, status = 200) => new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store" } });

/**
 * Answers /api/admin/. `look` asks for one of the Siege answers Padloom may have (index.js): its path,
 * its question, whether it has to be asked anew, and whether whoever it names is taken in here and not there.
 */
export async function admin(request, env, url, look) {
  const who = await adminOf(request, env);
  if (!who) return json({ kind: "not_found" }, 404);
  const known = players(env);

  if (request.method === "GET" && url.pathname === "/api/admin") return json({ players: await known.about(), accounts: await accounts(env).count() });
  if (request.method === "GET" && url.pathname === "/api/admin/search") return json(await search(url, env, known, look));
  if (request.method === "GET" && url.pathname === "/api/admin/claims") return json({ disputes: await accounts(env).disputes(who.id), ubisoft: await accounts(env).ubisoft(), requests: await accounts(env).requests() });
  if (request.method !== "POST") return json({ kind: "not_found" }, 404);

  let ask = {};
  try { ask = (await request.json()) || {}; } catch {}
  if (url.pathname === "/api/admin/account") return json({ ok: await treat(env, who, ask.id, ask.do) });
  if (url.pathname === "/api/admin/claims" && ask.do === "ubisoft") return json(await accounts(env).setUbisoft(who.id, ask));
  if (url.pathname === "/api/admin/claims") return json({ ok: await rule(env, who, ask) });
  if (url.pathname === "/api/admin/gather") return json(await gather(ask.platform === "console" ? "console" : "pc", known, look));
  if (url.pathname !== "/api/admin/player" || !UUID.test(ask.id)) return json({ kind: "not_found" }, 404);
  const id = ask.id.toLowerCase();
  if (ask.do === "remove" || ask.do === "hide") await known.remove(id, true, ask.do === "hide");
  else if (ask.do === "allow") await known.remove(id, false);
  else if (ask.do !== "refresh") return json({ ok: false });
  recheck();
  if (ask.do === "remove" || ask.do === "hide") return json({ ok: true });

  // Asked of stats.cc again, for the name and level they have now.
  const answer = await look(`/profile/${id}`, new URLSearchParams(), true);
  if (answer.status !== 200) {
    if (answer.status === 404) await known.gone({ id });
    let kind = "";
    try { ({ kind } = await answer.json()); } catch {}
    return json({ ok: ask.do === "allow", kind });
  }
  const found = people(await answer.json()).filter((p) => p.id === id);
  await known.learn(found);
  return json({ ok: true, player: found[0] ? (await told(known, found))[0] : null });
}

/** Closes a dispute about who owns a Siege profile (claims.js), or takes a claim away. */
async function rule(env, who, ask) {
  if (ask.do === "close") return Number.isSafeInteger(ask.id) && accounts(env).close(who.id, ask.id);
  return ask.do === "release" && uuid(ask.user) !== null && accounts(env).release(who.id, uuid(ask.user), Number.isSafeInteger(ask.claimed_at) ? ask.claimed_at : null);
}

/** Reads on in the ranked leaderboards until about a hundred new players are known. */
async function gather(family, known, look) {
  const done = { added: 0, asks: 0 };
  for (let n = 0; n < PAGES && done.added < ENOUGH; n++) {
    const at = await known.place(family);
    const answer = await look("/leaderboard/ranked", new URLSearchParams({ stat: at.stat, platform: family, page: at.page, per_page: AT_ONCE }), false, true);
    if (answer.headers.get("x-padloom-kept") === "no") done.asks++;
    let said = {};
    try { said = (await answer.json()) || {}; } catch {}
    if (answer.status !== 200) {
      // A leaderboard that isn't there now is passed over. With anything else wrong, the next would fail too.
      if (answer.status !== 404 && said.kind !== "incomplete_leaderboard") return { ...done, problem: said.kind || "unreachable" };
      await known.turn(at, 0);
      continue;
    }
    const { added, full } = await known.gather(people(said));
    done.added += added;
    // What wasn't written down for lack of room is read again tomorrow.
    if (full) return { ...done, full };
    await known.turn(at, Math.trunc(Number(said.pagination?.total_pages)) || 0);
  }
  return done;
}

/** The players as the Admin tab shows them, with what was decided about each. */
async function told(known, all) {
  const out = await known.out(all.map((p) => p.id));
  return all.map((p) => ({ id: p.id, user_id: p.user_id, platform: p.platform, username: p.name, level: p.level, seen: p.seen || Date.now(), state: !(p.id in out) ? "listed" : out[p.id] ? "hidden" : "out" }));
}

async function search(url, env, known, look) {
  const name = (url.searchParams.get("name") || "").trim().slice(0, 32), platform = url.searchParams.get("platform") || "pc", part = name.toLowerCase();
  const found = { players: [], accounts: name ? await accounts(env).find(name) : [], asked: false };
  if (part.length < LEAST) return found;
  const here = (await known.find(platform, part)).hits;
  let all = here;
  // Someone who was taken off the list isn't known here by name. So unless the very name is, stats.cc is asked.
  if (here[0]?.key !== part) {
    const answer = await look("/search", new URLSearchParams({ platform, username: name }), false);
    if (answer.status === 200) {
      found.asked = true;
      const fetched = people(await answer.json());
      await known.learn(fetched);
      all = [...fetched, ...here.filter((p) => !fetched.some((f) => f.id === p.id))];
    } else if (answer.status !== 404) {
      try { found.problem = (await answer.json()).kind; } catch {}
    }
  }
  found.players = await told(known, closest(all, part).slice(0, SHOWN));
  return found;
}
