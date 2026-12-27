use super::*;
use exif::{Context, In, Tag, Value, experimental::Writer};

fn category(Tag(context, tag): Tag) -> Option<Category> {
    Some(match (context, tag) {
        (Context::Gps, 0x07 | 0x1d) => GpsTime,
        (Context::Gps, _) => Location,
        (Context::Tiff, 0x132)
        | (Context::Exif, 0x9003 | 0x9004 | 0x9010..=0x9012 | 0x9290..=0x9292 | 0x882a) => Time,
        (Context::Tiff, 0x10f | 0x110 | 0x13c) | (Context::Exif, 0xa420 | 0xa431..=0xa435) => {
            Device
        }
        (Context::Tiff, 0x13b | 0x9c9d) | (Context::Exif, 0xa430) => Author,
        (Context::Tiff, 0x10d | 0x10e | 0x9c9b | 0x9c9c | 0x9c9f) | (Context::Exif, 0x9286) => {
            Description
        }
        (Context::Tiff, 0x9c9e) => Keywords,
        (Context::Tiff, 0x131) => Software,
        (Context::Tiff, 0x8298) => Rights,
        _ => return None,
    })
}

pub(super) fn tiff(data: &[u8], s: Selection) -> Result<Vec<u8>> {
    let raw = data.strip_prefix(b"Exif\0\0").unwrap_or(data);
    if raw.len() > MAX_BLOCK {
        return Err(LIMIT);
    }
    let exif = exif::Reader::new()
        .read_raw(raw.to_vec())
        .map_err(|_| UNSAFE)?;
    let mut seen = std::collections::HashSet::new();
    let mut writer = Writer::new();
    let mut removed = false;
    for f in exif.fields() {
        // Unknown offsets, thumbnails and nested packets cannot safely be relocated.
        if f.ifd_num != In::PRIMARY
            || !seen.insert(f.tag)
            || matches!(f.value, Value::Unknown(..))
            || matches!(
                f.tag,
                Tag::MakerNote
                    | Tag(
                        Context::Tiff,
                        0x111 | 0x144 | 0x14a | 0x201 | 0x2bc | 0x83bb | 0x8649
                    )
            )
        {
            return Err(UNSAFE);
        }
        if s.removes(category(f.tag)) {
            removed = true;
        } else {
            writer.push_field(f);
        }
    }
    if !removed {
        return Ok(data.to_vec());
    }
    if exif.fields().all(|f| s.removes(category(f.tag))) {
        return Ok(Vec::new());
    }
    let mut cursor = Cursor::new(Vec::new());
    writer
        .write(&mut cursor, exif.little_endian())
        .map_err(|_| UNSAFE)?;
    let mut result = data[..data.len() - raw.len()].to_vec();
    result.extend(cursor.into_inner());
    Ok(result)
}

