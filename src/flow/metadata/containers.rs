use super::*;
use std::io::Read;

const XMP: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";

fn jpeg_part<'a>(input: &mut &'a [u8]) -> Result<(u8, &'a [u8])> {
    if take(input, 1)? != [255] {
        return Err(UNSAFE);
    }
    while input.first() == Some(&255) {
        take(input, 1)?;
    }
    let [id] = bytes(input)?;
    if id == 0xd9 {
        return if input.is_empty() {
            Ok((id, &[]))
        } else {
            Err(UNSAFE)
        };
    }
    let len = u16::from_be_bytes(bytes(input)?)
        .checked_sub(2)
        .ok_or(UNSAFE)?;
    let block = take(input, len as usize)?;
    if id == 0xda {
        // Stuffed bytes and restart markers belong to the entropy data.
        let n = input
            .windows(2)
            .position(|w| w[0] == 255 && !matches!(w[1], 0 | 0xd0..=0xd7))
            .ok_or(UNSAFE)?;
        take(input, n)?;
    }
    Ok((id, block))
}

pub(super) fn jpeg(data: &[u8], s: Selection) -> Result<Vec<u8>> {
    let mut input = &data[2..];
    let mut out = data[..2].to_vec();
    loop {
        let start = input;
        let (id, block) = jpeg_part(&mut input)?;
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
            _ => {
                out.extend(&start[..start.len() - input.len()]);
                if id == 0xd9 {
                    return Ok(out);
                }
                continue;
            }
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

fn png_chunk<'a>(input: &mut &'a [u8]) -> Result<&'a [u8]> {
    let start = *input;
    let n = u32::from_be_bytes(bytes(input)?) as usize;
    take(input, 4)?;
    take(input, n)?;
    let checksum = u32::from_be_bytes(bytes(input)?);
    if crc32fast::hash(&start[4..8 + n]) != checksum {
        return Err(UNSAFE);
    }
    Ok(&start[..n + 12])
}

pub(super) fn png(data: &[u8], s: Selection) -> Result<Vec<u8>> {
    let mut out = data[..8].to_vec();
    let mut input = &data[8..];
    loop {
        let chunk = png_chunk(&mut input)?;
        let kind = &chunk[4..8];
        let block = &chunk[8..chunk.len() - 4];
        let payload = match kind {
            b"eXIf" => fields::tiff(block, s)?,
            b"iTXt" | b"tEXt" | b"zTXt" => text(kind, block, s)?,
            b"tIME" if s.removes(Some(Time)) => continue,
            b"caBX" => return Err(UNSAFE),
            _ => {
                out.extend(chunk);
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

fn webp_chunk<'a>(input: &mut &'a [u8]) -> Result<&'a [u8]> {
    let start = *input;
    take(input, 4)?;
    let n = u32::from_le_bytes(bytes(input)?) as usize;
    take(input, n)?;
    take(input, n % 2)?;
    Ok(&start[..8 + n + n % 2])
}

fn webp_body(data: &[u8]) -> Result<&[u8]> {
    let mut input = data;
    let header = take(&mut input, 12)?;
    if &header[8..] != b"WEBP"
        || u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize != input.len() + 4
    {
        return Err(UNSAFE);
    }
    Ok(input)
}

pub(super) fn webp(data: &[u8], s: Selection) -> Result<Vec<u8>> {
    let mut input = webp_body(data)?;
    let mut out = data[..12].to_vec();
    let mut extended = None;
    let mut exif = false;
    let mut xmp = false;
    while !input.is_empty() {
        let chunk = webp_chunk(&mut input)?;
        let kind = &chunk[..4];
        let n = u32::from_le_bytes(chunk[4..8].try_into().unwrap()) as usize;
        let block = &chunk[8..8 + n];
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
                out.extend(chunk);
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

// Keep container metadata byte-for-byte only when recompressing the same
// stored raster. Data tied to byte offsets or signed content cannot be moved.
pub(in crate::flow) fn preserve(
    data: &[u8],
    format: Format,
    mut encoded: Vec<u8>,
) -> Result<Vec<u8>> {
    let mut metadata = Vec::new();
    match format {
        Format::Jpeg => {
            let mut input = &data[2..];
            loop {
                let start = input;
                let (id, body) = jpeg_part(&mut input)?;
                match id {
                    0xd9 => break,
                    0xe0 | 0xe1 | 0xed | 0xfe => {}
                    0xe2 if body.starts_with(b"ICC_PROFILE\0") => {}
                    0xe0..=0xef => return Err(UNSAFE),
                    _ => continue,
                }
                metadata.extend_from_slice(&start[..start.len() - input.len()]);
            }
            // Replace the encoder's default JFIF header with the original
            // application segments, including its density and color profile.
            let mut input = &encoded[2..];
            if jpeg_part(&mut input)?.0 != 0xe0 {
                return Err(UNSAFE);
            }
            encoded.splice(2..encoded.len() - input.len(), metadata);
        }
        Format::Png => {
            let mut input = &data[8..];
            while !input.is_empty() {
                let chunk = png_chunk(&mut input)?;
                match &chunk[4..8] {
                    b"IHDR" | b"IDAT" | b"IEND" | b"PLTE" | b"tRNS" => continue,
                    b"iCCP" | b"eXIf" | b"iTXt" | b"tEXt" | b"zTXt" | b"pHYs" | b"tIME"
                    | b"gAMA" | b"sRGB" | b"cHRM" | b"cICP" | b"mDCv" | b"cLLi" => {}
                    b"sBIT" | b"bKGD" if data[24..26] == encoded[24..26] => {}
                    _ => return Err(UNSAFE),
                }
                metadata.extend_from_slice(chunk);
            }
            // The encoder writes a fresh IHDR and pixel stream. Indexed color
            // and transparency have already been expanded by the decoder.
            encoded.splice(33..33, metadata);
        }
        Format::Webp => {
            let mut input = webp_body(data)?;
            let mut frame = None;
            while !input.is_empty() {
                let chunk = webp_chunk(&mut input)?;
                match &chunk[..4] {
                    b"VP8X" | b"ICCP" | b"EXIF" | b"XMP " => metadata.extend_from_slice(chunk),
                    b"ALPH" => continue,
                    b"VP8 " | b"VP8L" if frame.is_none() => frame = Some(metadata.len()),
                    _ => return Err(UNSAFE),
                }
            }
            if !metadata.is_empty() {
                let at = frame.ok_or(UNSAFE)?;
                if !metadata.starts_with(b"VP8X") || !webp_body(&encoded)?.starts_with(b"VP8L") {
                    return Err(UNSAFE);
                }
                encoded.extend_from_slice(&metadata[at..]);
                encoded.splice(12..12, metadata[..at].iter().copied());
                let size = (encoded.len() - 8) as u32;
                encoded[4..8].copy_from_slice(&size.to_le_bytes());
            }
        }
    }
    Ok(encoded)
}
