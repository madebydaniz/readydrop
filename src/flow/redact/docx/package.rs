use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read, Write};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const TYPES: &str = "[Content_Types].xml";
const CT: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const REL_TYPE: &str = "application/vnd.openxmlformats-package.relationships+xml";
const PACKAGE: usize = 32 << 20;
const UNPACKED: u64 = 48 << 20;
const PART: u64 = 12 << 20;
const ENTRIES: usize = 512;

type Files = BTreeMap<String, Vec<u8>>;

fn path(name: &str) -> Result<()> {
    if name.len() > 512
        || !name.split('/').all(|s| {
            !s.is_empty()
                && !s.ends_with('.')
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
    {
        return Err(BAD);
    }
    Ok(())
}

fn unpack(data: &[u8], p: &Progress) -> Result<Files> {
    if data.starts_with(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1") {
        return Err(LOCKED);
    }
    if data.len() > PACKAGE {
        return Err(LIMIT);
    }
    let mut zip = ZipArchive::new(Cursor::new(data)).map_err(|_| BAD)?;
    if zip.len() > ENTRIES {
        return Err(LIMIT);
    }
    if zip.offset() != 0 || zip.has_duplicate_names() {
        return Err(BAD);
    }
    let mut left = UNPACKED;
    let mut files = Files::new();
    let mut seen = BTreeSet::new();
    for i in 0..zip.len() {
        p.check()?;
        let meta = zip.by_index_data(i).map_err(|_| BAD)?;
        if meta.encrypted() {
            return Err(LOCKED);
        }
        if meta.size() > PART || meta.size() > left {
            return Err(LIMIT);
        }
        let decoded = meta.name().map_err(|_| BAD)?;
        if meta.name_raw() != decoded.as_bytes() || meta.is_symlink() {
            return Err(BAD);
        }
        let name = decoded.trim_end_matches('/').to_owned();
        if name != TYPES {
            path(&name)?;
        }
        let key = name.to_ascii_lowercase();
        if key.starts_with("_xmlsignatures/") {
            return Err(SIGNED);
        }
        if key.starts_with("customxml/") {
            return Err(CUSTOM_XML);
        }
        if key.contains("vbaproject") {
            return Err(MACRO);
        }
        if !seen.insert(key) {
            return Err(BAD);
        }
        if meta.is_dir() {
            if meta.size() != 0 || decoded.ends_with("//") {
                return Err(BAD);
            }
            continue;
        }
        let size = meta.size();
        let file = zip.by_index(i).map_err(|_| BAD)?;
        let mut bytes = Vec::new();
        file.take(size + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| BAD)?;
        if bytes.len() as u64 != size {
            return Err(BAD);
        }
        left -= size;
        files.insert(name, bytes);
    }
    zip.validate_header_consistency().map_err(|_| BAD)?;
    Ok(files)
}

fn parse_types(files: &Files) -> Result<BTreeMap<String, String>> {
    let doc = xml(files.get(TYPES).ok_or(BAD)?)?;
    let root = doc.root_element();
    if !root.has_tag_name((CT, "Types")) {
        return Err(BAD);
    }
    let mut types = BTreeMap::new();
    let mut defaults = BTreeMap::new();
    for node in root.children().filter(Node::is_element) {
        if node.has_children() {
            return Err(BAD);
        }
        let mime = node
            .attribute("ContentType")
            .filter(|s| !s.is_empty() && s.len() <= 256)
            .ok_or(BAD)?;
        let lower = mime.to_ascii_lowercase();
        if lower.contains("macroenabled") || lower.contains("vba") {
            return Err(MACRO);
        }
        if lower.contains("digital-signature") {
            return Err(SIGNED);
        }
        let old = if node.has_tag_name((CT, "Override")) {
            let name = node
                .attribute("PartName")
                .and_then(|s| s.strip_prefix('/'))
                .ok_or(BAD)?;
            if !files.contains_key(name) || name == TYPES {
                return Err(BAD);
            }
            types.insert(name.to_owned(), mime.to_owned())
        } else if node.has_tag_name((CT, "Default")) {
            let ext = node.attribute("Extension").ok_or(BAD)?;
            if ext.is_empty() || !ext.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return Err(BAD);
            }
            defaults.insert(ext.to_ascii_lowercase(), mime.to_owned())
        } else {
            return Err(BAD);
        };
        if old.is_some() {
            return Err(BAD);
        }
    }
    for name in files.keys().filter(|n| n.as_str() != TYPES) {
        if !types.contains_key(name) {
            let ext = name.rsplit('.').next().ok_or(BAD)?.to_ascii_lowercase();
            types.insert(name.clone(), defaults.get(&ext).ok_or(BAD)?.clone());
        }
        if name.ends_with(".rels") && types[name] != REL_TYPE {
            return Err(BAD);
        }
    }
    Ok(types)
}

fn relationship_file(source: &str) -> String {
    let (parent, leaf) = source.split_at(source.rfind('/').map_or(0, |i| i + 1));
    format!("{parent}_rels/{leaf}.rels")
}

fn resolve(source: &str, target: &str) -> Result<String> {
    let name = if let Some(abs) = target.strip_prefix('/') {
        abs.to_owned()
    } else {
        format!(
            "{}{target}",
            &source[..source.rfind('/').map_or(0, |i| i + 1)]
        )
    };
    path(&name)?;
    if name.ends_with(".rels") {
        return Err(BAD);
    }
    Ok(name)
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum Role {
    Main,
    Header,
    Footer,
    Footnotes,
    Endnotes,
    Style(&'static str),
    Discard,
    Link,
}
use Role::*;

fn classify(kind: &str, mime: &str) -> Result<Role> {
    let (base, suffix) = kind.rsplit_once('/').ok_or(BAD)?;
    if kind.contains("digital-signature") {
        return Err(SIGNED);
    }
    if base == "http://schemas.openxmlformats.org/package/2006/relationships/metadata" {
        return match suffix {
            "core-properties"
                if mime == "application/vnd.openxmlformats-package.core-properties+xml" =>
            {
                Ok(Discard)
            }
            "thumbnail"
                if matches!(
                    mime,
                    "image/jpeg" | "image/png" | "image/x-emf" | "image/x-wmf"
                ) =>
            {
                Ok(Discard)
            }
            _ => Err(UNKNOWN),
        };
    }
    if let Some(version) = base
        .strip_prefix("http://schemas.microsoft.com/office/")
        .and_then(|v| v.strip_suffix("/relationships"))
    {
        return match (version, suffix, mime) {
            ("2007", "stylesWithEffects", "application/vnd.ms-word.stylesWithEffects+xml") => {
                Ok(Style("styles"))
            }
            ("2011", "commentsExtended", "application/vnd.ms-word.commentsExtended+xml")
            | ("2011", "people", "application/vnd.ms-word.people+xml")
            | ("2016/09", "commentsIds", "application/vnd.ms-word.commentsIds+xml")
            | ("2018/08", "commentsExtensible", "application/vnd.ms-word.commentsExtensible+xml") => {
                Ok(Discard)
            }
            (_, "vbaProject", _) => Err(MACRO),
            _ => Err(UNKNOWN),
        };
    }
    if !matches!(base, R | STRICT_R) {
        return Err(UNKNOWN);
    }
    let (role, token) = match suffix {
        "officeDocument" => (Main, "wordprocessingml.document.main"),
        "header" => (Header, "wordprocessingml.header"),
        "footer" => (Footer, "wordprocessingml.footer"),
        "footnotes" => (Footnotes, "wordprocessingml.footnotes"),
        "endnotes" => (Endnotes, "wordprocessingml.endnotes"),
        "comments" => (Discard, "wordprocessingml.comments"),
        "extended-properties" => (Discard, "extended-properties"),
        "custom-properties" => (Discard, "custom-properties"),
        "styles" => (Style("styles"), "wordprocessingml.styles"),
        "settings" => (Style("settings"), "wordprocessingml.settings"),
        "webSettings" => (Style("webSettings"), "wordprocessingml.webSettings"),
        "fontTable" => (Style("fonts"), "wordprocessingml.fontTable"),
        "numbering" => (Style("numbering"), "wordprocessingml.numbering"),
        "theme" => (Style("theme"), "theme"),
        "image" | "chart" | "diagramData" | "diagramColors" | "diagramLayout"
        | "diagramQuickStyle" => return Err(DRAWING),
        "customXml" | "customXmlProps" => return Err(CUSTOM_XML),
        "oleObject" | "package" | "aFChunk" | "attachedTemplate" | "externalLink" => {
            return Err(EMBED);
        }
        _ => return Err(UNKNOWN),
    };
    if mime != format!("application/vnd.openxmlformats-officedocument.{token}+xml") {
        return Err(BAD);
    }
    Ok(role)
}

#[derive(Debug)]
pub(super) struct LinkInfo {
    pub role: Role,
    pub target: String,
    kind: String,
}
pub(super) type Links = BTreeMap<String, LinkInfo>;
pub(super) struct Package {
    pub parts: BTreeMap<String, Role>,
    pub comments: BTreeSet<i32>,
    pub files: Files,
    types: BTreeMap<String, String>,
    pub links: BTreeMap<String, Links>,
}

impl Package {
    pub fn read(data: &[u8], p: &Progress) -> Result<Self> {
        let mut files = unpack(data, p)?;
        let types = parse_types(&files)?;
        files.remove(TYPES);
        let mut parts = BTreeMap::new();
        let mut links = BTreeMap::new();
        let mut pending = vec![String::new()];
        while let Some(source) = pending.pop() {
            p.check()?;
            let rels = relationship_file(&source);
            let mut ids = Links::new();
            if let Some(bytes) = files.remove(&rels) {
                let doc = xml(&bytes)?;
                let root = doc.root_element();
                if !root.has_tag_name((REL, "Relationships")) {
                    return Err(BAD);
                }
                for item in root.children().filter(Node::is_element) {
                    if !item.has_tag_name((REL, "Relationship")) || item.has_children() {
                        return Err(BAD);
                    }
                    let id = item.attribute("Id").ok_or(BAD)?;
                    let kind = item.attribute("Type").ok_or(BAD)?;
                    let target = item
                        .attribute("Target")
                        .filter(|s| !s.is_empty())
                        .ok_or(BAD)?;
                    if !id.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                        || id.len() > 128
                        || !id
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
                        || ids.contains_key(id)
                    {
                        return Err(BAD);
                    }
                    let (role, name) = match item.attribute("TargetMode").unwrap_or("Internal") {
                        "External"
                            if kind
                                .strip_suffix("/hyperlink")
                                .is_some_and(|s| matches!(s, R | STRICT_R))
                                && !source.is_empty() =>
                        {
                            (Link, String::new())
                        }
                        "External" => return Err(EMBED),
                        "Internal" => {
                            let name = resolve(&source, target)?;
                            let role = classify(kind, types.get(&name).ok_or(BAD)?)?;
                            if source.is_empty() {
                                if !matches!(role, Main | Discard) {
                                    return Err(BAD);
                                }
                            } else if parts.get(&source) != Some(&Main) || role == Main {
                                return Err(UNKNOWN);
                            }
                            if let Some(old) = parts.insert(name.clone(), role) {
                                if old != role || !matches!(role, Header | Footer) {
                                    return Err(BAD);
                                }
                            } else {
                                pending.push(name.clone());
                            }
                            (role, name)
                        }
                        _ => return Err(BAD),
                    };
                    ids.insert(
                        id.into(),
                        LinkInfo {
                            role,
                            kind: kind.into(),
                            target: name,
                        },
                    );
                }
            }
            links.insert(source, ids);
        }
        if parts.values().filter(|r| **r == Main).count() != 1 || files.len() != parts.len() {
            return Err(UNKNOWN);
        }
        let mut comments = BTreeSet::new();
        let mut seen = BTreeSet::new();
        for (name, role) in &parts {
            let bytes = files.get(name).ok_or(BAD)?;
            if *role == Discard && !types[name].starts_with("image/") {
                let doc = xml(bytes)?;
                if types[name].ends_with(".wordprocessingml.comments+xml") {
                    let root = doc.root_element();
                    let ns = root.tag_name().namespace().ok_or(BAD)?;
                    if !matches!(ns, W | STRICT_W) || !root.has_tag_name((ns, "comments")) {
                        return Err(BAD);
                    }
                    for node in root.children().filter(Node::is_element) {
                        if !node.has_tag_name((ns, "comment")) || !comments.insert(story::id(node)?)
                        {
                            return Err(BAD);
                        }
                    }
                }
            }
            if !matches!(role, Header | Footer | Discard) && !seen.insert(&types[name]) {
                return Err(BAD);
            }
        }
        Ok(Self {
            comments,
            parts,
            files,
            types,
            links,
        })
    }

    pub fn pack(self, p: &Progress) -> Result<Vec<u8>> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let mut put = |name: &str, data: &[u8]| -> Result<()> {
            p.check()?;
            if data.len() as u64 > PART {
                return Err(LIMIT);
            }
            zip.start_file(name, SimpleFileOptions::default())
                .map_err(|_| BAD)?;
            zip.write_all(data).map_err(|_| BAD)
        };
        let mut ct =
            format!(r#"<Types xmlns="{CT}"><Default Extension="rels" ContentType="{REL_TYPE}"/>"#);
        for (name, role) in &self.parts {
            if *role == Discard {
                continue;
            }
            let mime = &self.types[name];
            ct.push_str(&format!(
                r#"<Override PartName="/{name}" ContentType="{mime}"/>"#
            ));
            put(name, &self.files[name])?;
        }
        ct.push_str("</Types>");
        put(TYPES, ct.as_bytes())?;
        for (source, links) in &self.links {
            if self.parts.get(source) == Some(&Discard) {
                continue;
            }
            let mut body = String::new();
            for (id, rel) in links {
                if matches!(rel.role, Discard | Link) {
                    continue;
                }
                let (kind, target) = (&rel.kind, &rel.target);
                body.push_str(&format!(
                    r#"<Relationship Id="{id}" Type="{kind}" Target="/{target}"/>"#
                ));
            }
            if !body.is_empty() {
                put(
                    &relationship_file(source),
                    format!(r#"<Relationships xmlns="{REL}">{body}</Relationships>"#).as_bytes(),
                )?;
            }
        }
        let bytes = zip.finish().map_err(|_| BAD)?.into_inner();
        if bytes.len() > PACKAGE {
            return Err(LIMIT);
        }
        Ok(bytes)
    }
}
