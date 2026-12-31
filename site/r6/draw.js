// The pieces the player lookup is made of. Everything stats.cc or a player wrote goes on the
// page as plain text, never as markup.

import { rankArt, isRanked, rankName, rankTint, nameOf, n, playerPath, PLATFORMS, say, share, whole, signed, top } from "./figures.js";

const SVG = "http://www.w3.org/2000/svg";
function made(el, props, kids) {
  for (const [key, value] of Object.entries(props || {})) {
    if (value === null || value === undefined || value === false) continue;
    if (key === "on") for (const [what, does] of Object.entries(value)) el.addEventListener(what, does);
    else if (key === "style") for (const [name, v] of Object.entries(value)) el.style.setProperty(name, v);
    else if (key === "tip") tipped(el, value);
    else el.setAttribute(key, value === true ? "" : value);
  }
  el.append(...kids.flat(9).filter((k) => k !== null && k !== undefined && k !== false));
  return el;
}
/** An element, with its attributes, its listeners (`on`), its styles (`style`), its hint (`tip`) and what is in it. */
export const h = (tag, props, ...kids) => made(document.createElement(tag), props, kids);
export const s = (tag, props, ...kids) => made(document.createElementNS(SVG, tag), props, kids);

// ---- the hint that follows the pointer ----

const hint = document.getElementById("tip");
function showTip(what, x, y) {
  hint.replaceChildren(...[typeof what === "function" ? what() : what].flat());
  hint.hidden = false;
  const { width, height } = hint.getBoundingClientRect(), w = document.documentElement.clientWidth;
  hint.style.left = `${Math.max(8, Math.min(x - width / 2, w - width - 8))}px`;
  hint.style.top = `${y - height - 14 < 8 ? y + 22 : y - height - 14}px`;
}
export const hideTip = () => (hint.hidden = true);
function tipped(el, what) {
  el.addEventListener("pointermove", (e) => e.pointerType !== "touch" && showTip(what, e.clientX, e.clientY));
  el.addEventListener("pointerleave", hideTip);
  const at = () => { const r = el.getBoundingClientRect(); showTip(what, r.left + r.width / 2, r.top); };
  el.addEventListener("focus", () => el.matches(":focus-visible") && at());
  el.addEventListener("blur", hideTip);
  el.addEventListener("click", (e) => e.pointerType === "touch" && !el.closest("a, button, summary") && at());
}
addEventListener("scroll", hideTip, { passive: true });
/** A hint of a heading and lines of a name and a figure. */
export const lines = (title, ...rows) => [h("b", {}, title), ...rows.filter(Boolean).map((r) => (Array.isArray(r) ? h("span", { class: "pair" }, h("span", {}, r[0]), h("span", {}, r[1])) : h("span", {}, r)))];

// ---- small things ----

const PATHS = {
  star: "M12 3.6l2.6 5.3 5.8.8-4.2 4.1 1 5.8-5.2-2.7-5.2 2.7 1-5.8L3.6 9.7l5.8-.8z",
  search: "M10.8 4a6.8 6.8 0 1 1 0 13.6 6.8 6.8 0 0 1 0-13.6zM15.8 15.8 20.4 20.4",
  versus: "M7.5 4.5 3.5 8.5l4 4M3.5 8.5h13M16.5 11.5l4 4-4 4M20.5 15.5h-13",
  link: "M10 14a4 4 0 0 0 5.7 0l3.1-3.1a4 4 0 0 0-5.7-5.7l-1.2 1.2M14 10a4 4 0 0 0-5.7 0l-3.1 3.1a4 4 0 0 0 5.7 5.7l1.2-1.2",
  again: "M19.5 12a7.5 7.5 0 1 1-2.2-5.3M19.5 3.8v4.4h-4.4",
  close: "M6.5 6.5l11 11M17.5 6.5l-11 11",
  chevron: "M9 5.5l6.5 6.5L9 18.5",
  down: "M5.5 9l6.5 6.5L18.5 9",
};
export const icon = (name, more = {}) => s("svg", { viewBox: "0 0 24 24", class: `icon ${more.class || ""}`, "aria-hidden": "true" }, s("path", { d: PATHS[name] }));

