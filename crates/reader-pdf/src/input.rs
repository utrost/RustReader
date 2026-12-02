use otf_pdf_syntax::{Source, SourceError};
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    sync::Arc,
};

// Always read by absolute position. Android may lend the same open-file
// description to its platform renderer while a search is reading the file.
pub(crate) struct Input {
    file: File,
    pub length: u64,
}

impl Input {
    pub fn new(file: File) -> io::Result<Arc<Self>> {
        let length = file.metadata()?.len();
        Ok(Arc::new(Self { file, length }))
    }

    fn read(&self, position: u64, buf: &mut [u8]) -> io::Result<usize> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileExt;
            self.file.read_at(buf, position)
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::FileExt;
            self.file.seek_read(buf, position)
        }
    }

    pub fn cursor(self: &Arc<Self>) -> Cursor {
        Cursor {
            source: Arc::clone(self),
            pos: 0,
        }
    }
}

impl Source for Input {
    fn len(&self) -> u64 {
        self.length
    }

    fn read_at(&self, pos: u64, buf: &mut [u8]) -> Result<usize, SourceError> {
        let n = self.length.saturating_sub(pos).min(buf.len() as u64) as usize;
        let mut read = 0;
        while read < n {
            match self.read(pos + read as u64, &mut buf[read..n]) {
                Ok(0) => break,
                Ok(count) => read += count,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(SourceError::new(e.to_string())),
            }
        }
        Ok(read)
    }
}

pub(crate) struct Cursor {
    source: Arc<Input>,
    pos: u64,
}

impl Read for Cursor {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.source.read(self.pos, buf)?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for Cursor {
    fn seek(&mut self, dest: SeekFrom) -> io::Result<u64> {
        self.pos = match dest {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => self.pos.checked_add_signed(n),
            SeekFrom::End(n) => self.source.length.checked_add_signed(n),
        }
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Invalid PDF offset"))?;
        Ok(self.pos)
    }
}
