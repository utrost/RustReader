//! Offline lookup in tab-separated dictionaries and zipped StarDict dictionaries.
use crate::Result;
use std::io::{BufRead, BufReader, Read, Seek};
use zip::ZipArchive;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn word_key(s: &str) -> String {
    s.trim().to_lowercase()
}
pub fn lookup(mut file: std::fs::File, selection: &str) -> Result<String> {
    file.rewind().map_err(err)?;
    let word = word_key(selection.trim_matches(|c: char| !c.is_alphanumeric()));
    if word.is_empty() || word.len() > 512 {
        return Err("Select a word to look up.".into());
    }
    let mut magic = [0; 4];
    let n = file.read(&mut magic).map_err(err)?;
    file.rewind().map_err(err)?;
    let result = if n == 4 && magic == *b"PK\x03\x04" {
        stardict(file, &word)?
    } else {
        tab(file, &word)?
    };
    result.ok_or_else(|| {
        format!(
            "No definition for “{}” in this dictionary.",
            selection.trim()
        )
    })
}
fn tab(file: std::fs::File, word: &str) -> Result<Option<String>> {
    let mut r = BufReader::new(file);
    let mut line = String::new();
    let mut definitions = Vec::new();
    loop {
        line.clear();
        let n = (&mut r).take(1 << 20).read_line(&mut line).map_err(err)?;
        if n == 0 {
            break;
        }
        if n == 1 << 20 {
            return Err("Dictionary entry exceeds 1 MiB.".into());
        }
        if let Some((head, body)) = line
            .trim_start_matches('\u{feff}')
            .trim_end()
            .split_once('\t')
        {
            if word_key(head) == word {
                definitions.push(body.replace("\\n", "\n"));
                if definitions.len() == 32 {
                    break;
                }
            }
        }
    }
    Ok((!definitions.is_empty()).then(|| definitions.join("\n\n")))
}
fn member(zip: &mut ZipArchive<std::fs::File>, name: &str, max: u64) -> Result<Vec<u8>> {
    let entry = zip.by_name(name).map_err(err)?;
    let mut data = Vec::new();
    entry.take(max + 1).read_to_end(&mut data).map_err(err)?;
    if data.len() as u64 > max {
        return Err("Dictionary index exceeds supported size.".into());
    }
    Ok(data)
}
fn stardict(file: std::fs::File, word: &str) -> Result<Option<String>> {
    let mut zip = ZipArchive::new(file).map_err(err)?;
    let prefix = zip
        .file_names()
        .find_map(|s| s.strip_suffix(".ifo"))
        .ok_or("Choose a ZIP containing a StarDict .ifo, .idx and .dict or .dict.dz.")?
        .to_owned();
    let info =
        String::from_utf8(member(&mut zip, &format!("{prefix}.ifo"), 65536)?).map_err(err)?;
    if info.lines().any(|l| l == "idxoffsetbits=64") {
        return Err("64-bit StarDict indexes are unsupported.".into());
    }
    let types = info
        .lines()
        .find_map(|l| l.strip_prefix("sametypesequence="))
        .unwrap_or("");
    let idx = member(&mut zip, &format!("{prefix}.idx"), 128 << 20)?;
    let mut rest = &idx[..];
    while let Some(end) = rest.iter().position(|&b| b == 0) {
        let key = std::str::from_utf8(&rest[..end]).map_err(err)?;
        let pair = rest
            .get(end + 1..end + 9)
            .ok_or("Incomplete StarDict index.")?;
        rest = &rest[end + 9..];
        if word_key(key) != word {
            continue;
        }
        let offset = u32::from_be_bytes(pair[..4].try_into().unwrap()) as u64;
        let size = u32::from_be_bytes(pair[4..].try_into().unwrap()) as usize;
        if size > 1 << 20 {
            return Err("Definition exceeds 1 MiB.".into());
        }
        let name = format!("{prefix}.dict");
        let raw = zip.index_for_name(&name).is_some();
        let mut reader: Box<dyn Read> = if raw {
            Box::new(zip.by_name(&name).map_err(err)?)
        } else {
            Box::new(flate2::read::MultiGzDecoder::new(
                zip.by_name(&format!("{name}.dz")).map_err(err)?,
            ))
        };
        if std::io::copy(&mut reader.by_ref().take(offset), &mut std::io::sink()).map_err(err)?
            != offset
        {
            return Err("Incomplete dictionary.".into());
        }
        let mut data = vec![0; size];
        reader.read_exact(&mut data).map_err(err)?;
        return decode(&data, types).map(Some);
    }
    Ok(None)
}
fn decode(mut data: &[u8], types: &str) -> Result<String> {
    let mut out = Vec::new();
    let mut kinds = types.bytes().peekable();
    while !data.is_empty() {
        let kind = if types.is_empty() {
            let k = data[0];
            data = &data[1..];
            k
        } else {
            kinds.next().ok_or("Invalid dictionary type sequence.")?
        };
        let last = !types.is_empty() && kinds.peek().is_none();
        let (field, remaining) = if last {
            (data, &[][..])
        } else if kind.is_ascii_lowercase() {
            let end = data
                .iter()
                .position(|&b| b == 0)
                .ok_or("Invalid StarDict text.")?;
            (&data[..end], &data[end + 1..])
        } else {
            let n = u32::from_be_bytes(
                data.get(..4)
                    .ok_or("Incomplete StarDict field.")?
                    .try_into()
                    .unwrap(),
            ) as usize;
            (
                data.get(4..4 + n).ok_or("Incomplete StarDict field.")?,
                &data[4 + n..],
            )
        };
        if kind.is_ascii_lowercase() {
            out.push(
                std::str::from_utf8(field)
                    .map_err(err)?
                    .trim_end_matches('\0'),
            );
        }
        data = remaining;
    }
    if out.is_empty() {
        return Err("This entry has no text definition.".into());
    }
    Ok(out.join("\n"))
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn offline_bilingual() {
        let mut f = tempfile::tempfile().unwrap();
        f.write_all("tree\ta woody plant\nBäume\tPlural von Baum\n".as_bytes())
            .unwrap();
        f.rewind().unwrap();
        assert_eq!(
            lookup(f.try_clone().unwrap(), "“BÄUME”").unwrap(),
            "Plural von Baum"
        );
        f.rewind().unwrap();
        assert_eq!(lookup(f, "tree").unwrap(), "a woody plant");
    }
}

#[test]
fn lookup_reads_an_offset_from_a_compressed_stardict() {
    use std::io::Write;
    let mut file = tempfile::tempfile().unwrap();
    let mut zip = zip::ZipWriter::new(&mut file);
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("words/de.ifo", options).unwrap();
    zip.write_all(b"StarDict's dict ifo file\nversion=2.4.2\nsametypesequence=m\n")
        .unwrap();
    zip.start_file("words/de.idx", options).unwrap();
    let definition = "Plural von Baum";
    zip.write_all("Bäume\0".as_bytes()).unwrap();
    zip.write_all(&4u32.to_be_bytes()).unwrap();
    zip.write_all(&(definition.len() as u32).to_be_bytes())
        .unwrap();
    zip.start_file("words/de.dict.dz", options).unwrap();
    let mut gz = flate2::write::GzEncoder::new(&mut zip, Default::default());
    gz.write_all(b"skip").unwrap();
    gz.write_all(definition.as_bytes()).unwrap();
    gz.finish().unwrap();
    zip.finish().unwrap();
    assert_eq!(lookup(file, "BÄUME!").unwrap(), definition);
}
