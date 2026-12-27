// The made-up world on a port of this PC, for Padloom itself to talk to. src/claims.rs says how a
// test of it is run with this: node worker/tests/serve.mjs 8812

import http from "node:http";
import { mock } from "node:test";
import { FRIEND, LOGIN, id, siege, world } from "./fakes.mjs";

const port = Number(process.argv[2]);
/** The hour it really is: Padloom's own clock goes on while it asks. */
const now = () => mock.timers.setTime(Math.max(Date.now(), Math.floor(performance.timeOrigin + performance.now())));

async function serve() {
  now();
  const w = world({ linked: false }), boss = w.user("Rook1"), birch = w.user("Birch");
  w.profiles.set(id(1), siege(id(1), id(1), "pc", "Nordwind"));
  const tokens = { boss: await w.signIn(boss), birch: await w.signIn(birch) };
  await w.env.ACCOUNTS.get("accounts").setAdmin(boss, true);

  // What Ubisoft says to the maker's PC, which nothing of padloom.app has a part in.
  const session = (headers) => {
    if (headers.authorization === `Basic ${Buffer.from(`${LOGIN.email}:${LOGIN.password}`).toString("base64")}`) return [200, { ticket: null, twoFactorAuthenticationTicket: "two-step" }];
    if (headers.authorization !== "ubi_2fa_v1 t=two-step" || headers["ubi-2facode"] !== "123456") return [401, { httpCode: 401 }];
    w.remembered.add("the-makers-own-lasting-ticket");
    return [200, { ticket: "short", sessionId: "s", profileId: FRIEND.me, nameOnPlatform: FRIEND.name, rememberMeTicket: "the-makers-own-lasting-ticket" }];
  };
  http.createServer(async (q, a) => {
    now();
    const parts = [];
    for await (const part of q) parts.push(part);
    const body = Buffer.concat(parts).toString(), url = new URL(q.url, "http://127.0.0.1");
    const say = (status, said) => (a.writeHead(status, { "content-type": "application/json" }), a.end(JSON.stringify(said)));
    if (url.pathname === "/v3/profiles/sessions") return say(...session(q.headers));
    if (url.pathname === "/test/start") return say(200, { boss: { id: boss, token: tokens.boss }, birch: { id: birch, token: tokens.birch }, profile: id(1) });
    // Somebody sends a friend request, or takes it back.
    if (url.pathname === "/test/friend") return url.searchParams.get("state") ? w.friends.set(id(1), url.searchParams.get("state")) : w.friends.delete(id(1)), say(200, {});
    const got = await w.go(q.url, { method: q.method, body: body || undefined, token: q.headers.authorization?.replace("Bearer ", "") });
    a.writeHead(got.status, { "content-type": "application/json" });
    a.end(await got.text());
  }).listen(port, "127.0.0.1", () => console.log("up"));
}

// Without a port it was only looked at by something that runs every file here.
if (port) await serve();
