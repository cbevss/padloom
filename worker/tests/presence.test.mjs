import assert from "node:assert/strict";
import test from "node:test";
import { SECOND, forgetHidden, id, own, psn, siege, world } from "./fakes.mjs";

const MATCH = id(900), NEXT = id(901);
/** What a copy of Padloom goes by without an account. */
const RUN = (n) => String(n).padStart(43, "r");
const code = (got) => [got.status, got.error];

/** Ten players in a lobby, each with a PC profile. `crew` of them have an account and have claimed theirs. */
async function lobby(crew) {
  const w = world(), ids = Array.from({ length: 10 }, (_, n) => id(n + 1)), all = [];
  for (const [n, profile] of ids.entries()) w.profiles.set(profile, siege(profile, profile, "pc", n % 2 ? `Rook${n}` : `Pawn${n}`));
  for (let n = 0; n < crew; n++) {
    const profile = ids[n], stable = `70000000${n + 10}`, user = w.user(`Player ${n}`, [psn(stable, "x")]);
    w.links.set(`playstation:${stable}`, profile);
    all.push({ n, user, profile, ...(await own(w, user, profile)) });
  }
  const beat = (p, more = {}) => w.api("presence", { match: MATCH, profile: p.profile, ids, share: true, ...more }, p.token);
  return { w, ids, all, beat };
}

test("two on the same team see each other, and nobody else is there", async () => {
  const { all: [a, b], beat } = await lobby(2);
  assert.deepEqual(await beat(a), { status: 200, ok: true, here: [a.profile], every: 15, lasts: 45, sharing: true });
  assert.deepEqual((await beat(b)).here, [a.profile, b.profile]);
  assert.deepEqual((await beat(a)).here, [a.profile, b.profile]);
});

test("so do two on opposing teams, whichever order their lobbies are in", async () => {
  const { all, beat, ids } = await lobby(7), a = all[0], b = all[6], other = [...ids].reverse();
  await beat(a);
  assert.deepEqual((await beat(b, { ids: other.map((i) => i.toUpperCase()) })).here, [b.profile, a.profile]);
});

test("all ten do", async () => {
  const { all, beat, ids } = await lobby(10);
  for (const p of all) await beat(p);
  assert.deepEqual((await beat(all[3])).here, ids);
});

test("someone alone sees only themselves, and nothing is kept running for them", async () => {
  const { w, all: [a], beat } = await lobby(1);
  assert.deepEqual((await beat(a)).here, [a.profile]);
  assert.equal(w.env.PRESENCE.of(MATCH).object.timer, null);
});

test("joining halfway, and leaving, count at once", async () => {
  const { w, all: [a, b], beat } = await lobby(2);
  for (let n = 0; n < 8; n++) {
    assert.deepEqual((await beat(a)).here, [a.profile]);
    await w.wait(15 * SECOND);
  }
  assert.equal((await beat(b)).here.length, 2);
  assert.deepEqual(await w.api("presence/leave", { match: MATCH }, b.token), { status: 200, ok: true });
  assert.deepEqual((await beat(a)).here, [a.profile]);
  assert.deepEqual(w.rows("playing").length, 1);
});

test("a Padloom that crashed is gone after 45 seconds, and back as soon as it is", async () => {
  const { w, all: [a, b], beat } = await lobby(2);
  await beat(a);
  await beat(b);
  for (let n = 0; n < 2; n++) {
    await w.wait(15 * SECOND);
    assert.equal((await beat(a)).here.length, 2);
  }
  await w.wait(14 * SECOND);
  assert.equal((await beat(a)).here.length, 2);
  await w.wait(1 * SECOND);
  assert.deepEqual((await beat(a)).here, [a.profile]);
  await beat(b);
  assert.equal((await beat(a)).here.length, 2);
});

test("two of them keep the object in memory, for no longer than they are there", async () => {
  const { w, all: [a, b], beat } = await lobby(2), { object } = (await beat(a), await beat(b), w.env.PRESENCE.of(MATCH));
  assert.notEqual(object.timer, null);
  await w.wait(90 * SECOND);
  assert.equal(object.timer, null);
  assert.equal(object.sessions.size, 0);
});

test("when the object is cleared out of memory, the next beats put everyone back", async () => {
  const { w, all: [a, b], beat } = await lobby(2);
  await beat(a);
  await beat(b);
  w.env.PRESENCE.evict(MATCH);
  assert.deepEqual((await beat(a)).here, [a.profile]);
  assert.deepEqual((await beat(b)).here, [a.profile, b.profile]);
});