pub(super) fn named(key: &str) -> Option<Category> {
    let name: String = key
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    Some(match name.as_str() {
        "gpsdatestamp" | "gpstimestamp" | "gpsdatetime" => GpsTime,
        n if n.starts_with("gps") || n.starts_with("location") => Location,
        "latitude"
        | "longitude"
        | "city"
        | "country"
        | "countrycode"
        | "state"
        | "province"
        | "provincestate"
        | "sublocation"
        | "countryprimarylocationname"
        | "countryprimarylocationcode" => Location,
        n if n.starts_with("datetime")
            || n.starts_with("subsectime")
            || n.starts_with("offsettime") =>
        {
            Time
        }
        "when"
        | "datesent"
        | "timesent"
        | "date"
        | "time"
        | "createdate"
        | "datecreated"
        | "timecreated"
        | "modifydate"
        | "metadatadate"
        | "creationtime"
        | "modificationtime"
        | "digitalcreationdate"
        | "digitalcreationtime" => Time,
        "make" | "model" | "camera" | "cameramodelname" | "serialnumber" | "bodyserialnumber"
        | "cameraserialnumber" | "lens" | "lensmake" | "lensmodel" | "lensserialnumber"
        | "lensspecification" | "imageuniqueid" | "deviceid" | "uniqueid" | "cameraid"
        | "hostcomputer" | "documentid" | "instanceid" | "originaldocumentid" => Device,
        "creator" | "author" | "artist" | "byline" | "bylinetitle" | "ownername"
        | "cameraownername" | "creatorcontactinfo" | "personinimage" | "writer"
        | "captionwriter" | "xpauthor" | "credit" => Author,
        "description" | "comment" | "usercomment" | "title" | "headline" | "caption"
        | "captionabstract" | "imagedescription" | "xpcomment" | "xptitle" | "xpsubject"
        | "objectname" => Description,
        "keywords" | "keyword" | "subject" | "hierarchicalsubject" | "xpkeywords" => Keywords,
        "software" | "creatortool" | "softwareagent" | "processingsoftware"
        | "originatingprogram" | "programversion" | "producer" => Software,
        "rights" | "copyright" | "copyrightnotice" | "usageterms" | "marked" | "webstatement"
        | "license" => Rights,
        _ => return None,
    })
}
pub(super) fn xmp(data: &[u8], s: Selection) -> Result<Vec<u8>> {
    if data.len() > MAX_BLOCK {
        return Err(LIMIT);
    }
    let text = std::str::from_utf8(data).map_err(|_| UNSAFE)?;
    let doc = roxmltree::Document::parse_with_options(
        text,
        roxmltree::ParsingOptions {
            nodes_limit: 32000,
            ..Default::default()
        },
    )
    .map_err(|_| UNSAFE)?;
    let mut ranges = vec![];
    let mut skip_until = 0;
    for node in doc.descendants().filter(|n| n.is_element()) {
        if node.range().start < skip_until {
            continue;
        }
        let name = node.tag_name().name();
        if name == "HasExtendedXMP" {
            return Err(UNSAFE);
        }
        // rdf:Description is the packet structure, not the dc:description property.
        let structural =
            node.tag_name().namespace() == Some("http://www.w3.org/1999/02/22-rdf-syntax-ns#");
        if !structural && s.removes(named(name)) {
            if node == doc.root_element()
                || node.descendants().filter(|n| n.is_element()).any(|n| {
                    named(n.tag_name().name()).is_some_and(|c| !s.removes(Some(c)))
                        || n.attributes()
                            .any(|a| named(a.name()).is_some_and(|c| !s.removes(Some(c))))
                })
            {
                return Err(UNSAFE);
            }
            skip_until = node.range().end;
            ranges.push(node.range());
            continue;
        }
        for a in node.attributes() {
            if a.name() == "HasExtendedXMP" {
                return Err(UNSAFE);
            }
            if s.removes(named(a.name())) {
                ranges.push(a.range());
            }
        }
    }
    let mut out = Vec::new();
    let mut start = 0;
    for r in ranges {
        if r.start >= start {
            out.extend(&data[start..r.start]);
            start = r.end;
        }
    }
    out.extend(&data[start..]);
    Ok(out)
}

fn iptc(mut data: &[u8], s: Selection) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    while !data.is_empty() {
        let start = data;
        let [0x1c, record, tag] = bytes(&mut data)? else {
            return Err(UNSAFE);
        };
        let n = u16::from_be_bytes(bytes(&mut data)?);
        if n > 32767 {
            return Err(UNSAFE);
        }
        take(&mut data, n as usize)?;
        let cat = match tag {
            26 | 27 | 90 | 92 | 95 | 100 | 101 => Some(Location),
            30 | 35 | 37 | 38 | 55 | 60 | 62 | 63 => Some(Time),
            80 | 85 | 110 | 118 | 122 => Some(Author),
            5 | 40 | 105 | 120 => Some(Description),
            25 => Some(Keywords),
            65 | 70 => Some(Software),
            116 => Some(Rights),
            _ => None,
        };
        if record != 2 || !s.removes(cat) {
            out.extend(&start[..n as usize + 5]);
        }
    }
    Ok(out)
}
pub(super) fn photoshop(mut data: &[u8], s: Selection) -> Result<Vec<u8>> {
    let header = b"Photoshop 3.0\0";
    data = data.strip_prefix(header).ok_or(UNSAFE)?;
    let mut out = header.to_vec();
    while !data.is_empty() {
        let start = data;
        if take(&mut data, 4)? != b"8BIM" {
            return Err(UNSAFE);
        }
        let id = u16::from_be_bytes(bytes(&mut data)?);
        let len = usize::from(bytes::<1>(&mut data)?[0]);
        take(&mut data, len + (len + 1) % 2)?;
        let head = &start[..start.len() - data.len()];
        let n = u32::from_be_bytes(bytes(&mut data)?) as usize;
        let block = take(&mut data, n)?;
        take(&mut data, n % 2)?;
        let edited = match id {
            0x404 => iptc(block, s)?,
            0x422 | 0x423 => tiff(block, s)?,
            0x424 => xmp(block, s)?,
            0x40a | 0x40b if s.removes(Some(Rights)) => continue,
            0x425 => return Err(UNSAFE), // IPTC digest would become stale.
            _ => {
                out.extend(&start[..start.len() - data.len()]);
                continue;
            }
        };
        if !edited.is_empty() {
            out.extend(head);
            out.extend((edited.len() as u32).to_be_bytes());
            out.extend(&edited);
            if edited.len() % 2 == 1 {
                out.push(0);
            }
        }
    }
    Ok(out)
}
