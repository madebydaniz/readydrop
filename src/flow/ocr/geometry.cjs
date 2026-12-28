// A broken character invalidates its word. The other letters alone can
// easily exceed the coverage threshold for a correctly recognized word.
const invalidUnicode = /[\u0000-\u0008\uFFFD\uE000-\uF8FF\u{F0000}-\u{FFFFD}\u{100000}-\u{10FFFD}]/u;

function nativeWords(page, capture = documentMode || output === 'redact-native') {
  const m = page.module, text = page.loadTextPage();
  const count = m._FPDFText_CountChars(text);
  if (count < 0 || count > 100000) throw new PageError(21);
  const words = [];
  let word, row = 0;
  for (let i = 0; i < count; i++) {
    const code = m._FPDFText_GetUnicode(text, i);
    const ch = code > 0x10ffff ? '\uFFFD' : String.fromCodePoint(code);
    const broken = invalidUnicode.test(ch) || m._FPDFText_HasUnicodeMapError(text, i) !== 0;
    if (!broken && /\s/u.test(ch)) {
      if (ch === '\n' || ch === '\r') row++;
      word = undefined;
      continue;
    }
    if (!word) {
      word = {row, start: i, end: i, broken: false};
      words.push(word);
    }
    word.end++;
    if (capture) word.str = (word.str || "") + ch;
    word.broken ||= broken;
  }
  return {text, words, repair: words.some(word => word.broken)};
}

// Use the very same PDFium viewport as render(). Its inverse includes the
// inherited rotation, the visible crop and the rounded bitmap dimensions.
function geometry(page, width, height, native) {
  const m = page.module;
  const ptr = m._malloc(output === 'docx' ? 288 : 32);
  if (!ptr) throw new PageError(21);
  try {
    const viewport = [page.pageIdx, 0, 0, width, height, 0];
    const toPage = (x, y) => {
      if (!m._FPDF_DeviceToPage(...viewport, x, y, ptr, ptr + 8)) throw new PageError(24);
      return [m.HEAPF64[ptr / 8], m.HEAPF64[ptr / 8 + 1]];
    };
    const [ox, oy] = toPage(0, height);
    const [rx, ry] = toPage(width, height);
    const [tx, ty] = toPage(0, 0);
    const matrix = [(rx - ox) / width, (ry - oy) / width,
      (tx - ox) / height, (ty - oy) / height, ox, oy];
    if (!native.words.length) return {matrix};

    // Suppress OCR words already covered by glyphs, including captions on scans.
    const mask = new Uint8Array(width * height);
    const damaged = [];
    const boxes = [];
    const device = (x, y) => {
      if (!m._FPDF_PageToDevice(...viewport, x, y, ptr, ptr + 4)) throw new PageError(24);
      return [m.HEAP32[ptr / 4], m.HEAP32[ptr / 4 + 1]];
    };
    let budget = 8 * mask.length;
    for (const word of native.words) {
      let x = width, y = height, xmax = 0, ymax = 0;
      for (let i = word.start; i < word.end; i++) {
        // Invisible OCR fonts can have zero ink bounds but a full selection box.
        if (!m._FPDFText_GetLooseCharBox(native.text, i, ptr)) throw new PageError(24);
        const [l, t, r, b] = m.HEAPF32.slice(ptr / 4, ptr / 4 + 4);
        const [x0, y0] = device(l, b);
        const [x1, y1] = device(r, t);
        const left = Math.max(0, Math.min(x0, x1)), right = Math.min(width, Math.max(x0, x1));
        const top = Math.max(0, Math.min(y0, y1)), bottom = Math.min(height, Math.max(y0, y1));
        if (right <= left || bottom <= top) {
          if (word.broken || output === 'redact-native') throw new PageError(24);
          continue;
        }
        x = Math.min(x, left); y = Math.min(y, top);
        xmax = Math.max(xmax, right); ymax = Math.max(ymax, bottom);
        budget -= (right - left) * (bottom - top);
        if (budget < 0) throw new PageError(21);
        if (word.broken) {
          damaged.push({left, top, right, bottom});
        } else {
          for (let y = top; y < bottom; y++) mask.fill(1, y * width + left, y * width + right);
        }
      }
      if (word.str && !word.broken && xmax > x && ymax > y)
        boxes.push({x, y, w: xmax-x, h: ymax-y, word:word.str, ...(output === 'docx' ? font(m,native.text,word.start,ptr) : {})});
    }
    return {matrix, mask, damaged, boxes};
  } finally {
    m._free(ptr);
  }
}

function placed(lines, view, width, height) {
  if (lines.some(row => row.line.trim() && !row.words.length)) return;
  let budget = 8 * width * height;
  const rows = lines.map(({words}) => words.map(({word, x, y, w, h}) => {
    if (x < 0 || y < 0 || w <= 0 || h <= 0 || x + w > width || y + h > height) throw new PageError(24);
    budget -= w * h;
    if (budget < 0) throw new PageError(21);
    let covered = 0;
    if (view.mask) {
      for (let j = y; j < y + h; j++) {
        for (let k = x; k < x + w; k++) covered += view.mask[j * width + k] & 1;
      }
    }
    const native = covered > 0.15 * w * h;
    if (!native && view.damaged?.length) {
      for (let j = y; j < y + h; j++) {
        for (let k = x; k < x + w; k++) view.mask[j * width + k] |= 2;
      }
    }
    return {word, x, y: height - y - h, w, h, native};
  }));
  // Only a trusted glyph (including a previous repair) or a word we
  // actually plan to insert can satisfy the damaged region.
  for (const {left, top, right, bottom} of view.damaged || []) {
    let covered = 0;
    for (let y = top; y < bottom; y++) {
      for (let x = left; x < right; x++) {
        if (view.mask[y * width + x]) covered++;
      }
    }
    if (covered < 0.05 * (right - left) * (bottom - top)) throw new PageError(24);
  }
  return {matrix: view.matrix, rows};
}
