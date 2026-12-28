// Word exports only visible illustration crops. Do not copy raw embedded
// objects, hidden image data, or substitute a page bitmap for editable text.
const figures = [], pixels = [];
function font(m, text, i, ptr) {
  const size = m._FPDFText_GetFontSize(text, i);
  const n = m._FPDFText_GetFontInfo(text, i, ptr+32, 256, ptr);
  const flags = n ? m.HEAP32[ptr/4] : 0;
  // Standard PDF fonts often carry style only in their PostScript name.
  const name = n && n<=256 ? Buffer.from(m.HEAPU8.subarray(ptr+32,ptr+32+n)).toString() : '';
  return {size, bold:m._FPDFText_GetFontWeight(text,i)>=600 || !!(flags & 262144) || /bold|black/i.test(name),
    italic:!!(flags & 64) || /italic|oblique/i.test(name)};
}

async function pictures(p, pw, ph, scale) {
  const m = p.module, ptr = m._malloc(32);
  if (!ptr) throw new PageError(21);
  try {
    const s = Math.min(1.75,scale), w = Math.floor(pw*s), h = Math.floor(ph*s);
    const point = (x,y) => {
      if (!m._FPDF_PageToDevice(p.pageIdx,0,0,w,h,0,x,y,ptr,ptr+4)) throw new PageError(24);
      return [Math.max(0,Math.min(w,m.HEAP32[ptr/4])),Math.max(0,Math.min(h,m.HEAP32[ptr/4+1]))];
    };
    let bitmap, budget = cap;
    for (const o of p.objects()) {
      if (o.type !== 'image') continue;
      if (!m._FPDFPageObj_GetBounds(o.objectIdx,ptr,ptr+4,ptr+8,ptr+12)) throw new PageError(24);
      const [l,b,r,t] = m.HEAPF32.slice(ptr/4,ptr/4+4);
      const [x,y] = point(l,t), [u,v] = point(r,b);
      const width = Math.abs(u-x), height = Math.abs(v-y);
      if (Math.min(width,height)<8 || width*height >= w*h*.75) continue;
      budget -= width*height;
      if (budget < 0 || figures.length >= 64) throw new PageError(21);
      bitmap ??= await p.render({width:w,height:h,scale:1,render:'bitmap',colorSpace:'RGBA',
        transparent:false,renderFormFields:false});
      if (bitmap.width!==w || bitmap.height!==h || bitmap.data.length!==w*h*4) throw new PageError(23);
      const crop = Buffer.alloc(width*height*4);
      for (let j=0;j<height;j++) {
        const a = 4*((j+Math.min(y,v))*w+Math.min(x,u));
        crop.set(bitmap.data.subarray(a,a+width*4),j*width*4);
      }
      figures.push({width,height,mid:(y+v)*scale/(2*s),points:width/s,
        x:Math.min(x,u)*scale/s, y:Math.min(y,v)*scale/s, w:width*scale/s, h:height*scale/s});
      pixels.push(crop);
    }
  } finally { m._free(ptr); }
}

// Keep logical RTL and rotated lines intact. Only carry formatting across
// when the corresponding native line has one consistent style.
function logicalLines(lines) {
  let index = 0;
  return lines.filter(s => s.trim()).map(word => {
    const n = word.match(/\S+/gu).length;
    const tokens = boxes.slice(index,index+n);
    index += n;
    const t = tokens[0];
    const uniform = t?.size && tokens.length===n && tokens.every(b =>
      b.size===t.size && b.italic===t.italic && b.bold===t.bold);
    const run = uniform ? {word,size:t.size,italic:t.italic,bold:t.bold} : {word};
    return {mid:t ? t.y+t.h/2 : 0,cells:[{runs:[run]}]};
  });
}

function writePage(status, rows) {
  // Text inside a raster block is already represented by editable runs.
  // Never emit both the scan strip and its transcription.
  for (let i=figures.length-1;i>=0;i--) {
    const f = figures[i];
    if (boxes.some(b => b.x+b.w/2>=f.x && b.x+b.w/2<=f.x+f.w &&
        b.y+b.h/2>=f.y && b.y+b.h/2<=f.y+f.h)) {
      figures.splice(i,1);
      pixels.splice(i,1);
    }
  }
  const header = Buffer.from(JSON.stringify({status,rows,rules,figures}));
  if (header.length > 8*1024*1024) throw new PageError(21);
  const size = Buffer.alloc(4);
  size.writeUInt32LE(header.length);
  for (const part of [size,header,...pixels]) fs.writeFileSync(1,part);
}
