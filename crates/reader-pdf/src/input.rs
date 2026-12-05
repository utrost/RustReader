use otf_pdf_syntax::{Source, SourceError};
use std::{
    collections::VecDeque,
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

    fn fill(&self, position: u64, buf: &mut [u8]) -> io::Result<()> {
        let mut read = 0;
        while read < buf.len() {
            match self.read(position + read as u64, &mut buf[read..]) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "PDF ended before the requested offset",
                    ))
                }
                Ok(n) => read += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    pub fn cursor(self: &Arc<Self>) -> Cursor {
        Cursor {
            source: Arc::clone(self),
            pos: 0,
            blocks: VecDeque::new(),
        }
    }
}

impl Source for Input {
    fn len(&self) -> u64 {
        self.length
    }

    fn read_at(&self, pos: u64, buf: &mut [u8]) -> Result<usize, SourceError> {
        let n = self.length.saturating_sub(pos).min(buf.len() as u64) as usize;
        self.fill(pos, &mut buf[..n])
            .map_err(|e| SourceError::new(e.to_string()))?;
        Ok(n)
    }
}

// PDFium seeks to an absolute offset before *every* read. A standard BufReader
// discards its buffer on these seeks even when two objects share the same block.
const BLOCK_SIZE: usize = 64 * 1024;
const BLOCKS: usize = 8;
struct Block {
    start: u64,
    data: Vec<u8>,
}
pub(crate) struct Cursor {
    source: Arc<Input>,
    pos: u64,
    blocks: VecDeque<Block>,
}

impl Cursor {
    fn block(&mut self, start: u64) -> io::Result<&[u8]> {
        if let Some(index) = self.blocks.iter().position(|b| b.start == start) {
            if index > 0 {
                let hit = self.blocks.remove(index).unwrap();
                self.blocks.push_front(hit);
            }
        } else {
            let mut data = if self.blocks.len() == BLOCKS {
                self.blocks.pop_back().unwrap().data
            } else {
                Vec::new()
            };
            let size = self
                .source
                .length
                .saturating_sub(start)
                .min(BLOCK_SIZE as u64) as usize;
            data.resize(size, 0);
            self.source.fill(start, &mut data)?;
            self.blocks.push_front(Block { start, data });
        }
        Ok(&self.blocks[0].data)
    }
}

impl Read for Cursor {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let size = self
            .source
            .length
            .saturating_sub(self.pos)
            .min(buf.len() as u64) as usize;
        let mut written = 0;
        if size >= BLOCK_SIZE {
            self.source.fill(self.pos, &mut buf[..size])?;
        } else {
            while written < size {
                let position = self.pos + written as u64;
                let offset = (position % BLOCK_SIZE as u64) as usize;
                let block = self.block(position - offset as u64)?;
                let len = (block.len() - offset).min(size - written);
                buf[written..written + len].copy_from_slice(&block[offset..offset + len]);
                written += len;
            }
        }
        self.pos += size as u64;
        Ok(size)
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn random_reads_across_windows_and_eof_keep_the_source_descriptor_position() {
        let mut fixture = tempfile::tempfile().unwrap();
        let data: Vec<u8> = (0..BLOCK_SIZE * 11 + 23)
            .map(|i| (i.wrapping_mul(31) / 251) as u8)
            .collect();
        fixture.write_all(&data).unwrap();
        fixture.seek(SeekFrom::Start(123)).unwrap();
        let source = Input::new(fixture.try_clone().unwrap()).unwrap();
        let mut reader = source.cursor();
        for start in [
            BLOCK_SIZE - 12,
            BLOCK_SIZE * 9 + 17,
            30,
            BLOCK_SIZE * 3,
            BLOCK_SIZE - 5,
        ] {
            reader.seek(SeekFrom::Start(start as u64)).unwrap();
            let mut dst = [0; 45];
            reader.read_exact(&mut dst).unwrap();
            assert_eq!(&dst, data[start..start + 45].as_ref());
        }
        reader.seek(SeekFrom::Start(77)).unwrap();
        let mut large = vec![0; 2 * BLOCK_SIZE];
        reader.read_exact(&mut large).unwrap();
        assert_eq!(large, data[77..77 + 2 * BLOCK_SIZE]);
        reader.seek(SeekFrom::End(-2)).unwrap();
        let mut tail = Vec::new();
        reader.read_to_end(&mut tail).unwrap();
        assert_eq!(tail, data[data.len() - 2..]);
        assert!(reader.blocks.len() <= BLOCKS);
        #[cfg(unix)]
        assert_eq!(fixture.stream_position().unwrap(), 123);
    }
}
