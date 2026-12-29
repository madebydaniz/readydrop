use super::{
    Format, Options, Progress, Protection, Secret,
    plan::{Entry, Plan, problem, supported},
};
use crate::{i18n::tr, identity::Identity};
use serde::{Deserialize, Serialize};
use sevenz_rust2::{
    ArchiveEntry, ArchiveWriter, EncoderConfiguration, EncoderMethod,
    encoder_options::{AesEncoderOptions, Lzma2Options},
};
use std::{
    fs::{self, File},
    io::{self, BufReader, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};
use tempfile::NamedTempFile;
use zip::{AesMode, CompressionMethod, ZipWriter, write::SimpleFileOptions};

#[derive(Clone, Serialize, Deserialize)]
pub struct Partial {
    #[serde(with = "crate::path_serde::single")]
    path: PathBuf,
    pub(super) id: Identity,
}
impl Partial {
    pub(crate) fn track(file: &NamedTempFile) -> io::Result<Self> {
        Ok(Self {
            path: file.path().into(),
            id: Identity::of(file.as_file())?,
        })
    }
    fn owned(&self) -> bool {
        self.path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|s| s.starts_with(".readydrop-") && s.ends_with(".part"))
            && Identity::at(&self.path).is_ok_and(|(id, m)| id == self.id && m.is_file())
    }
    pub fn clean(&self) {
        if self.owned() {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub(super) struct Staging {
    temp: Option<NamedTempFile>,
    pub partial: Partial,
}
impl Staging {
    pub fn new(output: &Path) -> io::Result<Self> {
        if output.try_exists()? {
            return Err(io::Error::other(tr("arc-exists")));
        }
        let mut temp = tempfile::Builder::new()
            .prefix(".readydrop-")
            .suffix(".part")
            .tempfile_in(output.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        let partial = Partial::track(&temp)?;
        temp.disable_cleanup(true);
        Ok(Self {
            temp: Some(temp),
            partial,
        })
    }
}
impl Drop for Staging {
    fn drop(&mut self) {
        drop(self.temp.take());
        self.partial.clean();
    }
}

pub(super) struct Job {
    pub plan: std::sync::Arc<Plan>,
    pub options: Options,
    pub output: PathBuf,
    pub secret: Option<Secret>,
    pub progress: Progress,
}

struct Reader<'a> {
    input: BufReader<File>,
    progress: &'a Progress,
    entry: &'a Entry,
    remaining: u64,
}

impl Read for Reader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.progress.check()?;
        let n = self.input.read(buf)?;
        if n > 0 {
            self.remaining = self
                .remaining
                .checked_sub(n as u64)
                .ok_or_else(|| io::Error::other(tr("arc-changed")))?;
            self.progress.bytes.fetch_add(n as u64, Ordering::Relaxed);
        } else if !buf.is_empty()
            && (self.remaining != 0
                || self.input.get_ref().metadata()?.modified()? != self.entry.modified)
        {
            return Err(io::Error::other(tr("arc-changed")));
        }
        Ok(n)
    }
}

impl Entry {
    fn zip_options<'a>(
        &self,
        options: zip::write::FileOptions<'a, 'static, ()>,
        zone: &jiff::tz::TimeZone,
    ) -> io::Result<zip::write::FullFileOptions<'a, 'static>> {
        let stamp = jiff::Timestamp::try_from(self.modified).map_err(io::Error::other)?;
        let local = stamp.to_zoned(zone.clone());
        // DOS readers expect local wall time. The extended field carries absolute UTC seconds.
        let dos = zip::DateTime::from_date_and_time(
            local.year() as u16,
            local.month() as u8,
            local.day() as u8,
            local.hour() as u8,
            local.minute() as u8,
            local.second() as u8,
        );
        let mut options = options.last_modified_time(dos.unwrap_or_default());
        #[cfg(unix)]
        {
            options = options.unix_permissions(self.attributes >> 16);
        }
        #[cfg(windows)]
        {
            options = options
                .system(zip::System::Dos)
                .external_attributes(self.attributes);
        }
        if let Ok(seconds) = u32::try_from(stamp.as_second()) {
            Ok(options.with_extended_timestamp(Some(seconds), None, None)?)
        } else {
            Ok(options.into_full_options())
        }
    }

    fn reader<'a>(&'a self, progress: &'a Progress) -> io::Result<Option<Reader<'a>>> {
        progress.check()?;
        let changed = || io::Error::other(tr("arc-changed"));
        let (id, meta) = Identity::at(&self.source)?;
        if self.id != id || !supported(&meta) || meta.is_dir() != self.directory {
            return Err(changed());
        }
        if self.directory {
            return Ok(None);
        }
        let file = File::open(&self.source)?;
        if Identity::of(&file)? != self.id
            || meta.len() != self.bytes
            || meta.modified()? != self.modified
        {
            return Err(changed());
        }
        Ok(Some(Reader {
            input: BufReader::with_capacity(64 * 1024, file),
            progress,
            entry: self,
            remaining: self.bytes,
        }))
    }
}

