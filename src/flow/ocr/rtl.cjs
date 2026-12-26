// PDFium may emit logical or visual order, even within the same line.
// Order Arabic clusters by their original baselines, never by screen rotation.
// Keep each token paired with its device rectangle throughout reordering.
const arabicToken = /^[\p{Script=Arabic}\p{M}\p{Po}\u200c\u200d]+$/u;

// Some producers continue the rightmost group into a visual Arabic label.
// Others paint the digits in pieces, then a separate, logical RTL label.
function numericRuns(token, label) {
  const {word} = token.box, {clusters} = token;
  if (!label?.rtl || !/^[۰-۹٠-٩]+(?:-[۰-۹٠-٩]+)+$/u.test(word)) return word;
  const last = clusters.at(-1);
  const joined = label.visual && last.obj === label.firstObject;
  const separate = label.generated && label.index === token.index + 1
      && label.left > token.right && label.firstObject && last.obj !== label.firstObject
      && label.logical && label.clusters.every(c => c.y === last.y);
  if (!joined && !separate) return word;
  for (const [i, c] of clusters.entries()) {
    const prev = clusters[i-1];
    if (!c.obj || (prev && (c.x <= prev.x || c.y !== prev.y))) return word;
    // A standalone separator delimits runs. A font/object change within
    // a group does not. Keep intact identifiers in a single object as-is.
    if (c.str === '-' && (prev.obj === c.obj || clusters[i+1].obj === c.obj)) return word;
    if (joined && prev && prev.str !== '-' && c.str !== '-' && prev.obj !== c.obj) return word;
  }
  return word.split('-').reverse().join('-');
}

// PDFium can emit a pair of RTL bases in logical order followed by the
// raised vowel of the right-hand base. Require its whole ink above that
// base and its centre outside the intervening letter before reattaching.
function raisedMarkBase(m, text, i, ptr, clusters) {
  const right = clusters.at(-2), left = clusters.at(-1);
  if (!right || !arabic.test(right.str) || !arabic.test(left.str)
      || right.y !== left.y || right.x <= left.x || !right.obj || !left.obj) return;
  const obj = m._FPDFText_GetTextObject(text, i);
  if (!obj || obj === left.obj || obj === right.obj
      || !m._FPDFText_GetCharBox(text, i, ptr, ptr+8, ptr+16, ptr+24)) return;
  const [l, r, , bottom] = m.HEAPF64.subarray(ptr / 8, ptr / 8 + 4);
  if (!(r > l && l >= right.l && r <= right.r && (l+r)/2 > left.r)) return;
  if (m._FPDFText_GetCharBox(text, right.i, ptr, ptr+8, ptr+16, ptr+24)
      && bottom > m.HEAPF64[ptr / 8 + 2]) return right;
}

