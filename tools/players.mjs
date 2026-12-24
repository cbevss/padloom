// The Siege players padloom.app knows by name (see worker/players.js). For Padloom's maker.
//
//   node tools/players.mjs                      how many there are, and how many searches they answered
//   node tools/players.mjs remove pc Nordwind   takes a player out and keeps them out, when they ask for it
//   node tools/players.mjs allow <id>           lets them back in
//
// Taking someone out needs their id, which is one look-up at stats.cc.

import { SITE, ask, stop } from "./signed.mjs";

const [what = "about", ...rest] = process.argv.slice(2);
const set = async (id, out) => (await (await ask("/api/players/remove", { id, out })).json()).ok;

if (what === "about") {
  const a = await (await ask("/api/players")).json();
  console.log(`${a.players} players and ${a.parts} searches known, each for ${a.hours} hours after stats.cc last gave it. ${a.removed} asked to be left out.`);
  for (const d of a.days) console.log(`  ${d.day}  ${d.here} searches answered here, ${d.asked} by stats.cc`);
} else if (what === "remove" && rest.length >= 2) {
  const [platform, ...name] = rest;
  const got = await fetch(new URL(`/api/r6/profile/${platform}/${encodeURIComponent(name.join(" "))}`, SITE), { signal: AbortSignal.timeout(30000) }), who = await got.json().catch(() => ({}));
  if (!got.ok || !who.id) stop(`stats.cc has no ${name.join(" ")} on ${platform} (${got.status} ${who.kind || ""}). The platforms are pc, playstation and xbox.`);
  console.log((await set(who.id, true)) ? `${who.username} is out and stays out. To undo it: node tools/players.mjs allow ${who.id}` : "That didn't work.");
} else if (what === "allow" && rest.length === 1) {
  console.log((await set(rest[0], false)) ? "They may be kept again." : "That isn't a player's id.");
} else {
  stop("Use: about, remove PLATFORM NAME, allow ID");
}
