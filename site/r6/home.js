// The first page: the search, everyone this browser remembers, how all ranked players stand, and the best of them.

import * as ask from "./asks.js";
import { crowd, currentSeason, isRanked, playerPath, playlistName, rates, say, seasonName, seasonWhen, whole } from "./figures.js";
import { badge, either, h, ladder, lazily, person, table } from "./draw.js";
import { finder, remembered } from "./find.js";

export async function home(cx) {
  const config = ask.config(), family = cx.params.get("platform") === "console" ? "console" : "pc", queue = cx.params.get("queue") === "ranked" ? "ranked" : "ranked-solo";
  const queues = async () => { const c = await config; return c.playlists?.["ranked-solo"] ? ["ranked-solo", "ranked"] : ["ranked"]; };

  cx.paint(null,
    h("div", { class: "hero" },
      h("h1", {}, "Look up any Rainbow Six Siege player"),
      finder((p) => cx.go(playerPath(p)), { big: true, label: "Player name" }),
      h("p", { class: "small" }, "Rank, K/D, win rate, matches round by round, operators, maps and every season, on PC, PlayStation and Xbox.")),
    remembered("Your starred players", ask.starred(), ask.star, "Take the star from"),
    remembered("Looked up lately", ask.recent().filter((p) => !ask.isStarred(p)), ask.unseen, "Forget"),
    h("section", { class: "standing" }, lazily(4, async () => {
      const c = await config, season = currentSeason(c), slug = (await queues()).includes(queue) ? queue : "ranked", of = crowd(await ask.crowd(family, slug, season));
      const head = h("header", {}, h("div", {}, h("h2", {}, "Where everyone stands"), h("p", {}, of ? `${whole(of.all)} ranked players on ${family === "pc" ? "PC" : "consoles"} in ${playlistName(c, slug)}, ${seasonName(c, season)}` : "")),
        h("div", { class: "row" }, either("Platform", [["pc", "PC"], ["console", "Console"]], family, (v) => cx.set({ platform: v === "pc" ? null : v })), either("Queue", (await queues()).map((q) => [q, q === "ranked" ? "Flex" : "Solo/Duo"]), slug, (v) => cx.set({ queue: v === "ranked-solo" ? null : v }))));
      return [head, of ? ladder(c, of, { big: true, when: seasonWhen(c, season) }) : h("p", { class: "note" }, "stats.cc hasn't counted this season's ranks yet.")];
    })),
    h("section", { class: "standing" }, lazily(6, async () => {
      const c = await config, season = currentSeason(c), slug = (await queues()).includes(queue) ? queue : "ranked", when = seasonWhen(c, season);
      const { entries = [] } = await ask.board({ mode: slug, stat: "rp", platform: family, season, page: 1 }), one = slug === "ranked" ? "ranked_season_record" : "ranked_solo_season_record";
      const kd = (e) => rates({ matches: 0, wins: 0, losses: 0, abandons: 0, headshots: 0, aimed: 0, assists: 0, ...e.record }).kd;
      return [h("header", {}, h("h2", {}, `The best in ${playlistName(c, slug)}`), h("a", { class: "btn", href: `/r6/leaderboards?mode=${slug}&platform=${family}` }, "Full leaderboard")),
        table([
          { name: "", left: true, class: "place", show: (e) => whole(e.position) },
          { name: "Player", left: true, class: "wide", show: (e) => person(e.profile) },
          { name: "Rank points", show: (e) => h("span", { class: "ranked" }, isRanked(e.profile[one]?.rank) && badge(c, e.profile[one].rank, when, 28), h("b", {}, whole(e.value))) },
          { name: "Matches", show: (e) => say("whole", e.record?.matches ?? null) },
          { name: "Win rate", show: (e) => say("percent", e.record?.wr ?? null) },
          { name: "K/D", show: (e) => say("two", e.record ? kd(e) : null) },
        ], entries.slice(0, 10), { label: "The ten best ranked players" })];
    })));
}
