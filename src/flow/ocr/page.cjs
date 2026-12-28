// A fresh, offline process for one page. Input and output are private file descriptors.
const fs = require('node:fs');
const [langs, force, page, total, width, height, output, models] = process.argv.slice(1);
const editable = output === 'docx';
const documentMode = editable || output.startsWith('markdown');
const cap = 12_000_000;

class PageError extends Error {
  constructor(code) {
    super();
    this.code = code;
  }
}

function finish(status, text = '', quality, placement) {
  text = text.replace(/\r\n?/g, '\n').trim();
  if (Buffer.byteLength(text) > 512 * 1024) throw new PageError(21);
  fs.writeFileSync(1, JSON.stringify({ status, text, quality, placement, graphics, skipped }));
}

async function recognize(data, w, h, view) {
  if (!data.some(x => x < 245)) {
    if (view?.damaged?.length) throw new PageError(24);
    return documentMode ? documentResult('blank') : finish('blank');
  }
  const core = await require('./tesseract-core-simd-lstm.cjs')();
  for (const code of langs.split('+')) {
    const file = code + '.traineddata';
    core.FS.writeFile('/' + file, fs.readFileSync(require('node:path').join(models,file)));
  }
  const api = new core.TessBaseAPI();
  if (api.Init('/', langs, 1) !== 0) throw new PageError(22);
  const buffer = core._malloc(data.length);
  if (!buffer) throw new PageError(21);
  core.HEAPU8.set(data, buffer);
  function read() {
    api.SetImage(buffer, w, h, 1, w);
    api.SetSourceResolution(300);
    if (api.Recognize(null) !== 0) throw new PageError(23);
    const text = api.GetUTF8Text().trim();
    if (Buffer.byteLength(text) > 512 * 1024) throw new PageError(21);
    return text;
  }
  const regions = output === 'regions';
  const auto = regions && langs.split('+').includes('fas');
  if (auto) api.SetPageSegMode(3);
  let text = read();
  if (auto && !text) {
    api.SetPageSegMode(6);
    text = read();
  }
  if (!text) return documentMode ? documentResult('empty') : finish('empty');
  const compare = langs.split('+').includes('fas') && +width && data.length <= 2_000_000;
  // Image layers use the dimensions of the winning OCR pass, including retries.
  if (+width && (regions || output === 'layer')) view = {matrix: [w, 0, 0, h, 0, 0]};
  if (+width && !compare && !regions && output !== 'layer') return finish('ocr', text);
  let lines = layout(api, text);
  const quality = compare ? {confidence: api.MeanTextConf(), coverage: coverage(lines, data, w)} : undefined;
  if (editable) lines = wordAlternatives(lines, api, core, data, w, read);
  if (compare && langs !== 'fas' && lines.some(ambiguous)) {
    api.End();
    if (api.Init('/', 'fas', 1) === 0) {
      const other = layout(api, read());
      lines = lines.map((line, i) => strongerLine(line, other[i]));
    }
  }
  const ordered = lines.map(editable ? wordReadingOrder : readingOrder).join('\n');
  if (documentMode) return documentResult('ocr', lines, ordered, view, w, h);
  finish('ocr', ordered, quality, view ? placed(lines, view, w, h) : undefined);
}

function usable(p, text) {
  if (!/[\p{Letter}\p{Number}]/u.test(text)
      || invalidUnicode.test(text)) return false;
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
  if (doc.getPageCount() !== +total) throw new PageError(23);
  const p = doc.getPage(+page);
  try {
    if (p.getObjectCount() > 20000) throw new PageError(21);
    if (output.startsWith('redact-')) return await rasterPage(p);
    const native = (output === 'layer' || documentMode) && nativeWords(p);
    let text = '';
    if (force !== '1') {
      try { text = p.getText(); } catch { text = ''; }
      if (!documentMode && !native.repair && usable(p, text)) {
        if (arabic.test(text)) text = logicalText(p, nativeWords(p, true), text);
        return finish('native', text);
      }
    }
    const { originalWidth: w, originalHeight: h } = p.getOriginalSize();
    const scale = Math.min(300 / 72, 6000 / Math.max(w, h), Math.sqrt(cap / (w * h)));
    if (!(w > 0 && h > 0 && scale > 0 && w * scale >= 1 && h * scale >= 1))
      throw new PageError(21);
    if (documentMode) {
      if (editable) {
        if (arabic.test(text)) text = logicalText(p, native, text);
        await pictures(p, w, h, scale);
      }
      const ocr = prepareDocument(p, native, text, Math.floor(w * scale), Math.floor(h * scale));
      if (!ocr) return documentResult('native');
    }
    const bitmap = await p.render({ scale, colorSpace: 'Gray', render: 'bitmap', transparent: false });
    if (bitmap.width * bitmap.height !== bitmap.data.length) throw new PageError(23);
    const view = (output === 'layer' || (documentMode && force !== '1')) && geometry(p, bitmap.width, bitmap.height, native);
    await recognize(bitmap.data, bitmap.width, bitmap.height, view);
  } finally {
    p.close();
    doc.destroy();
    lib.destroy();
  }
}
run().catch(error => {
  // Let V8 finish pending work. Forced shutdown can block a compiler thread
  // waiting for collection while the main thread is joining it.
  process.exitCode = error instanceof PageError ? error.code : 23;
});