const grade = (g) => (g > 0 ? "good" : g < 0 ? "bad" : null);
/** A figure in its colour: green where it is good and red where it is bad. */
export const graded = (text, g, more = "") => h("span", { class: [grade(g), more].filter(Boolean).join(" ") || null }, text);
export const points = (rp, unit = true) => (rp === null ? null : graded(signed(rp) + (unit ? " RP" : ""), rp));

export function button(text, does, { kind = "", icon: of, ...more } = {}) {
  return h("button", { type: "button", class: `btn ${kind}`, on: { click: does }, ...more }, of && icon(of), h("span", {}, text));
}

/** Somebody's picture at Ubisoft, over their first letter for whoever has none. */
export function face(p, size = 36, tint = null) {
  const el = h("span", { class: "face", style: { "--size": `${size}px`, ...(tint ? { "--tint": tint } : {}) }, "aria-hidden": "true" }, (p.username || "?")[0].toUpperCase());
  if (/^[0-9a-f-]{36}$/i.test(p.user_id || "")) {
    const img = h("img", { src: `https://ubisoft-avatars.akamaized.net/${p.user_id}/default_146_146.png`, alt: "", width: size, height: size, loading: "lazy", referrerpolicy: "no-referrer" });
    img.addEventListener("error", () => img.remove());
    el.append(img);
  }
  return el;
}

/** A rank's badge, as it looked in the season it is of. */
export const badge = (config, slug, when, size = 40, tip = null) => h("img", { class: "badge", src: rankArt(slug, when), alt: rankName(config, slug), width: size, height: size, loading: "lazy", tip });

/** An operator's icon, or their first letters for one there is no picture of. */
export function operator(config, slug, size = 32, more = {}) {
  if (!slug) return h("span", { class: `op none ${more.class || ""}`, style: { "--size": `${size}px` }, tip: more.tip ?? null, "aria-label": "Unknown operator", role: "img" }, "?");
  const name = nameOf(config, "operators", slug), img = h("img", { class: `op ${more.class || ""}`, src: `/r6/art/operators/${slug}.webp`, alt: name, width: size, height: size, loading: "lazy", tip: more.tip ?? null });
  img.addEventListener("error", () => img.replaceWith(h("span", { class: `op none ${more.class || ""}`, style: { "--size": `${size}px` }, tip: more.tip ?? null }, name.slice(0, 2))));
  return img;
}

/** A link to somebody's page, with their name. */
export const person = (p, more = {}) => h("a", { class: "person", href: playerPath(p), ...more }, face(p, 30), h("span", { class: "name" }, p.username));

/** A list to choose one thing from, under what it is. */
export function choose(label, options, value, does) {
  const list = h("select", { "data-key": `choose-${label}`, on: { change: () => does(list.value) } }, options.map(([v, name]) => h("option", { value: v }, name)));
  list.value = value;
  return h("label", { class: "choose" }, h("span", {}, label), h("span", { class: "box" }, list, icon("down")));
}
/** A few choices side by side. */
export function either(label, options, value, does) {
  const all = options.map(([v, name]) => h("button", { type: "button", "data-key": `either-${label}-${v}`, "aria-pressed": String(v === value), on: { click: (e) => {
    if (v === value) return;
    value = v;
    all.forEach((b) => b.setAttribute("aria-pressed", String(b === e.currentTarget)));
    does(v);
  } } }, name));
  return h("div", { class: "either", role: "group", "aria-label": label }, all);
}

/** Something said where there is nothing to show, with what can be done about it. */
export const note = (text, ...more) => h("div", { class: "note" }, h("p", {}, text), more.length ? h("div", { class: "row" }, more) : null);
export const waiting = (rows = 3) => h("div", { class: "waiting", role: "status", "aria-label": "Loading" }, Array.from({ length: rows }, () => h("span")));

export const panel = (title, side, ...kids) => h("section", { class: "panel" }, title ? h("header", {}, h("h2", {}, title), side) : null, kids);

/** Figures in a row of their own: [name, figure, how good it is, what is said under it]. */
export const figures = (list, more = "") => h("dl", { class: `figures ${more}` }, list.filter(Boolean).map(([name, value, g, under]) => h("div", {}, h("dt", {}, name), h("dd", { class: grade(g) }, value), under ? h("dd", { class: "under" }, under) : null)));

