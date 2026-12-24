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

function documentResult(status, lines, ordered, view, w, h) {
  if (status === 'ocr') {
    if (!boxes.length) {
      boxes = lines.flatMap(l => l.words);
      if (arabic.test(ordered) || lines.some(l => l.line.trim() && !l.words.length))
        return finish(status, ordered.split('\n').map(literal).join('\n'));
    } else {
      const positions = placed(lines, view, w, h);
      if (!positions) throw new PageError(24);
      boxes.push(...positions.rows.flat().filter(b => !b.native).map(b => ({...b, y:h-b.y-b.h})));
    }
  }
  if (!boxes.length) return finish(status, nativeText.split(/\r?\n/).map(literal).join('\n'));
  // When native glyphs run vertically after page rotation, PDFium's logical
  // string retains their original order.
  if (status !== 'ocr' && nativeText && (arabic.test(nativeText) ||
      boxes.some(b => b.word.length > 3 && b.h > 2*b.w))) {
    return finish(status, nativeText.split(/\r?\n/).map(literal).join('\n'));
  }
  const linesOut = [];
  for (const box of boxes.sort((a,b) => a.y+a.h/2-b.y-b.h/2)) {
    const mid = box.y + box.h/2;
    const prev = linesOut.at(-1);
    if (!prev || Math.abs(mid-prev.mid) > 0.48*Math.max(prev.h,box.h))
      linesOut.push({mid,h:box.h,words:[box]});
    else prev.words.push(box);
  }
  const rows = linesOut.map(({words,h}) => {
    const rtl = words.some(b => arabic.test(b.word));
    if (!rtl) words.sort((a,b) => a.x-b.x);
    const cells = [];
    let right;
    for (const b of words) {
      if (!cells.length || (!rtl && b.x-right > Math.max(1.35*h, 1.5*b.h)))
        cells.push({x:b.x, text:[]});
      cells.at(-1).text.push(b.word);
      right=b.x+b.w;
    }
    return {h,cells,values:cells.map(c => literal(c.text.join(' ')))};
  });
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
