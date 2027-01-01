// Writes crates/core/src/emoji/list.txt and names/*.txt from the data of Unicode.
//
//     node tools/emoji/build.mjs <folder for the downloads>
//
// What is in the folder already is not downloaded again. The licence of the data is in packaging/licences-head.txt.
import fs from 'node:fs';
import path from 'node:path';

const LANGS = { cs: 'cs', de: 'de', en: 'en', es: 'es', fr: 'fr', hu: 'hu', it: 'it', ja: 'ja', ko: 'ko', pl: 'pl', pt: 'pt', ru: 'ru', tr: 'tr', vi: 'vi', 'zh-cn': 'zh', 'zh-tw': 'zh-Hant' };
const CLDR = 'https://raw.githubusercontent.com/unicode-org/cldr-json/main/cldr-json';
const dir = process.argv[2];
const out = path.join(import.meta.dirname, '../../crates/core/src/emoji');

async function get(name, url) {
    const file = path.join(dir, name);
    if (!fs.existsSync(file)) {
        const r = await fetch(url);
        if (!r.ok) throw new Error(`${url}: ${r.status}`);
        fs.writeFileSync(file, await r.text());
    }
    return fs.readFileSync(file, 'utf8');
}

const plain = s => s.replaceAll('\ufe0f', '');
const GROUPS = { 'Smileys & Emotion': 'smileys', 'People & Body': 'people', 'Animals & Nature': 'animals', 'Food & Drink': 'food', 'Travel & Places': 'travel', Activities: 'activities', Objects: 'objects', Symbols: 'symbols', Flags: 'flags' };

// Every emoji once, in the order of Unicode, with its form in the lightest skin if it has one.
const list = [];
const light = new Map();
let group = null;
const known = new Set();
for (const line of (await get('emoji-test.txt', 'https://unicode.org/Public/emoji/latest/emoji-test.txt')).split('\n')) {
    if (line.startsWith('# group:')) group = GROUPS[line.slice(8).trim()];
    const m = line.match(/^([0-9A-F ]+?)\s*; (\S+)\s*# \S+ E(\S+) (.*)/);
    if (!m) continue;
    const s = String.fromCodePoint(...m[1].split(' ').map(x => parseInt(x, 16)));
    known.add(plain(s));
    if (m[2] !== 'fully-qualified' || !group) continue;
    const tones = s.match(/[\u{1F3FB}-\u{1F3FF}]/gu);
    if (!tones) list.push({ group, s, version: +m[3] });
    else if (tones.every(t => t === '\u{1F3FB}')) light.set(plain(s.replace(/[\u{1F3FB}-\u{1F3FF}]/gu, '')), s);
}

const notes = {};
for (const [code, tag] of Object.entries(LANGS)) {
    const a = JSON.parse(await get(`a-${tag}.json`, `${CLDR}/cldr-annotations-full/annotations/${tag}/annotations.json`)).annotations.annotations;
    const d = JSON.parse(await get(`d-${tag}.json`, `${CLDR}/cldr-annotations-derived-full/annotationsDerived/${tag}/annotations.json`)).annotationsDerived.annotations;
    notes[code] = { ...d, ...a };
}

// The signs with a name that are neither emojis nor on every keyboard, in the order of their numbers.
const signs = { punctuation: [], currency: [], math: [], arrows: [], shapes: [] };
for (const k of Object.keys(notes.en).sort((a, b) => a.codePointAt(0) - b.codePointAt(0))) {
    const c = k.codePointAt(0);
    if ([...k].length !== 1 || c < 0x80 || known.has(k) || /[\u0600-\u06ff\ufdfc\p{L}]/u.test(k)) continue;
    const arrow = c >= 0x2190 && c <= 0x21ff;
    const where = arrow ? 'arrows' : /\p{Sc}/u.test(k) ? 'currency' : /[\p{P}\p{Sk}]/u.test(k) && c !== 0x2043 ? 'punctuation' : /[\p{Sm}\p{N}°]/u.test(k) && !(c >= 0x25a0 && c <= 0x25ff) ? 'math' : 'shapes';
    signs[where].push(k);
}
for (const [group, all] of Object.entries(signs)) for (const s of all) list.push({ group, s, version: 0 });
for (const s of '\u{1F3FB}\u{1F3FC}\u{1F3FD}\u{1F3FE}\u{1F3FF}') list.push({ group: 'tones', s, version: 0 });

let text = '', last = '';
for (const e of list) {
    if (e.group !== last) text += `@${(last = e.group)}\n`;
    // Newer ones may be missing in the font of Windows, so their version is told as well.
    const more = [light.get(plain(e.s)) ?? '', e.version >= 15 ? String(e.version) : ''];
    text += [e.s, ...more].join('\t').trimEnd() + '\n';
}
fs.writeFileSync(path.join(out, 'list.txt'), text);

fs.mkdirSync(path.join(out, 'names'), { recursive: true });
const missing = {};
for (const code of Object.keys(LANGS)) {
    const lines = list.map(({ s }) => {
        const n = notes[code][s] ?? notes[code][plain(s)];
        if (!n?.tts) { (missing[code] ??= []).push(s); return ''; }
        const name = n.tts[0].replaceAll('|', ' ');
        // What the name says already need not be said again.
        const words = (n.default ?? []).filter(w => !w.includes('|') && !name.toLowerCase().includes(w.toLowerCase()));
        return [name, ...words].join('|');
    });
    fs.writeFileSync(path.join(out, 'names', `${code}.txt`), lines.join('\n') + '\n');
}
console.log(list.length, 'entries;', Object.entries(missing).map(([k, v]) => `${k}: ${v.join(' ')}`).join('\n'));
