const [code, size] = process.argv.slice(1);
const url = 'https://cdn.jsdelivr.net/npm/@tesseract.js-data/' + code +
    '@1.0.0/4.0.0_best_int/' + code + '.traineddata.gz';

(async () => {
    const response = await fetch(url, {redirect: 'error', signal: AbortSignal.timeout(90000)});
    if (!response.ok) throw Error();
    let count = 0;
    for await (const chunk of response.body) {
        count += chunk.length;
        if (count > Number(size)) throw Error();
        process.stdout.write(chunk);
    }
    if (count !== Number(size)) throw Error();
})().catch(() => { process.exitCode = 1; });
