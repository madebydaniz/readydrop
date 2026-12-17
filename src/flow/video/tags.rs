use super::super::metadata::Selection;
use super::*;
use std::io::{Read, Seek, SeekFrom::Start, Write};

const UNSAFE: &str = "video-unsafe-tags";
fn selected(key: &str, s: Selection) -> bool {
    let key = key.to_ascii_lowercase();
    let key = key.strip_prefix("com.apple.quicktime.").unwrap_or(&key);
    s.removes_tag(match key {
        "encoder" | "encoded_by" | "writing_application" => "software",
        "creationdate" => "date",
        "album_artist" | "composer" => "author",
        "content.identifier" | "device.identifier" => "deviceid",
        "synopsis" => "description",
        _ => key,
    })
}
fn read<const N: usize>(f: &mut fs::File, at: u64) -> Result<[u8; N]> {
    let mut b = [0; N];
    f.seek(Start(at)).map_err(io)?;
    f.read_exact(&mut b).map_err(io)?;
    Ok(b)
}
fn zero(f: &mut fs::File, at: u64, len: u64) -> Result<()> {
    if len > 16 << 20 {
        return Err(UNSAFE.into());
    }
    f.seek(Start(at)).map_err(io)?;
    std::io::copy(&mut std::io::repeat(0).take(len), f).map_err(io)?;
    Ok(())
}
// Keep every media offset intact. Only touch known ISO BMFF fields in a staged copy.
fn boxes(
    f: &mut fs::File,
    mut at: u64,
    end: u64,
    parent: &[u8; 4],
    s: Selection,
    p: &Progress,
    depth: u8,
) -> Result<()> {
    if depth > 10 || at > end {
        return Err(UNSAFE.into());
    }
    let mut keys = vec![];
    while at < end {
        p.check()?;
        if end - at < 8 {
            return Err(UNSAFE.into());
        }
        let size = u32::from_be_bytes(read(f, at)?);
        let kind = read::<4>(f, at + 4)?;
        let mut start = at + 8;
        let len = match size {
            0 => end - at,
            1 => {
                start += 8;
                u64::from_be_bytes(read(f, at + 8)?)
            }
            n => u64::from(n),
        };
        if len > end - at || len < start - at {
            return Err(UNSAFE.into());
        }
        let next = at + len;
        let data = next - start;
        if parent == b"meta" && &kind == b"keys" {
            if data < 8 {
                return Err(UNSAFE.into());
            }
            let count = u32::from_be_bytes(read(f, start + 4)?);
            if count > 4096 {
                return Err(UNSAFE.into());
            }
            let mut pos = start + 8;
            for _ in 0..count {
                let len = u32::from_be_bytes(read(f, pos)?) as u64;
                if !(8..=1024).contains(&len) || pos + len > next {
                    return Err(UNSAFE.into());
                }
                let mut key = vec![0; len as usize - 8];
                f.seek(Start(pos + 8)).map_err(io)?;
                f.read_exact(&mut key).map_err(io)?;
                keys.push(selected(&String::from_utf8_lossy(&key), s));
                pos += len;
            }
        } else if matches!(
            &kind,
            b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" | b"udta" | b"meta" | b"ilst" | b"stsd"
        ) {
            if &kind == b"ilst" && !keys.is_empty() {
                // Numeric mdta item indexes are scoped to this meta box.
                redact_index(f, start, next, &keys, p)?
            } else {
                let skip = match &kind {
                    b"meta" => 4,
                    b"stsd" => 8,
                    _ => 0,
                };
                boxes(f, start + skip, next, &kind, s, p, depth + 1)?;
            }
        } else if matches!(&kind, b"mvhd" | b"tkhd" | b"mdhd") && s.0[1] {
            let bytes = match read::<1>(f, start)?[0] {
                0 => 8,
                1 => 16,
                _ => return Err(UNSAFE.into()),
            };
            if data < 4 + bytes {
                return Err(UNSAFE.into());
            }
            zero(f, start + 4, bytes)?;
        } else if parent == b"stsd"
            && s.0[6]
            && matches!(
                &kind,
                b"avc1" | b"hvc1" | b"hev1" | b"av01" | b"vp09" | b"avc3"
            )
        {
            if data < 78 {
                return Err(UNSAFE.into());
            }
            zero(f, start + 42, 32)?;
        } else if matches!(parent, b"ilst" | b"udta") {
            let group = match &kind {
                b"\xa9xyz" | b"loci" => 0,
                b"\xa9day" => 1,
                b"\xa9mak" | b"\xa9mod" => 2,
                b"\xa9ART" | b"aART" | b"\xa9aut" | b"\xa9wrt" => 3,
                b"\xa9nam" | b"\xa9cmt" | b"desc" | b"ldes" | b"\xa9des" => 4,
                b"keyw" => 5,
                b"\xa9too" | b"\xa9swr" => 6,
                b"cprt" | b"\xa9cpy" => 7,
                _ => 8,
            };
            if s.0.get(group) == Some(&true) {
                redact(f, at, start, next)?
            }
        }
        at = next;
    }
    Ok(())
}
fn redact(f: &mut fs::File, at: u64, start: u64, next: u64) -> Result<()> {
    f.seek(Start(at + 4)).map_err(io)?;
    f.write_all(b"free").map_err(io)?;
    zero(f, start, next - start)
}
fn redact_index(
    f: &mut fs::File,
    mut pos: u64,
    end: u64,
    keys: &[bool],
    p: &Progress,
) -> Result<()> {
    while pos < end {
        p.check()?;
        let len = u32::from_be_bytes(read(f, pos)?) as u64;
        if len < 8 || len > end - pos {
            return Err(UNSAFE.into());
        }
        let index = u32::from_be_bytes(read(f, pos + 4)?) as usize;
        if index > 0 && keys.get(index - 1) == Some(&true) {
            redact(f, pos, pos + 8, pos + len)?
        }
        pos += len;
    }
    Ok(())
}
pub(super) fn same_display(a: &Info, b: &Info) -> bool {
    let (x, y) = (a.video(), b.video());
    a.rotation() == b.rotation()
        && a.dims() == b.dims()
        && x.sample_aspect_ratio == y.sample_aspect_ratio
        && x.color_transfer == y.color_transfer
        && x.color_space == y.color_space
        && x.color_primaries == y.color_primaries
        && x.color_range == y.color_range
        && x.pix_fmt == y.pix_fmt
        && x.side_data_list == y.side_data_list
}
pub(super) fn strip(
    rt: &Runtime,
    path: &Path,
    i: &Info,
    s: Selection,
    p: &Progress,
) -> Result<(Info, String)> {
    if s.empty() {
        return Err("quick-select-tags".into());
    }
    if !matches!(i.container, Container::Mp4 | Container::Mov) {
        return Err(UNSAFE.into());
    }
    let mut f = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(io)?;
    boxes(&mut f, 0, i.bytes, b"root", s, p, 0)?;
    drop(f);
    let after = rt.probe(path, p)?;
    if !same_display(i, &after) || i.tracks() != after.tracks() || i.chapters != after.chapters {
        return Err(UNSAFE.into());
    }
    let mut removed = vec![];
    for (n, (a, b)) in std::iter::once((&i.tags, &after.tags))
        .chain(
            i.streams
                .iter()
                .zip(&after.streams)
                .map(|(x, y)| (&x.tags, &y.tags)),
        )
        .enumerate()
    {
        if b.keys().any(|k| selected(k, s)) {
            return Err(UNSAFE.into());
        }
        for (k, v) in a {
            if selected(k, s) {
                removed.push(if n == 0 {
                    format!("container/{k}")
                } else {
                    format!("stream{}/{k}", n - 1)
                })
            } else if b.get(k) != Some(v) {
                return Err(UNSAFE.into());
            }
        }
    }
    Ok((after, format!("{} · {}", removed.len(), removed.join(", "))))
}
