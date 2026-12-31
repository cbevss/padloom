// Two players side by side.

import * as ask from "./asks.js";
import { PLATFORMS, currentSeason, highest, isName, nameOf, playerPath, playlistName, playlistsOf, say, seasonCode, seasonHigh, seasonName, seasonsOf, totals, versus, whole } from "./figures.js";
import { badge, button, choose, face, h, note, panel, platformName } from "./draw.js";
import { finder } from "./find.js";

/** Who an address means: "pc/Nordwind". */
function whoIs(text) {
  const cut = (text || "").indexOf("/"), platform = (text || "").slice(0, cut), name = (text || "").slice(cut + 1);
  return cut > 0 && Object.hasOwn(PLATFORMS, platform) && isName(name) ? { platform, name } : null;
}
const written = (p) => `${p.platform}/${p.username}`;

export async function compare(cx) {
  const asked = ["a", "b"].map((k) => whoIs(cx.params.get(k))), config = await ask.config();
  const got = await Promise.all(asked.map(async (w) => { if (!w) return null; try { return await ask.profile(w); } catch (e) { return { trouble: e.status === 404 ? `Nobody called ${w.name} on ${PLATFORMS[w.platform]}.` : e.message }; } }));
  if (!cx.live()) return;
  const both = got.map((p) => (p && !p.trouble && !p.hidden ? p : null)), put = (i) => (p) => cx.set({ [i ? "b" : "a"]: written(p) });
  const seat = (i) => {
    const p = both[i];
    if (!p) return h("div", { class: "seat empty" }, finder(put(i), { label: i ? "Second player" : "First player" }), got[i] ? h("p", { class: "quiet" }, got[i].trouble || "This player has hidden their stats.") : null);
    return h("div", { class: "seat" }, face(p, 72), h("div", {}, h("a", { href: playerPath(p) }, h("b", {}, p.username)), h("small", {}, `${platformName(p.platform)}, level ${whole(p.level || 0)}`)), button("Change", () => cx.set({ [i ? "b" : "a"]: null }), { kind: "quiet" }));
  };
  const stars = ask.starred().concat(ask.recent()).filter((s, i, list) => list.findIndex((o) => o.id === s.id) === i && !both.some((p) => p?.id === s.id)).slice(0, 8), free = both.indexOf(null);
  const seats = h("div", { class: "seats" }, seat(0), both[0] && both[1] ? button("Swap", () => cx.set({ a: written(both[1]), b: written(both[0]) }), { kind: "quiet", icon: "versus" }) : h("span", {}, "and"), seat(1));
  const title = both[0] && both[1] ? `${both[0].username} and ${both[1].username}` : "Compare two players";
  cx.paint(title, h("div", { class: "headed" }, h("h1", {}, "Compare two players")), seats,
    free >= 0 && stars.length ? h("section", { class: "known" }, h("h2", {}, "Players you looked up"), h("ul", {}, stars.map((s) => h("li", {}, h("button", { type: "button", on: { click: () => put(free)(s) } }, face(s, 38), h("span", {}, h("b", {}, s.username), h("small", {}, platformName(s.platform)))))))) : null,
    both[0] && both[1] ? table(cx, config, both) : null);
}

function table(cx, config, both) {
  const now = currentSeason(config), played = both.map((p) => seasonsOf(config, p)), any = [...new Set(played.flat())].sort((a, b) => ((config.seasons?.[a]?.started_at || "") < (config.seasons?.[b]?.started_at || "") ? 1 : -1)), shared = any.filter((s) => played.every((of) => of.includes(s)));
  const usual = shared[0] || any[0] || now, asked = cx.params.get("season"), season = asked === "all" ? null : any.includes(asked) ? asked : usual, lists = [...new Set(both.flatMap((p) => playlistsOf(config, p)))], playlist = lists.includes(cx.params.get("playlist")) ? cx.params.get("playlist") : null;
  const rows = versus(config, both, season, playlist), leads = [0, 1].map((i) => rows.filter((r) => r.ahead === i).length), high = both.map((p) => highest(config, p)), beat = high[0] && high[1] && high[0].height !== high[1].height ? (high[0].height > high[1].height ? 0 : 1) : null;
  const end = (i, x, when) => h("div", { class: `end ${i ? "b" : "a"} ${x && beat === i && !when ? "ahead" : ""}` }, x ? [badge(config, x.slug, x.when, 56), h("span", {}, h("b", {}, x.name), h("small", {}, when ? `${whole(x.points)} RP` : `${whole(x.points)} RP, ${seasonCode(config, x.season)}`))] : h("span", { class: "quiet" }, "Not ranked"));
  const line = (r) => {
    const [a, b] = r.of, most = Math.max(a || 0, b || 0) || 1;
    return h("div", { class: "line" }, h("span", { class: `a ${r.ahead === 0 ? "ahead" : ""}` }, say(r.kind, a)), h("span", { class: "meter a", "aria-hidden": "true" }, h("i", { style: { width: `${(100 * (a || 0)) / most}%` } })), h("span", { class: "what" }, r.name), h("span", { class: "meter b", "aria-hidden": "true" }, h("i", { style: { width: `${(100 * (b || 0)) / most}%` } })), h("span", { class: `b ${r.ahead === 1 ? "ahead" : ""}` }, say(r.kind, b)));
  };
  const some = both.every((p) => totals(config, p, season, playlist).matches);
  return h("div", { class: "versus" },
    h("div", { class: "picks" }, choose("Season", [...any.map((s) => [s, seasonName(config, s)]), ["all", "Every season"]], season ?? "all", (v) => cx.set({ season: v === usual ? null : v })), choose("Playlist", [["", "All playlists"], ...lists.map((l) => [l, playlistName(config, l)])], playlist || "", (v) => cx.set({ playlist: v || null }))),
    panel(null, null, h("div", { class: "line ranks" }, end(0, high[0]), h("span", { class: "what" }, "Highest rank ever"), end(1, high[1])), rows.map(line)),
    some ? h("p", { class: "legend middle" }, h("span", { class: "key a" }, `${both[0].username} is ahead in ${leads[0]}`), h("span", { class: "key b" }, `${both[1].username} is ahead in ${leads[1]}`)) : note("One of them has no matches that fit these choices."),
    panel("Highest rank by season", null, any.map((s) => { const x = both.map((p) => seasonHigh(config, p, s)); return x[0] || x[1] ? h("div", { class: "line ranks" }, end(0, x[0], true), h("span", { class: "what" }, nameOf(config, "seasons", s), h("small", {}, seasonCode(config, s))), end(1, x[1], true)) : null; })));
}
