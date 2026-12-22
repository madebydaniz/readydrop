// Use the very same PDFium viewport as render(). Its inverse includes the
// inherited rotation, the visible crop and the rounded bitmap dimensions.
function geometry(page, width, height, native) {
  const m = page.module;
  const ptr = m._malloc(32);
  if (!ptr) process.exit(21);
  try {
    const viewport = [page.pageIdx, 0, 0, width, height, 0];
    const toPage = (x, y) => {
      if (!m._FPDF_DeviceToPage(...viewport, x, y, ptr, ptr + 8)) process.exit(24);
      return [m.HEAPF64[ptr / 8], m.HEAPF64[ptr / 8 + 1]];
    };
    const [ox, oy] = toPage(0, height);
    const [rx, ry] = toPage(width, height);
    const [tx, ty] = toPage(0, 0);
    const matrix = [(rx - ox) / width, (ry - oy) / width,
      (tx - ox) / height, (ty - oy) / height, ox, oy];
    if (!native) return {matrix};

    // Suppress OCR words already covered by glyphs, including captions on scans.
    const mask = new Uint8Array(width * height);
    const textPage = page.loadTextPage();
    const count = m._FPDFText_CountChars(textPage);
    if (count < 0 || count > 100000) process.exit(21);
    const device = (x, y) => {
      if (!m._FPDF_PageToDevice(...viewport, x, y, ptr, ptr + 4)) process.exit(24);
      return [m.HEAP32[ptr / 4], m.HEAP32[ptr / 4 + 1]];
    };
    let budget = 8 * mask.length;
    for (let i = 0; i < count; i++) {
      if (m._FPDFText_GetUnicode(textPage, i) <= 32) continue;
      // Invisible OCR fonts can have zero ink bounds but a full selection box.
      if (!m._FPDFText_GetLooseCharBox(textPage, i, ptr)) process.exit(24);
      const [l, t, r, b] = m.HEAPF32.slice(ptr / 4, ptr / 4 + 4);
      const [x0, y0] = device(l, b);
      const [x1, y1] = device(r, t);
      const left = Math.max(0, Math.min(x0, x1)), right = Math.min(width, Math.max(x0, x1));
      const top = Math.max(0, Math.min(y0, y1)), bottom = Math.min(height, Math.max(y0, y1));
      if (right <= left || bottom <= top) continue;
      budget -= (right - left) * (bottom - top);
      if (budget < 0) process.exit(21);
      for (let y = top; y < bottom; y++) mask.fill(1, y * width + left, y * width + right);
    }
    return {matrix, mask};
  } finally {
    m._free(ptr);
  }
}

function placed(lines, view, width, height) {
  if (lines.some(row => row.line.trim() && !row.words.length)) return;
  let budget = 8 * width * height;
  const rows = lines.map(({words}) => words.map(({word, x, y, w, h}) => {
    if (x < 0 || y < 0 || w <= 0 || h <= 0 || x + w > width || y + h > height) process.exit(24);
    budget -= w * h;
    if (budget < 0) process.exit(21);
    let covered = 0;
    if (view.mask) {
      for (let j = y; j < y + h; j++) {
        for (let k = x; k < x + w; k++) covered += view.mask[j * width + k];
      }
    }
    return {word, x, y: height - y - h, w, h, native: covered > 0.15 * w * h};
  }));
  return {matrix: view.matrix, rows};
}
