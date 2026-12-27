// Trust only complete, mapped text on a text page. Fall back to OCR of
// the rendered pixels when a scan, form, or unplaced glyph is present.
function rasterWords(p, pixels, width, height) {
  const native = nativeWords(p);
  if (!native.words.length || native.repair) return;
  for (const obj of p.objects()) {
    if (obj.type === 'image' || obj.type === 'form') return;
  }
  const text = p.getText();
  if (!/[\p{Letter}\p{Number}]/u.test(text) || invalidUnicode.test(text)
      || text.replace(/\s/gu, '') !== native.words.map(w => w.str).join('')) return;
  const {boxes} = geometry(p, width, height, native);
  if (boxes.length !== native.words.length) return;
  const rows = [];
  let budget = width * height * 8;
  for (const [i, box] of boxes.entries()) {
    const {x, y, w, h} = box;
    budget -= w * h;
    if (budget < 0) return;
    let ink = false;
    for (let j = y; !ink && j < y + h; j++) {
      for (let k = x; k < x + w; k++) {
        const a = 4 * (j * width + k);
        if (Math.min(pixels[a], pixels[a+1], pixels[a+2]) < 245) { ink = true; break; }
      }
    }
    if (!ink) return;
    if (!i || native.words[i-1].row !== native.words[i].row) rows.push([]);
    rows.at(-1).push({...box, y: height - y - h, native: true});
  }
  if (arabic.test(text)) logicalRows(p, native, rows);
  return {matrix: [width, 0, 0, height, 0, 0], rows};
}

async function rasterPage(p) {
  const {originalWidth: pw, originalHeight: ph} = p.getOriginalSize();
  const w = Math.round(pw * 180 / 72), h = Math.round(ph * 180 / 72);
  if (!(w > 0 && h > 0 && w * h <= cap && Math.max(w, h) <= 8192)) throw new PageError(21);
  const bitmap = await p.render({width: w, height: h, scale: 1, render: 'bitmap',
    colorSpace: 'RGBA', transparent: false, renderFormFields: false});
  if (bitmap.width !== w || bitmap.height !== h || bitmap.data.length !== w * h * 4)
    throw new PageError(23);
  let placement;
  if (output === 'redact-native') {
    try { placement = rasterWords(p, bitmap.data, w, h); }
    catch (e) { if (e instanceof PageError && e.code === 21) throw e; }
  }
  const header = Buffer.from(JSON.stringify({points: [pw, ph], size: [w, h], placement}));
  if (header.length > 4 * 1024 * 1024) throw new PageError(21);
  const length = Buffer.alloc(4);
  length.writeUInt32LE(header.length);
  for (const part of [length, header, bitmap.data]) fs.writeFileSync(1, part);
}