test("turning it off counts at once, and one can still see the others", async () => {
  const { w, all: [a, b], beat } = await lobby(2);
  await beat(a);
  await beat(b);
  const off = await beat(b, { share: false });
  assert.deepEqual([off.here, off.sharing, off.why], [[a.profile], false, undefined]);
  assert.deepEqual((await beat(a)).here, [a.profile]);
  assert.equal(w.count("playing"), 1);
  assert.equal((await beat(b)).sharing, true);
  assert.equal((await beat(a)).here.length, 2);
});

test("signing out counts at once, and so does having an account deleted or blocked", async () => {
  for (const how of ["leave", "delete", "block"]) {
    const { w, all: [a, b], beat } = await lobby(2);
    await beat(a);
    await beat(b);
    if (how === "block") await w.env.ACCOUNTS.get("accounts").block(b.user, true);
    else await w.api(`account/${how}`, {}, b.token);
    assert.deepEqual((await beat(a)).here, [a.profile], how);
    assert.deepEqual(code(await beat(b)), [401, "signin"], how);
    assert.deepEqual((await beat(a)).here, [a.profile], how);
  }
});

test("a session that has ended doesn't last a minute, even if the match was never told", async () => {
  const { w, all: [a, b], beat } = await lobby(2);
  await beat(a);
  await beat(b);
  w.env.ACCOUNTS.of("accounts").storage.sql.exec(`DELETE FROM sessions WHERE account = '${b.user}'`);
  let last = 0;
  for (let at = 0; at <= 75; at += 5) {
    await beat(b);
    if ((await beat(a)).here.length === 2) last = at;
    await w.wait(5 * SECOND);
  }
  assert.ok(last < 60, `still there after ${last} seconds`);
});

test("signing out while a beat is on its way leaves nothing behind", async () => {
  const { w, all: [a, b], beat } = await lobby(2), store = w.env.ACCOUNTS.of("accounts").object, holds = store.holds;
  await beat(a);
  Object.getPrototypeOf(store).holds = async function (...told) {
    const said = await holds.apply(this, told);
    await this.leave(told[0]);
    return said;
  };
  assert.equal((await beat(b)).sharing, false);
  Object.getPrototypeOf(store).holds = holds;
  assert.deepEqual((await beat(a)).here, [a.profile]);
});

test("someone else signing in on the same PC is only ever themselves", async () => {
  const { w, all: [a, b, c], beat } = await lobby(3);
  await beat(a);
  await beat(b);
  await w.api("account/leave", {}, b.token);
  assert.deepEqual((await beat(c)).here, [a.profile, c.profile]);
  const wrong = await beat(c, { profile: b.profile });
  assert.deepEqual([wrong.sharing, wrong.why, wrong.here], [false, "unclaimed", []]);
});

test("another player's profile can't be shown, and nor can one that isn't in the lobby", async () => {
  const { all: [a, b], beat, ids } = await lobby(2);
  const spoof = await beat(a, { profile: b.profile });
  assert.deepEqual([spoof.sharing, spoof.why, spoof.here], [false, "unclaimed", []]);
  assert.deepEqual((await beat(b)).here, [b.profile]);
  assert.deepEqual(code(await beat(a, { ids: ids.slice(1) })), [400, "bad"]);
});

test("without a claim one is shown as well", async () => {
  const { w, all: [a], beat, ids } = await lobby(1), token = await w.signIn(w.user("Birch"));
  await beat(a);
  const got = await w.api("presence", { match: MATCH, ids, share: true, profile: ids[5] }, token);
  assert.deepEqual([got.here, got.sharing, got.why], [[a.profile, ids[5]], true, undefined]);
  assert.deepEqual((await beat(a)).here, [a.profile, ids[5]]);
  // A copy of Padloom from when it could be turned off still can.
  assert.equal((await w.api("presence", { match: MATCH, ids, share: false, profile: ids[5] }, token)).sharing, false);
  assert.deepEqual((await beat(a)).here, [a.profile]);
});

test("and so is somebody without an account, who sees the others too", async () => {
  const { w, all: [a], beat, ids } = await lobby(1), loose = (n, more = {}) => w.api("presence", { match: MATCH, ids, share: true, profile: ids[n], run: RUN(n), ...more });
  await beat(a);
  assert.deepEqual(await loose(5), { status: 200, ok: true, here: [a.profile, ids[5]], every: 15, lasts: 45, sharing: true });
  assert.deepEqual((await loose(7)).here, [a.profile, ids[5], ids[7]]);
  assert.deepEqual((await beat(a)).here, [a.profile, ids[5], ids[7]]);
  // Two of them see each other with nobody signed in at all, and nothing of it is written down.
  assert.deepEqual((await loose(5, { match: NEXT })).here, [ids[5]]);
  assert.deepEqual((await loose(7, { match: NEXT })).here, [ids[5], ids[7]]);
  assert.equal(w.count("playing"), 1);
  assert.deepEqual(await w.api("presence/leave", { match: MATCH, run: RUN(5) }), { status: 200, ok: true });
  assert.deepEqual((await beat(a)).here, [a.profile, ids[7]]);
  await w.wait(45 * SECOND);
  assert.deepEqual((await beat(a)).here, [a.profile]);
});

