// Run at packaging time with the destination next to the executable (or in Contents/Resources).
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { gunzipSync } from 'node:zlib';

const version = '24.24.0';
const targets = {
  'darwin-arm64': 'a729e07b7a04780eaf657544ab0a6d6c25a64a06f835cbc4caf50d9fe4126e14',
  'darwin-x64': '584e8ea7a28ae61bd74d550c23883026b6febf7c0def35588a0ff62128875272',
  'linux-arm64': 'b6f6681e3560e4d61ffbcd6686e25640624276f4b6b28015647bbeee0fb9a5a8',
  'linux-x64': 'dde10a3a9dc4b3a942ecd0aef322dd9ed3ad869eebe7988cfba8101efd6ea937',
  'win-arm64': 'e182bd1026a6811c5ef22d8380dcc0bbb78006f752ee911f830f9b418e0da22f',
  'win-x64': '97cde0e6f2bfc44422cdb37ea507ca06f257b8bd70852ee532d44684e46561fc',
};
const { models } = JSON.parse(readFileSync(new URL('./ocr-models.json', import.meta.url), 'utf8'));
const windows = process.platform === 'win32';
const target = (windows ? 'win' : process.platform) + '-' + process.arch;
if (!targets[target]) throw Error('Unsupported OCR target ' + target);
const base = 'node-v' + version + '-' + target;
const out = resolve(process.argv[2] || 'target/debug/ocr-runtime');
const scratch = mkdtempSync(join(tmpdir(), 'rd-engine-'));
const manifest = [];
const sha = data => createHash('sha256').update(data).digest('hex');
mkdirSync(out, { recursive: true });

function install(url, digest, entries, modelHash) {
  const file = join(scratch, 'download');
  execFileSync(windows ? 'curl.exe' : 'curl', ['-fsSL', '--retry', '3', '--max-time', '180', '--proto', '=https', url, '-o', file]);
  if (sha(readFileSync(file)) !== digest) throw Error('Checksum mismatch for ' + url);
  for (const [member, name] of Object.entries(entries)) {
    const tar = windows ? join(process.env.SystemRoot, 'System32', 'tar.exe') : 'tar';
    let data = execFileSync(tar, ['-xOf', file, member], { maxBuffer: 220 << 20 });
    if (member.endsWith('.gz')) data = gunzipSync(data);
    const sha256 = sha(data);
    if (modelHash && sha256 !== modelHash) throw Error('Model checksum mismatch for ' + name);
    writeFileSync(join(out, name), data, { mode: name === 'node' ? 0o755 : 0o644 });
    manifest.push({ url, digest, member, name, sha256 });
  }
}
try {
  install('https://nodejs.org/dist/v' + version + '/' + base + (windows ? '.zip' : '.tar.gz'), targets[target], {
    [base + (windows ? '/node.exe' : '/bin/node')]: windows ? 'node.exe' : 'node',
    [base + '/LICENSE']: 'NODE-LICENSE',
  });
  const npm = 'https://registry.npmjs.org/';
  install(npm + '@hyzyla/pdfium/-/pdfium-3.0.1.tgz', '39bb49c299b7e89bebb9d1614ca2353f8d8772542d87ca6dd5ad8e3bb1ddfeca', {
    'package/dist/index.cjs': 'pdfium.cjs', 'package/dist/pdfium.wasm': 'pdfium.wasm',
    'package/LICENSE.md': 'PDFIUM-LICENSE.md', 'package/THIRD_PARTY_NOTICES.md': 'PDFIUM-NOTICES.md',
  });
  install(npm + 'tesseract.js-core/-/tesseract.js-core-6.1.2.tgz', '1b5863e7d912de9fc639222a38ede7876b2344565f8ad8d9527b242b0d793e24', {
    'package/tesseract-core-simd-lstm.js': 'tesseract-core-simd-lstm.cjs',
    'package/tesseract-core-simd-lstm.wasm': 'tesseract-core-simd-lstm.wasm',
    'package/LICENSE': 'TESSERACT-LICENSE',
  });
  for (const [lang, { archive, model }] of Object.entries(models)) {
    const name = lang + '.traineddata';
    install(npm + '@tesseract.js-data/' + lang + '/-/' + lang + '-1.0.0.tgz', archive, {
      ['package/4.0.0_best_int/' + name + '.gz']: name,
    }, model);
  }
  writeFileSync(join(out, 'manifest.json'), JSON.stringify(manifest, null, 2));
  console.log('Prepared offline OCR for ' + target + ' in ' + out);
} finally {
  rmSync(scratch, { recursive: true, force: true });
}
