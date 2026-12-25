use super::*;
use std::io::Read;

const XMP: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";

pub(super) fn jpeg(data: &[u8], s: Selection) -> Result<Vec<u8>> {
    let mut input = &data[2..];
    let mut out = data[..2].to_vec();
    loop {
        if take(&mut input, 1)? != [255] {
            return Err(UNSAFE);
        }
        while input.first() == Some(&255) {
            out.push(255);
            take(&mut input, 1)?;
        }
        let [id] = bytes(&mut input)?;
        if id == 0xd9 {
            if !input.is_empty() {
                return Err(UNSAFE);
            }
            out.extend([255, id]);
            return Ok(out);
        }
        let len = u16::from_be_bytes(bytes(&mut input)?)
            .checked_sub(2)
            .ok_or(UNSAFE)?;
        let block = take(&mut input, len as usize)?;
        let payload = match id {
            0xe1 if block.starts_with(b"Exif\0\0") => fields::tiff(block, s)?,
            0xe1 if block.starts_with(XMP) => {
                let mut b = XMP.to_vec();
                b.extend(fields::xmp(&block[XMP.len()..], s)?);
                b
            }
            0xed => fields::photoshop(block, s)?,
            0xfe if s.removes(Some(Description)) => continue,
            0xe1 | 0xeb => return Err(UNSAFE),
            _ => block.to_vec(),
        };
        if payload.is_empty() && !block.is_empty() {
            continue;
        }
        out.extend([255, id]);
        out.extend(
            u16::try_from(payload.len() + 2)
                .map_err(|_| LIMIT)?
                .to_be_bytes(),
        );
        out.extend(payload);
        if id == 0xda {
            // Entropy data includes byte stuffing and restart markers, even between progressive scans.
            let n = input
                .windows(2)
                .position(|w| w[0] == 255 && !matches!(w[1], 0 | 0xd0..=0xd7))
                .ok_or(UNSAFE)?;
            out.extend(take(&mut input, n)?);
        }
    }
}

fn text(kind: &[u8], data: &[u8], s: Selection) -> Result<Vec<u8>> {
    let mut value = data;
    let key = std::str::from_utf8(zero(&mut value)?).map_err(|_| UNSAFE)?;
    if s.removes(fields::named(key)) {
        return Ok(vec![]);
    }
    if key.to_ascii_lowercase().starts_with("raw profile") || key.eq_ignore_ascii_case("exif") {
        return Err(UNSAFE);
    }
    if !matches!(key, "XML:com.adobe.xmp" | "XMP") {
        return Ok(data.to_vec());
    }
    let mut out = key.as_bytes().to_vec();
    out.push(0);
    let compressed = match kind {
        b"iTXt" => {
            let [flag, 0] = bytes(&mut value)? else {
                return Err(UNSAFE);
            };
            if flag > 1 {
                return Err(UNSAFE);
            }
            out.extend([0, 0]);
            for _ in 0..2 {
                out.extend(zero(&mut value)?);
                out.push(0);
            }
            flag == 1
        }
        b"zTXt" => return Err(UNSAFE),
        _ => false,
    };
    if compressed {
        let mut raw = Vec::new();
        flate2::read::ZlibDecoder::new(value)
            .take(MAX_BLOCK as u64 + 1)
            .read_to_end(&mut raw)
            .map_err(|_| UNSAFE)?;
        let edited = fields::xmp(&raw, s)?;
        if edited == raw {
            return Ok(data.to_vec());
        }
        out.extend(edited);
    } else {
        out.extend(fields::xmp(value, s)?);
    }
    Ok(out)
}

pub(super) fn png(data: &[u8], s: Selection) -> Result<Vec<u8>> {
    let mut out = data[..8].to_vec();
    let mut input = &data[8..];
    loop {
        let start = input;
        let n = u32::from_be_bytes(bytes(&mut input)?) as usize;
        let kind = take(&mut input, 4)?;
        let block = take(&mut input, n)?;
        let checksum = u32::from_be_bytes(bytes(&mut input)?);
        if crc32fast::hash(&start[4..8 + n]) != checksum {
            return Err(UNSAFE);
        }
        let payload = match kind {
            b"eXIf" => fields::tiff(block, s)?,
            b"iTXt" | b"tEXt" | b"zTXt" => text(kind, block, s)?,
            b"tIME" if s.removes(Some(Time)) => continue,
            b"caBX" => return Err(UNSAFE),
            _ => {
                out.extend(&start[..n + 12]);
                if kind == b"IEND" {
                    return if input.is_empty() {
                        Ok(out)
                    } else {
                        Err(UNSAFE)
                    };
                }
                continue;
            }
        };
        if !payload.is_empty() {
            out.extend((payload.len() as u32).to_be_bytes());
            let i = out.len();
            out.extend(kind);
            out.extend(payload);
            out.extend(crc32fast::hash(&out[i..]).to_be_bytes());
        }
    }
}

pub(super) fn webp(mut input: &[u8], s: Selection) -> Result<Vec<u8>> {
    let mut out = take(&mut input, 12)?.to_vec();
    if &out[8..] != b"WEBP"
        || u32::from_le_bytes(out[4..8].try_into().unwrap()) as usize != input.len() + 4
    {
        return Err(UNSAFE);
    }
    let mut extended = None;
    let mut exif = false;
    let mut xmp = false;
    while !input.is_empty() {
        let start = input;
        let kind = take(&mut input, 4)?;
        let n = u32::from_le_bytes(bytes(&mut input)?) as usize;
        let block = take(&mut input, n)?;
        take(&mut input, n % 2)?;
        let payload = match kind {
            b"EXIF" => {
                let edited = fields::tiff(block, s)?;
                exif |= !edited.is_empty();
                edited
            }
            b"XMP " => {
                xmp = true;
                fields::xmp(block, s)?
            }
            _ => {
                if kind == b"VP8X" && (n != 10 || extended.replace(out.len() + 8).is_some()) {
                    return Err(UNSAFE);
                }
                out.extend(&start[..8 + n + n % 2]);
                continue;
            }
        };
        if !payload.is_empty() {
            out.extend(kind);
            out.extend((payload.len() as u32).to_le_bytes());
            out.extend(payload);
            if out.len() % 2 == 1 {
                out.push(0);
            }
        }
    }
    if let Some(i) = extended {
        out[i] = (out[i] & !12) | ((exif as u8) << 3) | ((xmp as u8) << 2);
    }
    let size = (out.len() - 8) as u32;
    out[4..8].copy_from_slice(&size.to_le_bytes());
    Ok(out)
}