/** Fills a place on the page once it is about to be seen, so nothing is looked up for nobody. */
export function lazily(rows, fill) {
  const el = h("div", { class: "lazy" }, waiting(rows));
  const load = async () => {
    try { el.replaceChildren(...[await fill()].flat().filter(Boolean)); } catch (e) {
      if (!e.kind && e.status === undefined) console.error(e);
      el.replaceChildren(note(e.status === undefined ? "Something went wrong here." : e.message, button("Try again", () => { el.replaceChildren(waiting(rows)); load(); })));
    }
  };
  const near = new IntersectionObserver((seen) => { if (seen.some((x) => x.isIntersecting)) near.disconnect(), load(); }, { rootMargin: "240px" });
  near.observe(el);
  return el;
}

// ---- tables ----

/**
 * A table that can be sorted by its headings. A column is { name, of: what it is sorted by, show: what it says,
 * left, tip }. `open` gives what a row shows when it is pressed. `more` is how many rows there are before the rest is asked for.
 */
export function table(columns, rows, { sort = null, open = null, more = 0, mark = null, label } = {}) {
  let by = sort ?? -1, down = true, all = !more;
  const body = h("tbody"), heads = columns.map((c, i) => {
    if (!c.of) return h("th", { scope: "col", class: c.left ? "left" : null }, c.name);
    return h("th", { scope: "col", class: c.left ? "left" : null }, h("button", { type: "button", on: { click: () => { (down = by === i ? !down : !c.up), (by = i), fill(); } } }, c.name));
  });
  const fill = () => {
    const key = columns[by]?.of, list = key ? [...rows].sort((a, b) => {
      const [x, y] = [key(a), key(b)];
      // What isn't known comes last, whichever way it is sorted.
      if (x === null || y === null) return (x === null) - (y === null);
      return (typeof x === "string" ? x.localeCompare(y) : x - y) * (down ? -1 : 1);
    }) : rows;
    heads.forEach((th, i) => (i === by ? th.setAttribute("aria-sort", down ? "descending" : "ascending") : th.removeAttribute("aria-sort")));
    body.replaceChildren(...(all ? list : list.slice(0, more)).flatMap((r) => {
      const cells = columns.map((c, i) => h(i ? "td" : "th", { class: [c.left && "left", c.class].filter(Boolean).join(" ") || null, scope: i ? null : "row" }, c.show(r)));
      if (!open) return [h("tr", { class: mark?.(r) ? "me" : null }, cells)];
      const inside = h("tr", { class: "inside", hidden: true });
      const press = h("button", { type: "button", class: "opens", "aria-expanded": "false", "aria-label": `More about ${open.name(r)}`, on: { click: (e) => { e.stopPropagation(); turn(); } } }, icon("down"));
      const turn = () => {
        if (!inside.firstChild) inside.append(h("td", { colspan: columns.length + 1 }, open.show(r)));
        inside.hidden = !inside.hidden;
        press.setAttribute("aria-expanded", String(!inside.hidden));
      };
      return [h("tr", { class: "pressable", on: { click: (e) => !e.target.closest("a") && turn() } }, cells, h("td", { class: "last" }, press)), inside];
    }));
  };
  fill();
  const rest = more && rows.length > more ? button(`Show all ${rows.length}`, () => { all = true; fill(); rest.remove(); }, { kind: "quiet" }) : null;
  return h("div", { class: "tabled" }, h("div", { class: "scroller", tabindex: "0", role: "region", "aria-label": label }, h("table", {}, h("thead", {}, h("tr", {}, heads, open ? h("td") : null)), body)), rest);
}

/** A bar of how much of the most something is. */
export const bar = (part, tint = null) => h("span", { class: "bar", "aria-hidden": "true" }, h("i", { style: { width: `${Math.max(0, Math.min(100, part))}%`, ...(tint ? { background: tint } : {}) } }));
/** A bar from the middle: to the right for more than half, to the left for less. */
export const swing = (percent) => (percent === null ? null : h("span", { class: "swing", "aria-hidden": "true" }, h("i", { class: percent >= 50 ? "good" : "bad", style: { left: `${Math.min(percent, 50)}%`, width: `${Math.max(Math.abs(percent - 50), 1)}%` } })));

// ---- charts ----