impl Job {
    pub fn run_guarded(self, stage: Staging) -> Result<u64, String> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.run(stage)))
            .unwrap_or_else(|_| Err(tr("arc-failed")))
    }

    pub fn run(self, mut staging: Staging) -> Result<u64, String> {
        #[cfg(test)]
        self.progress.writer_starts.fetch_add(1, Ordering::SeqCst);
        self.progress.check().map_err(|e| e.to_string())?;
        self.plan.validate(&self.options)?;
        if self.options.protection != Protection::Off
            && self.secret.as_ref().is_none_or(|s| s.is_empty())
        {
            return Err(tr("arc-empty-password"));
        }
        let file = staging.temp.as_mut().unwrap().as_file_mut();
        match self.options.format {
            Format::Zip => self.zip(file),
            Format::SevenZip => self.seven(file),
        }?;
        file.sync_all().map_err(|e| e.to_string())?;
        let size = file.metadata().map_err(|e| e.to_string())?.len();
        self.progress.check().map_err(|e| e.to_string())?;
        if !staging.partial.owned() {
            return Err(tr("arc-changed"));
        }
        staging
            .temp
            .take()
            .unwrap()
            .persist_noclobber(&self.output)
            .map_err(|e| problem(&self.output, e.error))?;
        Ok(size)
    }

    fn zip(&self, file: &mut File) -> Result<(), String> {
        let mut writer = ZipWriter::new(file);
        let zone = jiff::tz::TimeZone::system();
        let mut opts = SimpleFileOptions::default();
        opts = match self.options.compression.level() {
            None => opts.compression_method(CompressionMethod::Stored),
            Some(level) => opts
                .compression_method(CompressionMethod::Deflated)
                .compression_level(Some(level.into())),
        };
        if let Some(password) = &self.secret {
            opts = opts.with_aes_encryption(AesMode::Aes256, password);
        }
        for entry in &self.plan.entries {
            let mut append = || -> io::Result<()> {
                if let Some(mut input) = entry.reader(&self.progress)? {
                    // Reserve ZIP64 before writing, including room for deflate expansion and AES.
                    writer.start_file(
                        &entry.name,
                        entry
                            .zip_options(opts, &zone)?
                            .large_file(entry.bytes >= 4_000_000_000),
                    )?;
                    io::copy(&mut input, &mut writer)?;
                } else {
                    writer.add_directory(
                        entry.name.clone(),
                        entry.zip_options(SimpleFileOptions::default(), &zone)?,
                    )?;
                }
                Ok(())
            };
            append().map_err(|e| problem(&entry.source, e))?;
            self.progress.files.fetch_add(1, Ordering::Relaxed);
        }
        writer
            .finish()
            .map_err(|e| e.to_string())?
            .flush()
            .map_err(|e| e.to_string())
    }

    fn seven(&self, file: &mut File) -> Result<(), String> {
        let mut writer = ArchiveWriter::new(file).map_err(|e| e.to_string())?;
        writer.set_encrypt_header(self.options.encrypt_names && self.secret.is_some());
        let aes = self
            .secret
            .as_ref()
            .map(|s| AesEncoderOptions::new(s.as_str().into()));
        let methods = |bytes: u64| {
            let mut list = Vec::<EncoderConfiguration>::new();
            if let Some(base) = &aes {
                // One KDF per archive, separate random IVs for each stream and the header.
                let mut encryption = AesEncoderOptions::new(base.password.clone());
                encryption.salt = base.salt;
                encryption.num_cycles_power = 19;
                list.push(encryption.into());
            }
            if let Some(level) = self.options.compression.level() {
                let mut lzma = Lzma2Options::from_level(level);
                let limit = match level {
                    1 => 1 << 20,
                    6 => 8 << 20,
                    _ => 16 << 20,
                };
                // sevenz-rust2 rounds arbitrary LZMA2 dictionary sizes down in the header.
                // Use an exact size so every encoded match fits the decoder's window.
                lzma.set_dictionary_size((bytes.min(limit) as u32).next_power_of_two());
                lzma.set_cancellation(self.progress.cancel.clone());
                list.push(lzma.into());
            } else {
                list.push(EncoderMethod::COPY.into());
            }
            list
        };
        for entry in &self.plan.entries {
            let reader = entry
                .reader(&self.progress)
                .map_err(|e| problem(&entry.source, e))?;
            let mut item = if entry.directory {
                ArchiveEntry::new_directory(&entry.name)
            } else {
                writer.set_content_methods(methods(entry.bytes));
                ArchiveEntry::new_file(&entry.name)
            };
            item.last_modified_date = entry
                .modified
                .try_into()
                .map_err(|_| problem(&entry.source, tr("arc-unsupported")))?;
            item.has_last_modified_date = true;
            item.windows_attributes = entry.attributes;
            item.has_windows_attributes = true;
            writer
                .push_archive_entry(item, reader)
                .map_err(|e| problem(&entry.source, e))?;
            self.progress.files.fetch_add(1, Ordering::Relaxed);
        }
        self.progress.check().map_err(|e| e.to_string())?;
        writer.set_content_methods(methods(0));
        writer
            .finish()
            .map_err(|e| e.to_string())?
            .flush()
            .map_err(|e| e.to_string())
    }
}

#[test]
fn cancel_or_short_read_stops_an_active_stream() {
    use crate::{Shelf, archive::plan};
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input");
    fs::write(&input, vec![1; 128 * 1024]).unwrap();
    let mut shelf = Shelf::default();
    shelf.add(std::slice::from_ref(&input));
    shelf.apply_scan(shelf.scan()());
    let progress = Progress::default();
    let plan = plan::prepare(
        &mut shelf.batch(),
        &Default::default(),
        &mut Default::default(),
        &dir.path().join("file.zip"),
        &progress,
    )
    .unwrap();
    let entry = &plan.entries[0];
    let mut reader = entry.reader(&progress).unwrap().unwrap();
    let mut block = [0; 1024];
    reader.read_exact(&mut block).unwrap();
    progress.cancel();
    assert!(reader.read(&mut block).is_err());
    assert_eq!(progress.bytes.load(Ordering::Relaxed), 1024);
    let next = Progress::default();
    let mut reader = entry.reader(&next).unwrap().unwrap();
    reader.read_exact(&mut block).unwrap();
    fs::File::create(input).unwrap().set_len(0).unwrap();
    assert!(io::copy(&mut reader, &mut io::sink()).is_err());
}
