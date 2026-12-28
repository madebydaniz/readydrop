// Same page, viewport and native mask as Searchable. Never merge by string equality.
let graphics = false, skipped = false, rules = 0, boxes = [], nativeText = '';

function prepareDocument(p, native, text, w, h) {
  let raster = false;
  for (const obj of p.objects()) {
    if (obj.type === "image" || obj.type === "form") raster = true;
    if (obj.type === 'path') rules++;
    if (obj.type !== 'text') graphics = true;
  }
  if (force === '1') return true;
  nativeText = text;
  boxes = geometry(p, w, h, native).boxes || [];
  const needs = native.repair || invalidUnicode.test(text) || raster || !text.trim();
  if (output === 'markdown-off') {
    skipped = needs;
    if (native.repair || invalidUnicode.test(text)) nativeText = '';
    return false;
  }
  return needs;
}

function literal(s) {
  return s.replace(/[\\*_~<>#!\[\]|\x60]/gu, '\\$&')
    .replace(/^(\s*\d*)([-+.)])(?= )/u, '$1\\$2');
}

// Markdown can replace a partial native token. Searchable cannot erase
// existing glyphs, so keep its overlay policy separate.
function mergeWords(recognized, native) {
  const replaced = new Set(), extra = [];
  // Index native words by horizontal bands to bound work on dense pages.
  const bands = new Map();
  function eachBand(b, visit) {
    for (let i = b.y >> 6; i <= (b.y+b.h) >> 6; i++) visit(i);
  }
  for (const b of native) eachBand(b, i => {
    if (!bands.has(i)) bands.set(i, []);
    bands.get(i).push(b);
  });
  let budget = 8_000_000;
  for (const word of recognized) {
    const nearby = new Set();
    eachBand(word, i => {
      for (const b of bands.get(i) || []) {
        if (--budget < 0) throw new PageError(21);
        nearby.add(b);
      }
    });
    const matches = [...nearby].filter(b => {
      const dx = Math.min(b.x+b.w, word.x+word.w) - Math.max(b.x, word.x);
      const dy = Math.min(b.y+b.h, word.y+word.h) - Math.max(b.y, word.y);
      return dx > 0.25*Math.min(word.w,b.w) && dy > 0.4*Math.min(word.h,b.h);
    });
    if (!matches.length) {
      extra.push(word);
      continue;
    }
    const text = matches.map(b => b.word).join('').normalize();
    const read = word.word.normalize();
    if (text.includes(read)) continue;
    if (!read.includes(text) || matches.some(b => replaced.has(b))) throw new PageError(25);
    for (const b of matches) replaced.add(b);
    extra.push(word);
  }
  return native.filter(b => !replaced.has(b)).concat(extra);
}

function documentResult(status, lines, ordered, view, w, h) {
  function plainResult(text) {
    const rows = text.split(/\r?\n/);
    if (editable) return writePage(status, logicalLines(rows));
    return finish(status, rows.map(literal).join('\n'));
  }
  if (status === 'ocr') {
    if (!boxes.length) {
      boxes = lines.flatMap(l => l.words);
      if (arabic.test(ordered) || lines.some(l => l.line.trim() && !l.words.length))
        return plainResult(ordered);
    } else {
      const positions = placed(lines, view, w, h);
      if (!positions) throw new PageError(24);
      boxes = mergeWords(positions.rows.flat().map(b => ({...b, y:h-b.y-b.h})), view.boxes);
    }
  }
  if (!boxes.length) return plainResult(nativeText);
  // When native glyphs run vertically after page rotation, PDFium's logical
  // string retains their original order.
  if (status !== 'ocr' && nativeText && (arabic.test(nativeText) ||
      boxes.some(b => b.word.length > 3 && b.h > 2*b.w))) {
    return plainResult(nativeText);
  }
  const linesOut = [];
  for (const box of boxes.sort((a,b) => a.y+a.h/2-b.y-b.h/2)) {
    const mid = box.y + box.h/2;
    const prev = linesOut.at(-1);
    if (!prev || Math.abs(mid-prev.mid) > 0.48*Math.max(prev.h,box.h))
      linesOut.push({mid,h:box.h,words:[box]});
    else prev.words.push(box);
  }
  const rows = linesOut.map(({words,h,mid}) => {
    const rtl = words.some(b => arabic.test(b.word));
    if (!rtl) words.sort((a,b) => a.x-b.x);
    const cells = [];
    let right;
    for (const b of words) {
      if (!cells.length || (!rtl && b.x-right > Math.max(1.35*h, 1.5*b.h)))
        cells.push({x:b.x, runs:[]});
      cells.at(-1).runs.push(b);
      right=b.x+b.w;
    }
    if (editable) return {mid,h,cells};
    return {h,cells,values:cells.map(c => literal(c.runs.map(b => b.word).join(' ')))};
  });
  if (editable) return writePage(status, rows);
  const result = [];
  for (let i=0; i<rows.length;) {
    const first = rows[i], cols = first.cells.length;
    let j=i+1;
    while (cols>1 && j<rows.length && rows[j].cells.length === cols &&
           rows[j].cells.every((c,k) => Math.abs(c.x-first.cells[k].x)<first.h)) j++;
    if (cols>1 && j-i>=2 && rules>=3) {
      result.push('', '|'+'   |'.repeat(cols), '|'+' --- |'.repeat(cols));
      for (let r=i; r<j; r++) result.push('| '+rows[r].values.join(' | ')+' |');
      result.push('');
    } else {
      for (let c=0;c<cols;c++) {
        if (c) result.push('');
        for (let r=i;r<j;r++) result.push(rows[r].values[c]);
      }
    }
    i=j;
  }
  return finish(status, result.join('\n'));
}