test("without an account nobody can be shown as a player somebody has claimed", async () => {
  const { w, all: [a, b], beat, ids } = await lobby(2), loose = (profile, more = {}) => w.api("presence", { match: MATCH, ids, share: true, profile, run: RUN(1), ...more });
  await beat(a);
  const spoof = await loose(b.profile);
  assert.deepEqual([spoof.sharing, spoof.why, spoof.here], [false, "unclaimed", []]);
  assert.deepEqual((await beat(a)).here, [a.profile]);
  // Nor without saying what it goes by, or with a session that isn't one.
  for (const run of [undefined, "", "x", 5, `${RUN(1)}x`]) assert.deepEqual(code(await loose(ids[5], { run })), [401, "signin"]);
  assert.deepEqual(code(await w.api("presence", { match: MATCH, ids, share: true, profile: ids[5], run: RUN(1) }, "A".repeat(43))), [401, "signin"]);
  assert.deepEqual((await beat(a)).here, [a.profile]);
});

test("a profile that is claimed meanwhile is its owner's within a minute", async () => {
  const { w, all: [a], beat, ids } = await lobby(1), loose = () => w.api("presence", { match: MATCH, ids, share: true, profile: ids[1], run: RUN(1) });
  await beat(a);
  assert.equal((await loose()).sharing, true);
  const user = w.user("Birch", [psn("70000000999", "x")]);
  w.links.set("playstation:70000000999", ids[1]);
  const { token } = await own(w, user, ids[1]);
  await w.wait(45 * SECOND);
  assert.deepEqual([(await loose()).sharing, (await beat({ profile: ids[1], token })).sharing], [false, true]);
});

test("who asked to be left out of Padloom isn't shown", async () => {
  const { w, all: [a], beat, ids } = await lobby(1);
  await beat(a);
  await w.env.PLAYERS.get("players").remove(ids[5], true, true);
  forgetHidden();
  const got = await w.api("presence", { match: MATCH, ids, share: true, profile: ids[5], run: RUN(5) });
  assert.deepEqual([got.sharing, got.why, got.here], [false, undefined, [a.profile]]);
  assert.deepEqual((await beat(a)).here, [a.profile]);
});

test("a match can't be filled up by those without an account", async () => {
  const { w, all: [a], beat, ids } = await lobby(1);
  await beat(a);
  for (let n = 0; n < 60; n++) {
    await w.api("presence", { match: MATCH, ids, share: true, profile: ids[5], run: RUN(100 + n) });
    await w.wait(100);
  }
  assert.equal(w.env.PRESENCE.of(MATCH).object.sessions.size, 41);
  assert.deepEqual((await beat(a)).here, [a.profile, ids[5]]);
});

test("the match's id isn't enough to be told who is there", async () => {
  const { w, all: [a, b], beat, ids } = await lobby(2), token = await w.signIn(w.user("Birch")), look = async (profile, all = ids) => (await w.api("presence", { match: MATCH, ids: all, share: false, profile }, token)).here;
  await beat(a);
  assert.deepEqual(await look(ids[5]), [a.profile]);
  // Not without saying which player they are, nor as one who isn't in the match, or whom somebody else has claimed.
  assert.deepEqual(await look(null), []);
  assert.deepEqual(await look(id(50), [...ids.slice(0, 9), id(50)]), []);
  assert.deepEqual(await look(a.profile), []);
  assert.deepEqual(await look(b.profile), []);
});

test("once a claim is stale, given up or released, one is shown like anybody without", async () => {
  const { w, all: [a, b], beat } = await lobby(2), store = w.env.ACCOUNTS.get("accounts");
  await beat(a);
  await beat(b);
  w.links.clear();
  assert.equal((await w.api("claims/recheck", { user: b.profile }, b.token)).claim.status, "stale");
  assert.deepEqual((await beat(a)).here, [a.profile]);
  const got = await beat(b);
  assert.deepEqual([got.sharing, got.why], [true, undefined]);
  assert.equal((await w.api("claims/remove", { user: a.profile }, a.token)).status, 200);
  assert.deepEqual((await beat(b)).here, [b.profile]);
  assert.equal((await beat(a)).sharing, true);
  assert.equal(await store.release("1", b.profile), true);
  await w.wait(45 * SECOND);
  assert.equal((await beat(b)).sharing, true);
});

