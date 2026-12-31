const fields = new Set(['key','version','taskbar','widgets','dialogs','cpu','ram','crash','win11'])
const bounded = n => Number.isInteger(n) && n >= 0 && n <= 1000000
const reply = status => new Response(null, {status})
export function valid(x) {
  if (!x || typeof x.key !== 'string' || !/^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/.test(x.key)) return false
  if (x.erase === true) return Object.keys(x).length === 2
  return Object.keys(x).every(k => fields.has(k)) &&
    typeof x.version === 'string' && /^\d{1,5}\.\d{1,5}\.\d{1,5}$/.test(x.version) &&
    ['taskbar','widgets','dialogs'].every(k => typeof x[k] === 'boolean') &&
    (!('crash' in x) || typeof x.crash === 'boolean') &&
    (!('ram' in x || 'cpu' in x || 'win11' in x) || (typeof x.win11 === 'boolean' && bounded(x.cpu) && bounded(x.ram)))
}
export default {
  async fetch(req, {DB}) {
    if (new URL(req.url).pathname !== '/v1' || req.method !== 'POST') return reply(404)
    if (req.headers.get('content-type') !== 'application/json' ||
        !/^[1-9]\d{0,2}$/.test(req.headers.get('content-length') ?? '')) return reply(400)
    const x = await req.json().catch(() => null)
    if (!valid(x)) return reply(400)
    const hash = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(x.key))
    const id = Array.from(new Uint8Array(hash), b => b.toString(16).padStart(2,'0')).join('')
    try {
      if (x.erase) await DB.prepare('DELETE FROM reports WHERE id=?').bind(id).run()
      else await DB.prepare("INSERT OR IGNORE INTO reports VALUES(date('now'),?,?,?,?,?,?,?,?,?)")
        .bind(id,x.version,+x.taskbar,+x.widgets,+x.dialogs,x.cpu ?? null,x.ram ?? null,
              x.crash === undefined ? null : +x.crash,x.win11 === undefined ? null : +x.win11).run()
      return reply(204)
    } catch { return reply(503) }
  },
  async scheduled(_, {DB}) {
    await DB.prepare("DELETE FROM reports WHERE day <= date('now','-90 days')").run()
  }
}
