// padloom.app: the website's files come from site/, and anything under /api/ is answered here.
// The stats.cc key is a secret kept in Cloudflare (STATS_CC_KEY); it is never sent to anyone.
export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (!url.pathname.startsWith("/api/")) return env.ASSETS.fetch(request);
    const json = (body, status = 200) =>
      new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store" } });
    // Says only whether the key has been set, never what it is.
    if (url.pathname === "/api/health") return json({ ok: true, key: Boolean(env.STATS_CC_KEY) });
    return json({ error: "not_found" }, 404);
  },
};
