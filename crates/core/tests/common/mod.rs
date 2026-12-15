use anyhow::Result;
use std::{fs, io::Write, path::Path};
pub fn preview_assets(dir: &Path, invalid: bool) -> Result<()> {
    fs::create_dir_all(dir)?;
    let mut data = vec![0u8; 1536];
    for (offset, pointer) in [
        (0x50, 128),
        (0x58, 128),
        (128, 152),
        (152, 168),
        (176, 208),
        (208, 224),
        (248, 368),
        (280, 448),
        (416, 512),
    ] {
        data[offset..offset + 8].copy_from_slice(&(0x50000000u64 + pointer).to_le_bytes());
    }
    for (offset, pointer) in [(384, 0), (464, 80)] {
        data[offset..offset + 8].copy_from_slice(&(0x60000000u64 + pointer).to_le_bytes());
    }
    for (o, v) in [
        (136, 1),
        (184, 1),
        (376, 20),
        (392, 3),
        (456, 3),
        (512, 65),
        (520, 6),
        (523, 5),
        (1106, 1),
        (1108, 2),
    ] {
        data[o] = v;
    }
    for (i, f) in [0f32, 0., 0., 0., 0., 1., 0., 0., 1., 0., 0., 0., 1., 0., 1.]
        .into_iter()
        .enumerate()
    {
        data[1024 + 4 * i..1028 + 4 * i].copy_from_slice(&f.to_le_bytes());
    }

    if invalid {
        data[1108] = 4;
    }
    write(dir.join("sample.ydr"), 165, 26, &data)?;
    let mut tex = [0u8; 1024];
    for (offset, addr) in [
        (48, 0x50000100u64),
        (256, 0x50000120),
        (328, 0x500001d0),
        (400, 0x60000000),
    ] {
        tex[offset..offset + 8].copy_from_slice(&addr.to_le_bytes());
    }
    tex[56] = 1;
    tex[368..376].copy_from_slice(&[16, 0, 16, 0, 1, 0, 16, 0]);
    tex[376..380].copy_from_slice(b"DXT5");
    tex[381] = 2;
    tex[464..471].copy_from_slice(b"diffuse");
    for block in tex[512..].as_chunks_mut::<16>().0 {
        block[0] = 255;
        block[9] = 248;
    }
    write(dir.join("sample.ytd"), 13, 27, &tex)
}
fn write(path: std::path::PathBuf, version: u32, pages: u32, data: &[u8]) -> Result<()> {
    let mut header = b"RSC7".to_vec();
    for v in [version, 1 << pages, 1 << 27] {
        header.extend(v.to_le_bytes());
    }
    let mut writer = flate2::write::DeflateEncoder::new(header, flate2::Compression::fast());
    writer.write_all(data)?;
    fs::write(path, writer.finish()?)?;
    Ok(())
}
