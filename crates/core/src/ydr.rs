use flate2::read::DeflateDecoder;
use std::{
    fs::File,
    io::{self, BufReader, Read},
    path::Path,
};

pub fn has_embedded_textures(path: &Path) -> io::Result<bool> {
    use std::{
        collections::HashMap,
        sync::{LazyLock, Mutex},
    };
    type Cache = HashMap<std::path::PathBuf, (std::time::SystemTime, u64, bool)>;
    static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Default::default);
    let meta = path.metadata()?;
    let Ok(time) = meta.modified() else {
        return inspect(BufReader::new(File::open(path)?));
    };
    if let Some(&(mtime, len, value)) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).get(path)
        && mtime == time
        && len == meta.len()
    {
        return Ok(value);
    }
    let value = inspect(BufReader::new(File::open(path)?))?;
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if cache.len() >= 4096 {
        cache.clear();
    }
    cache.insert(path.to_owned(), (time, meta.len(), value));
    Ok(value)
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Unsupported or invalid YDR texture data",
    )
}

fn inspect(mut input: impl Read) -> io::Result<bool> {
    let mut header = [0; 16];
    input.read_exact(&mut header)?;
    let version = u32::from_le_bytes(header[4..8].try_into().unwrap());
    if &header[..4] != b"RSC7" || !matches!(version, 159 | 165) {
        return Err(invalid());
    }

    // RSC7 page flags describe the system block before the graphics block.
    let size = page_size(u32::from_le_bytes(header[8..12].try_into().unwrap()));
    if !(24..=32 * 1024 * 1024).contains(&size) {
        return Err(invalid());
    }
    let mut system = vec![0; size as usize];
    DeflateDecoder::new(input).read_exact(&mut system)?;
    Ok(!texture_offsets(&system, true)?.is_empty())
}

pub(crate) fn page_size(flags: u32) -> u64 {
    let page_fields = [
        (27, 1),
        (26, 1),
        (25, 1),
        (24, 1),
        (17, 127),
        (11, 63),
        (7, 15),
        (5, 3),
        (4, 1),
    ];
    let pages: u64 = page_fields
        .iter()
        .enumerate()
        .map(|(index, (shift, mask))| u64::from((flags >> shift) & mask) << index)
        .sum();
    pages * (512 << (flags & 15))
}

pub(crate) fn texture_offsets(system: &[u8], drawable: bool) -> io::Result<Vec<usize>> {
    // Drawable -> shader group -> embedded texture dictionary -> texture pointer list.
    let pointer = |offset: usize| -> io::Result<Option<usize>> {
        let bytes = system
            .get(offset..offset.checked_add(8).ok_or_else(invalid)?)
            .ok_or_else(invalid)?;
        let address = u64::from_le_bytes(bytes.try_into().unwrap());
        if address == 0 {
            return Ok(None);
        }
        let offset = address
            .checked_sub(0x5000_0000)
            .filter(|offset| *offset < system.len() as u64)
            .ok_or_else(invalid)?;
        Ok(Some(offset as usize))
    };
    let dictionary = if drawable {
        let Some(shaders) = pointer(0x10)? else {
            return Ok(Vec::new());
        };
        let Some(dictionary) = pointer(shaders.checked_add(8).ok_or_else(invalid)?)? else {
            return Ok(Vec::new());
        };
        dictionary
    } else {
        0
    };
    let count_bytes = system
        .get(
            dictionary.checked_add(0x38).ok_or_else(invalid)?
                ..dictionary.checked_add(0x3a).ok_or_else(invalid)?,
        )
        .ok_or_else(invalid)?;
    let count = u16::from_le_bytes(count_bytes.try_into().unwrap()) as usize;
    if count == 0 {
        return Ok(Vec::new());
    }
    let textures =
        pointer(dictionary.checked_add(0x30).ok_or_else(invalid)?)?.ok_or_else(invalid)?;
    (0..count)
        .map(|index| {
            pointer(
                textures
                    .checked_add(index.checked_mul(8).ok_or_else(invalid)?)
                    .ok_or_else(invalid)?,
            )?
            .ok_or_else(invalid)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::DeflateEncoder};
    use std::io::Write;

    #[test]
    fn checks_drawable_dictionary_and_rejects_invalid_pointers() {
        let mut system = [0; 512];
        let resource = |system: &[u8]| {
            let mut header = b"RSC7".to_vec();
            header.extend(165u32.to_le_bytes());
            header.extend((1u32 << 27).to_le_bytes());
            header.extend(0u32.to_le_bytes());
            let mut writer = DeflateEncoder::new(header, Compression::fast());
            writer.write_all(system).unwrap();
            writer.finish().unwrap()
        };
        let set_ptr = |system: &mut [u8], offset: usize, value: u64| {
            system[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
        };
        set_ptr(&mut system, 0x10, 0x5000_0040);
        assert!(!inspect(resource(&system).as_slice()).unwrap());
        set_ptr(&mut system, 0x48, 0x5000_0080);
        assert!(!inspect(resource(&system).as_slice()).unwrap());
        system[0xb8] = 1;
        set_ptr(&mut system, 0xb0, 0x5000_0100);
        assert!(inspect(resource(&system).as_slice()).is_err());
        set_ptr(&mut system, 0x100, 0x5000_0180);
        assert!(inspect(resource(&system).as_slice()).unwrap());
    }
}
