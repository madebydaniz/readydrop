// A fresh, offline process for one page. Input and output are private file descriptors.
const fs = require('node:fs');
const [langs, force, page, total, width, height] = process.argv.slice(1);
const cap = 12_000_000;

function finish(status, text = '', quality) {
  text = text.replace(/\r\n?/g, '\n').trim();
  if (Buffer.byteLength(text) > 512 * 1024) process.exit(21);
  fs.writeFileSync(1, JSON.stringify({ status, text, quality }));
}

async function recognize(data, w, h) {
  if (!data.some(x => x < 245)) return finish('blank');
  const core = await require('./tesseract-core-simd-lstm.cjs')();
  for (const code of langs.split('+')) {
    const file = code + '.traineddata';
    core.FS.writeFile('/' + file, fs.readFileSync(file));
  }
  const api = new core.TessBaseAPI();
  if (api.Init('/', langs, 1) !== 0) process.exit(22);
  const buffer = core._malloc(data.length);
  if (!buffer) process.exit(21);
  core.HEAPU8.set(data, buffer);
  function read() {
    api.SetImage(buffer, w, h, 1, w);
    api.SetSourceResolution(300);
    if (api.Recognize(null) !== 0) process.exit(23);
    const text = api.GetUTF8Text().trim();
    if (Buffer.byteLength(text) > 512 * 1024) process.exit(21);
    return text;
  }
  const text = read();
  if (!text || !langs.split('+').includes('fas') || !+width || data.length > 2_000_000) {
    return finish(text ? 'ocr' : 'empty', text);
  }
  let lines = layout(api, text);
  const quality = {confidence: api.MeanTextConf(), coverage: coverage(lines, data, w)};
  if (langs !== 'fas' && lines.some(ambiguous)) {
    api.End();
    if (api.Init('/', 'fas', 1) === 0) {
      const other = layout(api, read());
      lines = lines.map((line, i) => strongerLine(line, other[i]));
    }
  }
  finish('ocr', lines.map(readingOrder).join('\n'), quality);
}

function usable(p, text) {
  if (!/[\p{Letter}\p{Number}]/u.test(text)
      || /[\u0000-\u0008\uFFFD\uE000-\uF8FF]/u.test(text)) return false;
  // A page image with a searchable title or a page number still needs OCR.
  if (text.match(/[\p{Letter}\p{Number}]/gu).length >= 140 && text.trim().split(/\r?\n/).length >= 3) return true;
  for (const obj of p.objects()) {
    if (obj.type === 'image' || obj.type === 'form') return false;
  }
  return true;
}

async function run() {
  const data = fs.readFileSync(0);
  if (+width) return recognize(data, +width, +height);
  const lib = await require('./pdfium.cjs').PDFiumLibrary.init();
  const doc = await lib.loadDocument(data);
  if (doc.getPageCount() !== +total) process.exit(23);
  const p = doc.getPage(+page);
  try {
    if (p.getObjectCount() > 20000) process.exit(21);
    if (force !== '1') {
      let text;
      try { text = p.getText(); } catch { text = ''; }
      if (usable(p, text)) return finish('native', text);
    }
    const { originalWidth: w, originalHeight: h } = p.getOriginalSize();
    const scale = Math.min(300 / 72, 6000 / Math.max(w, h), Math.sqrt(cap / (w * h)));
    if (!(w > 0 && h > 0 && scale > 0 && w * scale >= 1 && h * scale >= 1))
      process.exit(21);
    const bitmap = await p.render({ scale, colorSpace: 'Gray', render: 'bitmap', transparent: false });
    if (bitmap.width * bitmap.height !== bitmap.data.length) process.exit(23);
    await recognize(bitmap.data, bitmap.width, bitmap.height);
  } finally {
    p.close();
    doc.destroy();
    lib.destroy();
  }
}
run().catch(() => process.exit(23));