/** Draws a chart as wide as its place is, and again when that changes. */
function fitted(height, draw, label) {
  const el = h("div", { class: "chart", style: { height: `${height}px` }, role: "img", "aria-label": label });
  let had = 0;
  new ResizeObserver(([e]) => { const w = Math.round(e.contentRect.width); if (w && w !== had) (had = w), el.replaceChildren(...[draw(w, height)].flat()); }).observe(el);
  return el;
}

/** How every ranked player stands: a bar for each division in its tier's colour, with the tier's badge under them. */
export function ladder(config, of, { you = -1, when = [11, 4], big = false } = {}) {
  const most = Math.max(...of.ranks.map((r) => r.count)), tiers = [];
  let above = of.all;
  const tops = of.ranks.map((r) => { const t = share(above, of.all); above -= r.count; return t; });
  of.ranks.forEach((r, i) => {
    const tier = config.ranks?.[r.slug]?.tier || r.slug;
    if (tiers.at(-1)?.tier !== tier) tiers.push({ tier, from: i, slugs: [] });
    tiers.at(-1).slugs.push(r);
  });
  const said = tiers.map((t) => `${nameOf(config, "rank_tiers", t.tier).replace("Champions", "Champion")} ${say("percent", share(t.slugs.reduce((a, r) => a + r.count, 0), of.all))}`).join(", ");
  return h("div", { class: `ladder ${big ? "big" : ""}`, role: "img", "aria-label": `Ranked players by tier: ${said}` }, tiers.map((t) => h("div", { class: "tier", style: { "--tint": rankTint(config, t.slugs[0].slug), "flex-grow": t.slugs.length } },
    h("div", { class: "bars" }, t.slugs.map((r, i) => h("span", { class: t.from + i === you ? "you" : null, tip: () => lines(rankName(config, r.slug), ["Players", whole(r.count)], ["Share", `${share(r.count, of.all).toFixed(share(r.count, of.all) < 1 ? 2 : 1)}%`], ["This rank or higher", top(tops[t.from + i])], t.from + i === you && "This player") }, h("i", { style: { height: `${Math.max((100 * r.count) / most, 1)}%` } })))),
    h("img", { src: rankArt(t.slugs.at(-1).slug, when), alt: "", width: big ? 56 : 32, height: big ? 56 : 32 }))));
}

/** A round step for an axis, so that there are about `about` of them. */
function step(range, about) {
  const raw = range / Math.max(about, 1), size = 10 ** Math.floor(Math.log10(raw || 1));
  return [1, 2, 2.5, 5, 10].map((m) => m * size).find((v) => v >= raw) || size * 10;
}
const day = (at, more = {}) => new Date(at).toLocaleDateString("en-GB", { day: "numeric", month: "long", ...more });