test("nobody outside the lobby that was asked about is told of", async () => {
  const { all: [a, b, c], beat, w } = await lobby(3);
  for (const p of [a, b, c]) await beat(p);
  assert.deepEqual((await beat(a, { ids: [a.profile, c.profile] })).here, [a.profile, c.profile]);
  assert.deepEqual((await beat(a, { ids: [], profile: null, share: false })).here, []);
  assert.deepEqual((await w.api("presence", { match: MATCH, ids: [id(50)], share: false }, a.token)).here, []);
});

test("a new match starts empty, and the last one runs out", async () => {
  const { w, all: [a, b], beat } = await lobby(2);
  await beat(a);
  await beat(b);
  assert.deepEqual((await beat(a, { match: NEXT })).here, [a.profile]);
  await w.wait(45 * SECOND);
  assert.deepEqual((await beat(b)).here, [b.profile]);
  assert.deepEqual(w.rows("playing").map((p) => p.game).sort(), [MATCH, NEXT]);
  // Leaving the old match late says nothing about the new one.
  await w.api("presence/leave", { match: MATCH }, a.token);
  assert.equal(w.rows("playing").some((p) => p.game === NEXT), true);
});

test("a new name changes nothing, since it goes by the id", async () => {
  const { w, all: [a, b], beat } = await lobby(2);
  w.profiles.get(b.profile).username = "Birch";
  await beat(a);
  assert.deepEqual((await beat(b)).here, [a.profile, b.profile]);
  assert.equal((await w.api("claims/recheck", { user: b.profile }, b.token)).claim.name, "Birch");
  assert.equal((await beat(a)).here.length, 2);
});

test("the accounts are asked about someone once in 45 seconds, not with every beat", async () => {
  const { w, all: [a], beat } = await lobby(1), store = Object.getPrototypeOf(w.env.ACCOUNTS.of("accounts").object), holds = store.holds;
  let asked = 0;
  store.holds = function (...told) { asked++; return holds.apply(this, told); };
  for (let n = 0; n < 6; n++) {
    await beat(a);
    await w.wait(15 * SECOND);
  }
  store.holds = holds;
  assert.equal(asked, 2);
});

test("where someone is shown is forgotten after a match at the latest", async () => {
  const { w, all: [a], beat } = await lobby(1);
  await beat(a);
  assert.equal(w.count("playing"), 1);
  await w.wait(3 * 3600 * SECOND + 2 * SECOND);
  assert.equal(w.count("playing"), 0);
});

test("what isn't a match or a lobby is refused", async () => {
  const { w, all: [a], beat, ids } = await lobby(1);
  for (const bad of [{ match: "ranked" }, { match: null }, { ids: "x" }, { ids: null }, { ids: ["Nordwind"] }, { ids: [...ids, id(11)] }, { share: "yes" }, { share: undefined }, { profile: "Nordwind" }, { name: "Nordwind" }]) assert.deepEqual(code(await beat(a, bad)), [400, "bad"], JSON.stringify(bad));
  assert.deepEqual(code(await w.api("presence/leave", {}, a.token)), [400, "bad"]);
  assert.deepEqual(code(await w.api("presence", undefined, a.token)), [404, "not_found"]);
  assert.deepEqual(code(await w.api("presence/else", {}, a.token)), [404, "not_found"]);
  assert.deepEqual(code(await w.api("presence", { match: MATCH, ids, share: false }, "A".repeat(43))), [401, "signin"]);
});

test("nothing in the match says who or where anyone is", async () => {
  const { w, all: [a, b], beat } = await lobby(2);
  await beat(a);
  await beat(b);
  await w.api("presence", { match: MATCH, ids: [a.profile, id(6)], share: true, profile: id(6), run: RUN(5) });
  const { object, storage } = w.env.PRESENCE.of(MATCH), text = JSON.stringify([...object.sessions]);
  for (const never of [a.user, b.user, "Player", "203.0.113.1", a.token, RUN(5), "Pawn", "Rook"]) assert.ok(!text.includes(never), never);
  assert.deepEqual(storage.sql.exec("SELECT name FROM sqlite_master").toArray(), []);
});

test("saying it too often is refused", async () => {
  const w = world({ limits: { BEATS: 3 } }), token = await w.signIn(w.user("Birch"));
  for (let n = 0; n < 3; n++) assert.equal((await w.api("presence", { match: MATCH, ids: [], share: false }, token)).status, 200);
  assert.deepEqual(code(await w.api("presence", { match: MATCH, ids: [], share: false }, token)), [429, "limited"]);
});
