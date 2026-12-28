// Word geometry is advisory. Only use it when the TSV agrees with the text.
const plain = s => s.replace(/[\u200e\u200f]/gu, '');
const arabic = /(?=\p{L})\p{Script=Arabic}/u;

function layout(api, text) {
  const lines = [];
  for (const row of api.GetTSVText(0).split('\n')) {
    const cols = row.split('\t');
    if (cols[0] === '4') lines.push([]);
    if (cols[0] !== '5' || !lines.length) continue;
    const [x, y, w, h, confidence] = cols.slice(6, 11).map(Number);
    lines.at(-1).push({x, y, w, h, confidence, word: plain(cols[11] || '').trim()});
  }
  let i = 0;
  return text.split('\n').map(line => {
    const words = line.trim() ? lines[i++] : [];
    const tokens = line.match(/\S+/gu) || [];
    const aligned = words?.length === tokens.length
      && words.every((box, j) => box.word === plain(tokens[j]));
    return {line, words: aligned ? words : []};
  });
}

// Estimate how much printed ink the recognizer accounted for, counting overlaps once.
function coverage(lines, data, width) {
  const mask = new Uint8Array(data.length);
  let budget = mask.length * 4;
  for (const {words} of lines) {
    for (const {x, y, w, h} of words) {
      budget -= w * h;
      if (budget < 0) return 0;
      for (let j = y; j < y + h; j++) mask.fill(1, j * width + x, j * width + x + w);
    }
  }
  let ink = 0, covered = 0;
  for (let i = 0; i < data.length; i++) {
    if (data[i] < 192) {
      ink++;
      covered += mask[i];
    }
  }
  return ink ? Math.round(100 * covered / ink) : 0;
}

// A contiguous Latin/number run embedded in RTL text reads left to right.
// Leave ambiguous geometry, punctuation and the surrounding line alone.
function readingOrder({line, words}) {
  if (!arabic.test(line)) return line;
  const tokens = line.match(/\S+/gu) || [];
  for (let i = 0; i < words.length;) {
    const start = i;
    while (i < words.length && /^([a-z]+|[0-9]+)$/i.test(words[i].word)) i++;
    const run = words.slice(start, i);
    if (run.some(b => /[a-z]/i.test(b.word)) && run.some(b => /[0-9]/.test(b.word))
        && run.every((b, j) => !j || b.x + b.w <= run[j - 1].x)) {
      for (let j = start; j < i; j++) {
        words[j] = run[i - j - 1];
        tokens[j] = words[j].word;
      }
    }
    i++;
  }
  let index = 0;
  return line.replace(/\S+/gu, () => tokens[index++]);
}

function uncertainLatin(box) {
  return box.confidence < 65 && /^[a-z]+$/i.test(box.word);
}

function ambiguous({line, words}) {
  return arabic.test(line) && words.some(uncertainLatin);
}

// Accept only an intact, independently recognized line at the same coordinates.
function strongerLine(first, other) {
  return ambiguous(first) ? matchedLine(first, other, (b, alt) => uncertainLatin(b)
    && /^[\p{Script=Arabic}\u200c]+$/u.test(alt.word) && !/\p{N}/u.test(alt.word)
    && alt.confidence >= 70 && alt.confidence >= b.confidence + 10) : first;
}

function matchedLine(first, other, improves) {
  if (!other || first.words.length !== other.words.length) return first;
  let changed = false;
  for (const [i, b] of first.words.entries()) {
    const alt = other.words[i];
    if (b.x !== alt.x || b.y !== alt.y || b.w !== alt.w || b.h !== alt.h) return first;
    if (b.word === alt.word) continue;
    if (!improves(b, alt)) return first;
    changed = true;
  }
  return changed ? other : first;
}