function positionedWord(m, text, span, box, index, ptr) {
  let left = Infinity, right = -Infinity;
  const clusters = [];
  let marks = '';
  for (let i = span.start; i < span.end; i++) {
    const ch = String.fromCodePoint(m._FPDFText_GetUnicode(text, i));
    // A visual stream can put a vowel sign before its base at the same origin.
    if (/\p{M}/u.test(ch) && i + 1 < span.end
        && m._FPDFText_GetCharOrigin(text, i, ptr, ptr + 8)) {
      const origin = m.HEAPF64[ptr / 8];
      if (m._FPDFText_GetCharOrigin(text, i + 1, ptr, ptr + 8)
          && m.HEAPF64[ptr / 8] === origin
          && arabic.test(String.fromCodePoint(m._FPDFText_GetUnicode(text, i + 1)))) {
        marks += ch;
        continue;
      }
    }
    if (/[\p{M}\u200c\u200d]/u.test(ch) && clusters.length) {
      const base = /\p{M}/u.test(ch) ? raisedMarkBase(m, text, i, ptr, clusters) : null;
      (base || clusters.at(-1)).str += ch;
      continue;
    }
    if (!m._FPDFText_GetLooseCharBox(text, i, ptr)) return;
    const [l, , r] = m.HEAPF32.subarray(ptr / 4, ptr / 4 + 4);
    if (!m._FPDFText_GetCharOrigin(text, i, ptr, ptr + 8)
        || Math.abs(m._FPDFText_GetCharAngle(text, i)) > 0.001) return;
    const x = m.HEAPF64[ptr / 8], y = m.HEAPF64[ptr / 8 + 1];
    if (![x, y, l, r].every(Number.isFinite) || r <= l) return;
    left = Math.min(left, l, x);
    right = Math.max(right, r);
    clusters.push({i, x, y, l, r, str: ch + marks, obj: m._FPDFText_GetTextObject(text, i)});
    marks = '';
  }
  if (!clusters.length) return;
  const rtl = arabic.test(span.str) || /^\p{Po}+$/u.test(span.str);
  const firstObject = clusters[0].obj;
  const visual = rtl && arabic.test(span.str) && clusters[0].x < clusters.at(-1).x;
  const generated = span.start > 0 && m._FPDFText_GetUnicode(text, span.start-1) === 32
      && !m._FPDFText_GetTextObject(text, span.start-1);
  const logical = generated && clusters.length > 1 && clusters.every((c, i) =>
    arabic.test(c.str) && (!i || c.x < clusters[i-1].x));
  let word = span.str;
  if (rtl && arabicToken.test(word) && !/\p{N}/u.test(word)) {
    // A lam-alef can expand to two scalars at one glyph origin. Do not
    // change separate glyphs that merely have overlapping ink boxes.
    clusters.sort((a, b) => b.x - a.x);
    for (let i = 1; i < clusters.length; i++) {
      const a = clusters[i-1], b = clusters[i];
      if (a.x === b.x && a.y === b.y && a.obj && a.obj === b.obj
          && /^[اأإآ]/u.test(a.str) && b.str.startsWith('ل')) {
        clusters[i-1] = b;
        clusters[i] = a;
      }
    }
    word = clusters.map(c => c.str).join('');
  }
  return {left, right, rtl, firstObject, visual, logical, generated, clusters, index, box: {...box, word}};
}

function orderLine(items) {
  if (items.some(t => !t)) return;
  items.sort((a, b) => b.right - a.right);
  const rtl = items.find(t => /\p{L}/u.test(t.box.word))?.rtl;
  if (!rtl) items.sort((a, b) => a.left - b.left);
  const result = [];
  for (let i = 0; i < items.length;) {
    const t = items[i++];
    if (!t.rtl) {
      if (rtl) t.box.word = numericRuns(t, items[i-2]);
      const run = [t];
      while (i < items.length && !items[i].rtl) run.push(items[i++]);
      run.sort((a,b) => a.left - b.left);
      for (const part of run) result.push(part.box);
      continue;
    }
    const group = [t];
    while (i < items.length && items[i].rtl) group.push(items[i++]);
    group.sort((a,b) => b.right - a.right);
    let last;
    for (const part of group) {
      const b = part.box;
      // Some producers interleave a word's touching fragments with another
      // word in the stream. Never remove an ordinary intervening space.
      const gap = last && (last.index > part.index ? last : part);
      if (last && (Math.abs(last.index - part.index) > 1 || gap.generated)
          && part.right >= last.left - (gap.generated ? 0.1 : 0)
          && part.right < last.right && part.left < last.left) {
        const a = result.at(-1);
        a.word += b.word;
        if (a.native) {
          const x = Math.min(a.x, b.x), y = Math.min(a.y, b.y);
          a.w = Math.max(a.x+a.w, b.x+b.w)-x;
          a.h = Math.max(a.y+a.h, b.y+b.h)-y;
          a.x = x; a.y = y;
        }
      } else result.push(b);
      last = part;
    }
  }
  return result;
}

function logicalRows(page, native, rows) {
  const m = page.module, ptr = m._malloc(32);
  if (!ptr) throw new PageError(21);
  try {
    let at = 0;
    for (let i = 0; i < rows.length; i++) {
      const row = rows[i];
      if (row.some(b => arabic.test(b.word))) {
        const items = row.map((b,j) => positionedWord(m, native.text, native.words[at+j], b, j, ptr));
        rows[i] = orderLine(items) || row;
      }
      at += row.length;
    }
  } finally { m._free(ptr); }
}

function logicalText(page, native, text) {
  const lines = text.split(/(\r\n?|\n)/u);
  const rows = lines.map(line => (line.match(/\S+/gu) || []).map(word => ({word})));
  let index = 0;
  if (native.repair || rows.some(row => row.some(b => b.word !== native.words[index++]?.str))
      || index !== native.words.length) return text;
  logicalRows(page, native, rows);
  return lines.map((line,i) => arabic.test(line) ? rows[i].map(b => b.word).join(' ') : line).join('');
}