/** The rank points of a season after every match, with the ranks they go through at the side. */
export function climbChart(config, season, list, height = 260) {
  const lo0 = Math.min(...list.map((p) => p.points)), hi0 = Math.max(...list.map((p) => p.points)), room = Math.max((hi0 - lo0) * 0.08, 30), lo = Math.max(lo0 - room, 0), hi = hi0 + room;
  return fitted(height, (w, tall) => {
    const narrow = w < 520, left = narrow ? 80 : 104, right = 12, base = tall - 26, y = (p) => 10 + (base - 10) * (1 - (p - lo) / (hi - lo)), x = (i) => left + ((w - left - right) * i) / Math.max(list.length - 1, 1);
    const ranks = (config.seasons?.[season]?.ranks || []).map((r) => ({ r, from: config.ranks?.[r]?.min_points })).filter((r) => r.from > lo && r.from < hi), every = Math.max(1, Math.ceil(ranks.length / 7));
    const shown = ranks.filter((_, i) => i % every === 0), path = list.map((p, i) => `${i ? "L" : "M"}${x(i).toFixed(1)} ${y(p.points).toFixed(1)}`).join("");
    const ticks = narrow ? 3 : 5, at = Array.from({ length: ticks }, (_, i) => Math.round(((list.length - 1) * i) / (ticks - 1))).filter((v, i, all) => all.indexOf(v) === i);
    const line = s("line", { class: "cross", y1: 6, y2: base, hidden: true }), dot = s("circle", { class: "dot", r: 5, hidden: true }), end = list.at(-1);
    const svg = s("svg", { width: w, height: tall },
      shown.map((r) => [s("line", { class: "grid", x1: left, x2: w - right, y1: y(r.from), y2: y(r.from) }), s("text", { x: left - 10, y: y(r.from) + 4, class: "end" }, rankName(config, r.r))]),
      at.map((i, k) => s("text", { x: x(i), y: tall - 6, class: k === 0 ? "" : k === at.length - 1 ? "end" : "mid" }, day(list[i].at, narrow ? { month: "short" } : {}))),
      s("path", { class: "under", d: `${path}L${x(list.length - 1)} ${base}L${x(0)} ${base}Z` }), s("path", { class: "line", d: path }), line, dot, s("circle", { class: "now", cx: x(list.length - 1), cy: y(end.points), r: 4.5 }));
    const show = (on) => [line, dot].forEach((el) => el.toggleAttribute("hidden", !on));
    svg.addEventListener("pointermove", (e) => {
      const box = svg.getBoundingClientRect(), i = Math.max(0, Math.min(list.length - 1, Math.round(((e.clientX - box.left - left) / (w - left - right)) * (list.length - 1)))), p = list[i];
      line.setAttribute("x1", x(i)), line.setAttribute("x2", x(i)), dot.setAttribute("cx", x(i)), dot.setAttribute("cy", y(p.points)), show(true);
      showTip(lines(`${whole(p.points)} RP`, rankName(config, p.rank), p.gained === null ? "End of placements" : [p.won ? "Won" : "Lost", points(p.gained)], day(p.at)), box.left + x(i), box.top + y(p.points));
    });
    svg.addEventListener("pointerleave", () => (show(false), hideTip()));
    return svg;
  }, `Rank points from ${whole(list[0].points)} to ${whole(list.at(-1).points)} over ${list.length} matches`);
}

/** One figure from season to season. */
export function seasonsChart(list, kind, height = 220) {
  const known = list.filter((p) => p.value !== null), values = known.map((p) => p.value), room = Math.max((Math.max(...values) - Math.min(...values)) * 0.18, kind === "two" ? 0.1 : 2);
  const by = step(Math.max(...values) - Math.min(...values) + 2 * room, 3), lo = Math.max(Math.floor((Math.min(...values) - room) / by) * by, 0), hi = Math.ceil((Math.max(...values) + room) / by) * by;
  return fitted(height, (w, tall) => {
    const left = 46, right = 24, base = tall - 28, y = (v) => 10 + (base - 10) * (1 - (v - lo) / (hi - lo)), x = (i) => left + 16 + ((w - left - right - 16) * i) / Math.max(known.length - 1, 1);
    const grid = Array.from({ length: Math.round((hi - lo) / by) + 1 }, (_, i) => lo + i * by), skip = Math.ceil((known.length * 52) / (w - left));
    return s("svg", { width: w, height: tall },
      grid.map((v) => [s("line", { class: "grid", x1: left, x2: w - 8, y1: y(v), y2: y(v) }), s("text", { x: left - 10, y: y(v) + 4, class: "end" }, say(kind, v))]),
      s("path", { class: "line", d: known.map((p, i) => `${i ? "L" : "M"}${x(i)} ${y(p.value)}`).join("") }),
      known.map((p, i) => [(known.length - 1 - i) % skip === 0 && s("text", { x: x(i), y: tall - 8, class: "mid" }, p.code), s("circle", { class: "dot", cx: x(i), cy: y(p.value), r: 4.5 }),
        s("rect", { class: "catch", x: x(i) - 18, y: 0, width: 36, height: base, tip: () => lines(p.name, [p.label, say(kind, p.value)], ["Matches", whole(p.matches)]) })]));
  }, known.map((p) => `${p.code} ${say(kind, p.value)}`).join(", "));
}

/** The latest matches side by side: kills up, deaths down, won in green and lost in red. */
export function strip(list, says) {
  const most = Math.max(1, ...list.flatMap((m) => [m.kills, m.deaths]));
  return h("div", { class: "strip" }, h("div", { class: "side", "aria-hidden": "true" }, h("span", {}, "Kills"), h("span", {}, "Deaths")), h("div", { class: "cols" }, list.map((m) => h("a", { href: m.href, class: grade(m.grade), "aria-label": m.said, tip: () => says(m) },
    h("span", { class: "up" }, h("i", { style: { height: `${(100 * m.kills) / most}%` } })), h("span", { class: "dn" }, h("i", { style: { height: `${(100 * m.deaths) / most}%` } })), h("small", {}, m.points === null ? "–" : signed(m.points))))));
}

/** Every operator of a side by kills to deaths and rounds won, with the player's own average across. */
export function scatter(config, dots, mean, height = 400) {
  const xs = [...dots.map((d) => d.kd), mean.kd, 1], ys = [...dots.map((d) => d.won), mean.won, 50];
  const xl = Math.max(Math.min(...xs) - 0.12, 0), xh = Math.max(...xs) + 0.12, yl = Math.max(Math.min(...ys) - 6, 0), yh = Math.min(Math.max(...ys) + 6, 104), most = Math.max(...dots.map((d) => d.rounds));
  return fitted(height, (w, tall) => {
    const left = 46, right = 10, base = tall - 44, X = (v) => left + ((w - left - right) * (v - xl)) / (xh - xl), Y = (v) => 8 + (base - 8) * (1 - (v - yl) / (yh - yl));
    const xs2 = step(xh - xl, w < 520 ? 4 : 8), ys2 = step(yh - yl, 5), from = (lo, by) => Math.ceil(lo / by - 1e-9) * by, range = (lo, hi, by) => { const out = []; for (let v = from(lo, by); v <= hi + 1e-9; v += by) out.push(v); return out; };
    const svg = s("svg", { width: w, height: tall },
      s("rect", { class: "strong", x: X(1), y: 8, width: Math.max(w - right - X(1), 0), height: Math.max(Y(50) - 8, 0) }), s("rect", { class: "weak", x: left, y: Y(50), width: Math.max(X(1) - left, 0), height: Math.max(base - Y(50), 0) }),
      range(xl, xh, xs2).map((v) => [s("line", { class: "grid", x1: X(v), x2: X(v), y1: 8, y2: base }), s("text", { x: X(v), y: base + 18, class: "mid" }, +v.toFixed(2))]),
      range(yl, Math.min(yh, 100), ys2).map((v) => [s("line", { class: "grid", x1: left, x2: w - right, y1: Y(v), y2: Y(v) }), s("text", { x: left - 8, y: Y(v) + 4, class: "end" }, `${+v.toFixed(1)}%`)]),
      s("line", { class: "axis", x1: X(1), x2: X(1), y1: 8, y2: base }), s("line", { class: "axis", x1: left, x2: w - right, y1: Y(50), y2: Y(50) }),
      s("line", { class: "mean", x1: X(mean.kd), x2: X(mean.kd), y1: 8, y2: base }), s("line", { class: "mean", x1: left, x2: w - right, y1: Y(mean.won), y2: Y(mean.won) }),
      s("text", { x: w - right - 8, y: 24, class: "end corner good" }, "Strong"), s("text", { x: left + 8, y: base - 10, class: "corner bad" }, "Struggling"),
      s("text", { x: left + 8, y: 24, class: "corner" }, "Wins, few kills"), s("text", { x: w - right - 8, y: base - 10, class: "end corner" }, "Kills, few wins"),
      s("text", { x: left + (w - left - right) / 2, y: tall - 4, class: "mid" }, "K/D"));
    // The most played are drawn last, over the others.
    const marks = [...dots].sort((a, b) => a.rounds - b.rounds).map((d) => { const size = 24 + 14 * Math.sqrt(d.rounds / most); return h("span", { class: "mark", style: { left: `${X(d.kd) - size / 2}px`, top: `${Y(d.won) - size / 2}px` } }, operator(config, d.slug, Math.round(size), { tip: () => lines(d.name, ["Rounds", whole(d.rounds)], ["Rounds won", say("percent", d.won)], ["K/D", say("two", d.kd)]) })); });
    return [svg, ...marks];
  }, `Operators by K/D and rounds won. Best K/D: ${dots.reduce((a, b) => (b.kd > a.kd ? b : a)).name}`);
}

export const platformName = (slug) => PLATFORMS[slug] || slug;
export { day, n, isRanked };
