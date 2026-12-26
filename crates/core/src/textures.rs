use crate::{WeaponPackProject, asset_name, ydr};
use anyhow::{Context, Result, ensure};
use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use std::{
    fs,
    io::{BufReader, Read, Write},
    path::Path,
};

#[derive(Clone, Debug)]
pub struct TextureInfo {
    pub index: usize,
    pub name: String,
    pub width: u16,
    pub height: u16,
    pub levels: u8,
    pub can_reduce: bool,
    pub format: String,
    pub can_convert: bool,
    pub can_generate_mips: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum TextureCompression {
    #[default]
    Keep,
    Dxt1,
    Dxt5,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureLimits {
    pub main: u16,
    pub specular: u16,
    pub normal: u16,
}

impl Default for TextureLimits {
    fn default() -> Self {
        Self {
            main: 1024,
            specular: 128,
            normal: 128,
        }
    }
}

impl TextureLimits {
    fn target(self, name: &str) -> (u16, texpresso::Format) {
        let lower = name.to_ascii_lowercase();
        let stem = lower.strip_suffix(".dds").unwrap_or(&lower);
        for token in stem.rsplit(|c: char| !c.is_ascii_alphanumeric()) {
            match token {
                "s" | "sp" | "spec" | "specular" | "specmap" | "specularmap" => {
                    return (self.specular, texpresso::Format::Bc1);
                }
                "n" | "nm" | "nrm" | "norm" | "normal" | "normalmap" | "bump" | "bumpmap" => {
                    return (self.normal, texpresso::Format::Bc1);
                }
                "d" | "diff" | "diffuse" | "albedo" | "basecolor" => break,
                _ => {}
            }
        }
        (self.main, texpresso::Format::Bc3)
    }
}

impl TextureInfo {
    fn halves_to_fit(&self, limit: u16) -> u8 {
        let limit = limit.max(1);
        let mut halves = 0;
        while self.width.max(self.height) >> halves > limit {
            halves += 1;
        }
        halves
    }

    pub fn max_halves(&self) -> u8 {
        self.width.max(self.height).max(1).ilog2() as u8
    }

    pub fn size_at(&self, halves: u8) -> (u16, u16) {
        let shift = halves.min(self.max_halves());
        ((self.width >> shift).max(1), (self.height >> shift).max(1))
    }
}

fn halve_rgba(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let mut out = vec![0; nw * nh * 4];
    if w == nw * 2 && h == nh * 2 {
        let row_bytes = nw * 4;
        let process_row = |(y, out_row): (usize, &mut [u8])| {
            let r0 = &rgba[(y * 2) * w * 4..];
            let r1 = &rgba[(y * 2 + 1) * w * 4..];
            for x in 0..nw {
                let i0 = x * 8;
                let o = x * 4;
                for c in 0..4 {
                    let sum = r0[i0 + c] as u16
                        + r0[i0 + 4 + c] as u16
                        + r1[i0 + c] as u16
                        + r1[i0 + 4 + c] as u16;
                    out_row[o + c] = ((sum + 2) >> 2) as u8;
                }
            }
        };
        if nw * nh >= 16384 {
            use rayon::prelude::*;
            out.par_chunks_mut(row_bytes)
                .enumerate()
                .for_each(process_row);
        } else {
            out.chunks_mut(row_bytes).enumerate().for_each(process_row);
        }
        return out;
    }
    for y in 0..nh {
        for x in 0..nw {
            let mut sum = [0u16; 4];
            let mut count = 0;
            for row in y * h / nh..(y + 1) * h / nh {
                for col in x * w / nw..(x + 1) * w / nw {
                    let i = (row * w + col) * 4;
                    for c in 0..4 {
                        sum[c] += rgba[i + c] as u16;
                    }
                    count += 1;
                }
            }
            for c in 0..4 {
                out[(y * nw + x) * 4 + c] = ((sum[c] + count / 2) / count) as u8;
            }
        }
    }
    out
}

fn block_format(format: &str) -> Option<texpresso::Format> {
    use texpresso::Format;
    match format {
        "DXT1" => Some(Format::Bc1),
        "DXT3" => Some(Format::Bc2),
        "DXT5" => Some(Format::Bc3),
        "ATI1" => Some(Format::Bc4),
        "ATI2" => Some(Format::Bc5),
        _ => None,
    }
}

pub struct ResizeSession {
    asset: String,
    resource: Resource,
    signature: u64,
}
impl ResizeSession {
    pub fn before(&self, index: usize) -> Result<crate::PixelsPreview> {
        self.resource.thumbnail(index)
    }
    pub fn preview(
        &self,
        index: usize,
        halves: u8,
        compression: TextureCompression,
    ) -> Result<(TextureResize, crate::PixelsPreview)> {
        let plan = self.resource.prepare_resize(
            &self.asset,
            index,
            halves,
            compression,
            self.signature,
        )?;
        let mut info = plan.info.clone();
        info.width = u16::from_le_bytes(read(&plan.metadata, 0)?);
        info.height = u16::from_le_bytes(read(&plan.metadata, 2)?);
        info.format = String::from_utf8_lossy(&plan.metadata[8..12]).into_owned();
        let stride = u16::from_le_bytes(read(&plan.metadata, 6)?) as usize;
        let after = decode_surface(&info, stride, &plan.pixels, 512)?;
        Ok((plan, after))
    }
}

pub struct TextureResize {
    asset: String,
    signature: u64,
    offset: usize,
    start: usize,
    capacity: usize,
    metadata: [u8; 14],
    pixels: Vec<u8>,
    pub info: TextureInfo,
}

impl TextureResize {
    fn patch(&self, r: &mut Resource) {
        r.data[self.offset..self.offset + 14].copy_from_slice(&self.metadata);
        let dest = &mut r.data[self.start..self.start + self.capacity];
        dest[..self.pixels.len()].copy_from_slice(&self.pixels);
        dest[self.pixels.len()..].fill(0);
    }
}

impl Resource {
    fn graphics_end(&self, texture: &Texture) -> usize {
        self.textures
            .iter()
            .filter(|other| other.graphics > texture.graphics)
            .map(|other| self.system + other.graphics)
            .fold(self.data.len(), usize::min)
    }

    fn ensure_exclusive_storage(&self, texture: &Texture, bytes: usize) -> Result<()> {
        let start = texture.graphics;
        ensure!(
            self.system + start + bytes <= self.data.len(),
            "Texture pixels extend past the graphics block"
        );
        // Even a resize that only rewrites the top level must reject shared mip chains.
        let end = start + bytes.max(texture.storage_len());
        ensure!(
            !self.textures.iter().any(|other| {
                other.info.index != texture.info.index
                    && other.graphics < end
                    && (other.graphics >= start || other.graphics + other.storage_len() > start)
            }),
            "This texture shares pixel storage with another texture"
        );
        Ok(())
    }

    // Only relocate known, disjoint BC surfaces. Preserve unfamiliar layouts byte for byte.
    fn compact_dictionary(&mut self) -> Result<()> {
        if u32::from_le_bytes(read(&self.header, 4)?) != 13 || self.textures.is_empty() {
            return Ok(());
        }
        let mut ranges = Vec::new();
        for t in &self.textures {
            let meta = &self.data[..self.system];
            let offset = t.offset;
            let w = u16::from_le_bytes(read(meta, offset + 0x50)?) as usize;
            let h = u16::from_le_bytes(read(meta, offset + 0x52)?) as usize;
            let levels = meta[offset + 0x5d];
            let Some(codec) = block_format(&String::from_utf8_lossy(
                &meta[offset + 0x58..offset + 0x5c],
            )) else {
                return Ok(());
            };
            if !w.is_power_of_two()
                || !h.is_power_of_two()
                || !(1..=16).contains(&levels)
                || w.min(h) >> (levels - 1) < 4
                || read::<2>(meta, offset + 0x54)? != [1, 0]
                || u16::from_le_bytes(read(meta, offset + 0x56)?) as usize
                    != w * codec.block_size() / 16
            {
                return Ok(());
            }
            let length: usize = (0..levels)
                .map(|l| codec.compressed_size(w >> l, h >> l))
                .sum();
            ranges.push((t.graphics, length, offset));
        }
        ranges.sort_unstable();
        let gfx = &self.data[self.system..];
        let mut end = 0;
        let mut used = 0usize;
        for &(start, len, _) in &ranges {
            if start < used.next_multiple_of(128)
                || start < end
                || start + len > gfx.len()
                || gfx[end..start].iter().any(|&b| b != 0)
            {
                return Ok(());
            }
            end = start + len;
            used = used.next_multiple_of(128) + len;
        }
        // One contiguous physical page keeps every surface within a page boundary.
        let size = used.max(8192).next_power_of_two();
        if size >= gfx.len() || gfx[end..].iter().any(|&b| b != 0) {
            return Ok(());
        }
        if !self.set_graphics_page(size)? {
            return Ok(());
        }
        let mut cursor = 0usize;
        for (start, len, offset) in ranges {
            let dst = cursor.next_multiple_of(128);
            debug_assert!(dst <= start);
            self.data.copy_within(
                self.system + start..self.system + start + len,
                self.system + dst,
            );
            self.data[self.system + cursor..self.system + dst].fill(0);
            self.data[offset + 0x70..offset + 0x78]
                .copy_from_slice(&(0x6000_0000u64 + dst as u64).to_le_bytes());
            cursor = dst + len;
        }
        self.data.truncate(self.system + size);
        self.data[self.system + cursor..].fill(0);
        Ok(())
    }

    fn set_graphics_page(&mut self, size: usize) -> Result<bool> {
        let flags = (u32::from_le_bytes(read(&self.header, 12)?) & 0xf0000000)
            | (1 << 17)
            | (size.ilog2() - 13);
        ensure!(
            ydr::page_size(flags) == size as u64,
            "Invalid graphics page size"
        );
        let pages = u64::from_le_bytes(read(&self.data, 8)?);
        if pages != 0 {
            let Some(pos) = pages
                .checked_sub(0x5000_0000)
                .filter(|&p| p >= 64 && p + 16 <= self.system as u64)
            else {
                return Ok(false);
            };
            let pos = pos as usize;
            let count = usize::from(self.data[pos + 8]) + usize::from(self.data[pos + 9]);
            if pos + 16 + 8 * count > self.system
                || self.data[pos + 9] == 0
                || self
                    .textures
                    .iter()
                    .any(|t| (t.offset..t.offset + 0x90).contains(&(pos + 9)))
            {
                return Ok(false);
            }
            self.data[pos + 9] = 1;
        }
        self.header[12..16].copy_from_slice(&flags.to_le_bytes());
        Ok(true)
    }

    fn signature(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hash = DefaultHasher::new();
        self.header.hash(&mut hash);
        self.data.hash(&mut hash);
        hash.finish()
    }

    fn prepare_resize(
        &self,
        asset: &str,
        index: usize,
        halves: u8,
        compression: TextureCompression,
        signature: u64,
    ) -> Result<TextureResize> {
        let t = self.textures.get(index).context("Missing texture")?;
        let info = &t.info;
        ensure!(halves <= info.max_halves(), "Invalid resolution");
        let offset = t.offset + 0x50;
        let mut metadata = read::<14>(&self.data, offset)?;
        ensure!(metadata[4..6] == [1, 0], "Only 2D textures can be resized");
        let (width, height) = info.size_at(halves);
        let (w, h) = (width as usize, height as usize);
        let (ow, oh) = (info.width as usize, info.height as usize);
        let source = block_format(&info.format);
        let target = match compression {
            TextureCompression::Keep => source,
            TextureCompression::Dxt1 => Some(texpresso::Format::Bc1),
            TextureCompression::Dxt5 => Some(texpresso::Format::Bc3),
        };
        ensure!(
            source == target || info.can_convert,
            "Cannot convert this format"
        );
        let start = self.system + t.graphics;
        let mut capacity = source.map_or(t.stride * oh, |f| f.compressed_size(ow, oh));
        let mut levels = 1;
        let mut pixels = Vec::new();
        // Retain authored mipmaps when the existing chain contains the requested size.
        if let Some(codec) = source
            && source == target
            && info.can_reduce
            && halves < info.levels
            && w.min(h) >= 4
        {
            let mut cursor = start;
            for level in 0..info.levels {
                let (lw, lh) = info.size_at(level);
                if lw.min(lh) < 4 {
                    break;
                }
                let end = cursor + codec.compressed_size(lw as usize, lh as usize);
                if level >= halves {
                    pixels.extend_from_slice(
                        self.data.get(cursor..end).context("Incomplete mip chain")?,
                    );
                    levels = level - halves + 1;
                }
                cursor = end;
            }
            capacity = cursor - start;
        }
        self.ensure_exclusive_storage(t, capacity)?;
        let stride = if let Some(codec) = target {
            let len = codec.compressed_size(w, h);
            ensure!(len <= capacity, "Choose a smaller size to fit this format");
            if pixels.is_empty() && halves == 0 && source == target {
                pixels.extend_from_slice(&self.data[start..start + len]);
            }
            len.div_ceil(h)
        } else if metadata[8] == 28 {
            w
        } else {
            w * 4
        };
        if pixels.is_empty() {
            let mut rgba = self.decode(index, usize::MAX)?.pixels;
            for level in 0..halves {
                let (x, y) = info.size_at(level);
                rgba = halve_rgba(&rgba, x as usize, y as usize);
            }
            if let Some(codec) = target {
                pixels.resize(codec.compressed_size(w, h), 0);
                codec.compress(&rgba, w, h, texpresso::Params::default(), &mut pixels);
            } else if metadata[8] == 28 {
                pixels.extend(rgba.as_chunks::<4>().0.iter().map(|p| p[3]));
            } else {
                for p in rgba.as_chunks_mut::<4>().0 {
                    p.swap(0, 2);
                }
                pixels = rgba;
            }
        }
        ensure!(pixels.len() <= capacity, "Insufficient texture storage");
        metadata[..2].copy_from_slice(&width.to_le_bytes());
        metadata[2..4].copy_from_slice(&height.to_le_bytes());
        metadata[6..8].copy_from_slice(&u16::try_from(stride)?.to_le_bytes());
        match compression {
            TextureCompression::Keep => (),
            TextureCompression::Dxt1 => metadata[8..12].copy_from_slice(b"DXT1"),
            TextureCompression::Dxt5 => metadata[8..12].copy_from_slice(b"DXT5"),
        }
        metadata[13] = levels;
        Ok(TextureResize {
            asset: asset.into(),
            signature,
            offset,
            start,
            capacity,
            metadata,
            pixels,
            info: info.clone(),
        })
    }
}

struct Texture {
    info: TextureInfo,
    offset: usize,
    graphics: usize,
    stride: usize,
    depth: u16,
}

impl Texture {
    fn storage_len(&self) -> usize {
        let codec = block_format(&self.info.format);
        let width_shifts = self.info.width.max(1).ilog2() as u8;
        (0..self.info.levels.max(1))
            .map(|level| {
                let (w, h) = self.info.size_at(level);
                let (w, h) = (usize::from(w), usize::from(h));
                let pitched = (self.stride >> level.min(width_shifts)).max(1) * h;
                // BC mip tails still occupy whole 4x4 blocks, even below four texels.
                let slice =
                    codec.map_or(pitched, |format| pitched.max(format.compressed_size(w, h)));
                slice * usize::from((self.depth >> level).max(1))
            })
            .sum()
    }
}

pub(crate) struct Resource {
    header: [u8; 16],
    data: Vec<u8>,
    system: usize,
    textures: Vec<Texture>,
}

fn read<const N: usize>(bytes: &[u8], offset: usize) -> Result<[u8; N]> {
    Ok(bytes
        .get(offset..offset + N)
        .context("Incomplete texture data")?
        .try_into()?)
}

impl Resource {
    fn open(path: &Path) -> Result<(impl Read, [u8; 16], usize, usize, bool)> {
        let mut input = BufReader::new(fs::File::open(path)?);
        let mut header = [0; 16];
        input.read_exact(&mut header)?;
        let version = u32::from_le_bytes(read(&header, 4)?);
        let drawable = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ydr"));
        ensure!(
            &header[..4] == b"RSC7" && version == if drawable { 165 } else { 13 },
            "Texture optimisation currently supports GTA V Legacy YDR and YTD files"
        );
        let system = ydr::page_size(u32::from_le_bytes(read(&header, 8)?)) as usize;
        let graphics = ydr::page_size(u32::from_le_bytes(read(&header, 12)?)) as usize;
        ensure!(
            system >= 64 && system + graphics <= 256 * 1024 * 1024,
            "Invalid or oversized texture resource"
        );
        let decoder = DeflateDecoder::new(input);
        Ok((decoder, header, system, graphics, drawable))
    }

    pub(crate) fn load(path: &Path) -> Result<Self> {
        let (decoder, header, system, graphics, drawable) = Self::open(path)?;
        let size = system + graphics;
        let mut data = Vec::with_capacity(size);
        decoder.take(size as u64 + 1).read_to_end(&mut data)?;
        ensure!(data.len() == size, "Unexpected resource size");
        Self::from_data(header, data, system, graphics, drawable)
    }

    pub(crate) fn load_metadata(path: &Path) -> Result<Vec<TextureInfo>> {
        Ok(Self::read_maps(path, |_| false)?
            .textures
            .into_iter()
            .map(|t| t.info)
            .collect())
    }
    pub(crate) fn read_maps(path: &Path, mut wanted: impl FnMut(&str) -> bool) -> Result<Self> {
        let (mut decoder, header, system, graphics, drawable) = Self::open(path)?;
        let mut data = vec![0; system];
        decoder.read_exact(&mut data)?;
        let mut resource = Self::from_data(header, data, system, graphics, drawable)?;
        // Deflate is sequential. Stop after the last requested mip chain.
        let mut end = 0;
        for t in &resource.textures {
            if !wanted(&t.info.name.to_ascii_lowercase()) {
                continue;
            }
            let (mut w, mut h) = (usize::from(t.info.width), usize::from(t.info.height));
            let mut bytes = 0;
            if let Some(codec) = block_format(&t.info.format) {
                for _ in 0..t.info.levels.max(1) {
                    bytes += codec.compressed_size(w, h);
                    w = (w / 2).max(1);
                    h = (h / 2).max(1);
                }
            } else {
                bytes = t.stride * h;
            }
            end = end.max((t.graphics + bytes).min(graphics));
        }
        resource.data.resize(system + end, 0);
        decoder.read_exact(&mut resource.data[system..])?;
        Ok(resource)
    }

    fn from_data(
        header: [u8; 16],
        data: Vec<u8>,
        system: usize,
        graphics: usize,
        drawable: bool,
    ) -> Result<Self> {
        let mut textures = Vec::new();
        for (index, offset) in ydr::texture_offsets(&data[..system], drawable)?
            .into_iter()
            .enumerate()
        {
            let metadata = &data[..system];
            let name_offset = u64::from_le_bytes(read(metadata, offset + 0x28)?)
                .checked_sub(0x5000_0000)
                .context("Invalid texture name pointer")? as usize;
            let name_bytes = metadata
                .get(name_offset..)
                .context("Invalid texture name")?;
            let end = name_bytes
                .iter()
                .take(1024)
                .position(|byte| *byte == 0)
                .context("Unterminated texture name")?;
            let name = String::from_utf8_lossy(&name_bytes[..end]).into_owned();
            let width = u16::from_le_bytes(read(metadata, offset + 0x50)?);
            let height = u16::from_le_bytes(read(metadata, offset + 0x52)?);
            let depth = u16::from_le_bytes(read(metadata, offset + 0x54)?);
            let stride = u16::from_le_bytes(read(metadata, offset + 0x56)?) as usize;
            let format = String::from_utf8_lossy(&read::<4>(metadata, offset + 0x58)?).into_owned();
            let levels = read::<1>(metadata, offset + 0x5d)?[0];
            ensure!(levels <= 16, "Invalid mip count");
            let pointer = u64::from_le_bytes(read(metadata, offset + 0x70)?);
            let graphics_offset = pointer
                .checked_sub(0x6000_0000)
                .filter(|offset| *offset < graphics as u64)
                .context("Invalid texture graphics pointer")?
                as usize;
            let valid_layout = depth == 1
                && width.is_power_of_two()
                && height.is_power_of_two()
                && block_format(&format)
                    .is_some_and(|codec| stride == width as usize * codec.block_size() / 16);
            textures.push(Texture {
                info: TextureInfo {
                    index,
                    name,
                    width,
                    height,
                    levels,
                    can_reduce: valid_layout && levels > 1 && width.min(height) >= 16,
                    can_generate_mips: valid_layout && levels > 0 && width.min(height) >= 8,
                    can_convert: depth == 1 && matches!(format.as_str(), "DXT1" | "DXT3" | "DXT5"),
                    format,
                },
                offset,
                graphics: graphics_offset,
                stride,
                depth,
            });
        }
        Ok(Self {
            header,
            data,
            system,
            textures,
        })
    }

    fn extend_mips(&mut self, index: usize) -> Result<()> {
        self.generate_mips_inner(index, false, true)
    }

    fn generate_mips(&mut self, index: usize, halve: bool) -> Result<()> {
        self.generate_mips_inner(index, halve, false)
    }

    fn generate_mips_inner(&mut self, index: usize, halve: bool, extend_only: bool) -> Result<()> {
        let texture = self
            .textures
            .get(index)
            .context("Texture no longer exists")?;
        let info = &texture.info;
        ensure!(info.can_generate_mips, "Unsupported mipmap layout");
        let format = block_format(&info.format).context("Unsupported texture compression")?;
        let (width, height) = (usize::from(info.width), usize::from(info.height));
        ensure!(
            width * height <= 16 * 1024 * 1024,
            "Texture is too large to regenerate"
        );
        ensure!(
            !halve || width.min(height) >= 16,
            "Texture is too small to generate mipmaps at half size"
        );
        let full_levels = (width.min(height).ilog2() - 1) as u8 - u8::from(halve);
        let top_size = texture.stride * height;
        let old_size: usize = (0..info.levels).map(|level| top_size >> (2 * level)).sum();
        let start = self.system + texture.graphics;
        self.ensure_exclusive_storage(texture, old_size)?;

        let standalone = u32::from_le_bytes(read(&self.header, 4)?) == 13;
        let capacity = if standalone {
            let next_start = self.graphics_end(texture);
            old_size
                + self.data[start + old_size..next_start]
                    .iter()
                    .take_while(|byte| **byte == 0)
                    .count()
        } else {
            old_size
        };
        let new_top = top_size >> (2 * u8::from(halve));
        let levels = (2..=full_levels)
            .rev()
            .find(|&levels| {
                (0..levels)
                    .map(|level| new_top >> (2 * level))
                    .sum::<usize>()
                    <= capacity
            })
            .context("No room for smaller mip levels. Try generating at half size.")?;

        ensure!(
            !extend_only || levels > info.levels,
            "No additional mip levels fit"
        );
        let mut rgba = vec![0; width * height * 4];
        format.decompress(
            &self.data[start..start + top_size],
            width,
            height,
            &mut rgba,
        );
        let (mut w, mut h) = (width, height);
        let mut output = Vec::new();
        if !halve {
            output.extend_from_slice(&self.data[start..start + top_size]);
        }
        for _ in 0..levels - u8::from(!halve) {
            rgba = halve_rgba(&rgba, w, h);
            w /= 2;
            h /= 2;
            let offset = output.len();
            output.resize(offset + format.compressed_size(w, h), 0);
            format.compress(
                &rgba,
                w,
                h,
                texpresso::Params::default(),
                &mut output[offset..],
            );
        }
        self.data[start..start + output.len()].copy_from_slice(&output);
        if output.len() < old_size {
            self.data[start + output.len()..start + old_size].fill(0);
        }
        let shift = usize::from(halve);
        let offset = texture.offset;
        self.data[offset + 0x50..offset + 0x52]
            .copy_from_slice(&(info.width >> shift).to_le_bytes());
        self.data[offset + 0x52..offset + 0x54]
            .copy_from_slice(&(info.height >> shift).to_le_bytes());
        self.data[offset + 0x56..offset + 0x58]
            .copy_from_slice(&((texture.stride >> shift) as u16).to_le_bytes());
        self.data[offset + 0x5d] = levels;
        Ok(())
    }

    fn optimise_pack_texture(&mut self, index: usize, limits: TextureLimits) -> Result<bool> {
        use texpresso::Format;
        let t = &self.textures[index];
        let info = &t.info;
        let (limit, codec) = limits.target(&info.name);
        let halves = info.halves_to_fit(limit);
        let (width, height) = info.size_at(halves);
        ensure!(
            t.depth == 1 && info.width > 0 && info.height > 0,
            "Invalid 2D texture"
        );
        // Legacy BC mip chains end at the last complete 4x4 block.
        let levels = (width.min(height).ilog2() as u8).saturating_sub(1).max(1);
        let same_format = block_format(&info.format) == Some(codec);
        if same_format && halves == 0 && info.levels >= levels {
            return Ok(false);
        }
        let old_len = t.storage_len();
        self.ensure_exclusive_storage(t, old_len)?;
        let old_start = self.system + t.graphics;
        let (mut w, mut h) = (width as usize, height as usize);
        let stride = u16::try_from(codec.compressed_size(w, h).div_ceil(h))?;
        let mut output = Vec::new();
        let mut src = old_start;
        let mut rgba = Vec::new();
        // Start at the closest authored level. Only decode when a conversion
        // or a missing level actually requires pixels.
        let source = block_format(&info.format);
        let first = if source.is_some() {
            halves.min(info.levels.saturating_sub(1))
        } else {
            0
        };
        if let Some(from) = source {
            for level in 0..first {
                let (x, y) = info.size_at(level);
                src += from.compressed_size(x as usize, y as usize);
            }
        }
        if source.is_none() {
            rgba = self.decode(index, usize::MAX)?.pixels;
        }
        for level in first..halves + levels {
            let (x, y) = info.size_at(level);
            (w, h) = (x as usize, y as usize);
            if let Some(from) = source
                && level < info.levels.max(1)
            {
                let len = from.compressed_size(w, h);
                ensure!(src + len <= old_start + old_len, "Incomplete mip chain");
                let bytes = &self.data[src..src + len];
                src += len;
                if same_format && level >= halves {
                    output.extend_from_slice(bytes);
                }
                if (!same_format && level >= halves)
                    || (level + 1 >= info.levels && level + 1 < halves + levels)
                {
                    ensure!(w * h <= 16_777_216, "Texture exceeds 16 megapixels");
                    rgba.resize(w * h * 4, 0);
                    from.decompress(bytes, w, h, &mut rgba);
                }
            }
            if level >= halves && !(same_format && level < info.levels.max(1)) {
                if codec == Format::Bc1 {
                    for pixel in rgba.as_chunks_mut::<4>().0 {
                        pixel[3] = 255;
                    }
                }
                let start = output.len();
                output.resize(start + codec.compressed_size(w, h), 0);
                codec.compress(
                    &rgba,
                    w,
                    h,
                    texpresso::Params::default(),
                    &mut output[start..],
                );
            }
            if level + 1 < halves + levels && (source.is_none() || level + 1 >= info.levels) {
                rgba = halve_rgba(&rgba, w, h);
            }
        }

        let offset = t.offset;
        // Never borrow neighbouring bytes from an embedded mesh. Relocate growing
        // surfaces to the end of the graphics block and update their pointers.
        let dst = if output.len() <= old_len {
            t.graphics
        } else {
            let dst = (self.data.len() - self.system).next_multiple_of(128);
            let end = self.system + dst + output.len();
            ensure!(
                end <= 256 * 1024 * 1024,
                "Optimised resource exceeds 256 MiB"
            );
            self.data.resize(end, 0);
            dst
        };
        self.data[old_start..old_start + old_len].fill(0);
        let start = self.system + dst;
        self.data[start..start + output.len()].copy_from_slice(&output);
        self.textures[index].graphics = dst;
        self.data[offset + 0x70..offset + 0x78]
            .copy_from_slice(&(0x6000_0000u64 + dst as u64).to_le_bytes());
        self.data[offset + 0x50..offset + 0x52].copy_from_slice(&width.to_le_bytes());
        self.data[offset + 0x52..offset + 0x54].copy_from_slice(&height.to_le_bytes());
        self.data[offset + 0x56..offset + 0x58].copy_from_slice(&stride.to_le_bytes());
        self.data[offset + 0x58..offset + 0x5c].copy_from_slice(if codec == Format::Bc1 {
            b"DXT1"
        } else {
            b"DXT5"
        });
        self.data[offset + 0x5d] = levels;
        Ok(true)
    }

    fn optimise(
        &mut self,
        index: usize,
        compression: TextureCompression,
        reduction: u8,
        extend: bool,
    ) -> Result<bool> {
        let texture = self
            .textures
            .get(index)
            .context("Texture no longer exists")?;
        use texpresso::Format;
        let info = &texture.info;
        let source = block_format(&info.format);
        ensure!(reduction < 100, "Reduction must be below 100 percent");
        let target = match compression {
            TextureCompression::Keep => source,
            TextureCompression::Dxt1 => Some(Format::Bc1),
            TextureCompression::Dxt5 => Some(Format::Bc3),
        };
        let convert = target != source;
        if convert && !info.can_convert {
            return Ok(false);
        }
        let (width, height) = (info.width as usize, info.height as usize);
        let mut skip = 0;
        if info.levels == 1
            && info.can_generate_mips
            && (reduction > 0 || (extend && convert))
            && let Some(codec) = target
        {
            let desired = width.max(height) * (100 - reduction as usize) / 100;
            while width.max(height) >> skip > desired && width.min(height) >> skip >= 16 {
                skip += 1;
            }
            if skip > 0 || convert {
                let start = self.system + texture.graphics;
                let capacity = texture.stride * height;
                self.ensure_exclusive_storage(texture, capacity)?;
                let mut rgba = self.decode(index, usize::MAX)?.pixels;
                let (mut w, mut h) = (width, height);
                for _ in 0..skip {
                    rgba = halve_rgba(&rgba, w, h);
                    w /= 2;
                    h /= 2;
                }
                let offset = texture.offset;
                let mut used = 0;
                let mut levels = 0;
                loop {
                    let len = codec.compressed_size(w, h);
                    if used + len > capacity {
                        break;
                    }
                    if codec == Format::Bc1 && convert {
                        for p in rgba.as_chunks_mut::<4>().0 {
                            p[3] = 255;
                        }
                    }
                    codec.compress(
                        &rgba,
                        w,
                        h,
                        texpresso::Params::default(),
                        &mut self.data[start + used..start + used + len],
                    );
                    used += len;
                    levels += 1;
                    if !extend || w.min(h) < 8 {
                        break;
                    }
                    rgba = halve_rgba(&rgba, w, h);
                    w /= 2;
                    h /= 2;
                }
                ensure!(levels > 0, "Choose a smaller size to fit this format");
                self.data[start + used..start + capacity].fill(0);
                self.data[offset + 0x50..offset + 0x52]
                    .copy_from_slice(&(info.width >> skip).to_le_bytes());
                self.data[offset + 0x52..offset + 0x54]
                    .copy_from_slice(&(info.height >> skip).to_le_bytes());
                let stride = ((width >> skip) * codec.block_size() / 16) as u16;
                self.data[offset + 0x56..offset + 0x58].copy_from_slice(&stride.to_le_bytes());
                if convert {
                    self.data[offset + 0x58..offset + 0x5c].copy_from_slice(
                        if codec == Format::Bc1 {
                            b"DXT1"
                        } else {
                            b"DXT5"
                        },
                    );
                }
                self.data[offset + 0x5d] = levels;
                return Ok(true);
            }
        }
        if reduction > 0 && info.can_reduce {
            let desired = width.max(height) * (100 - reduction as usize) / 100;
            while (width.max(height) >> skip) > desired
                && (width.min(height) >> skip) >= 16
                && skip + 1 < info.levels
            {
                skip += 1;
            }
        }
        if skip == 0 && !convert {
            return Ok(false);
        }
        let from = source.context("Unsupported texture format")?;
        ensure!(
            info.levels > 0
                && width > 0
                && height > 0
                && texture.stride == width * from.block_size() / 16,
            "Invalid texture layout"
        );
        let mip_lengths: Vec<_> = (0..info.levels)
            .map(|level| (texture.stride * height) >> (2 * level as usize))
            .collect();
        let total: usize = mip_lengths.iter().sum();
        let start = self.system + texture.graphics;
        let end = start + total;
        self.ensure_exclusive_storage(texture, total)?;

        let new_width = width >> skip;
        let new_height = height >> skip;
        let mut new_stride = texture.stride >> skip;
        let mut pixels_start = start + mip_lengths[..skip as usize].iter().sum::<usize>();
        if convert {
            let to = target.context("Unsupported destination compression")?;
            new_stride = new_width * to.block_size() / 16;
            let output_len: usize = (0..info.levels - skip)
                .map(|level| (new_stride * new_height) >> (2 * level as usize))
                .sum();
            ensure!(
                output_len <= total,
                "DXT5 needs more space. Increase size reduction or keep the original compression."
            );
            let mut output = Vec::with_capacity(output_len);
            let mut rgba = Vec::new();
            let mut encoded = Vec::new();
            for level in skip..info.levels {
                let w = (width >> level).max(1);
                let h = (height >> level).max(1);
                let old_len = mip_lengths[level as usize];
                let new_len = (new_stride * new_height) >> (2 * (level - skip) as usize);
                if old_len != 0 && new_len != 0 {
                    ensure!(w * h <= 16 * 1024 * 1024, "Texture is too large to convert");
                    let bytes = &self.data[pixels_start..pixels_start + old_len];
                    let required = from.compressed_size(w, h);
                    ensure!(old_len <= required, "Unexpected mip size");
                    let mut padded;
                    let compressed = if old_len == required {
                        bytes
                    } else {
                        padded = vec![0; required];
                        padded[..old_len].copy_from_slice(bytes);
                        &padded
                    };
                    rgba.resize(w * h * 4, 0);
                    from.decompress(compressed, w, h, &mut rgba);
                    if to == Format::Bc1 {
                        for pixel in rgba.as_chunks_mut::<4>().0 {
                            pixel[3] = 255;
                        }
                    }
                    encoded.resize(to.compressed_size(w, h), 0);
                    to.compress(&rgba, w, h, texpresso::Params::default(), &mut encoded);
                    ensure!(new_len <= encoded.len(), "Unexpected output mip size");
                    output.extend_from_slice(&encoded[..new_len]);
                }
                pixels_start += old_len;
            }
            self.data[start..start + output.len()].copy_from_slice(&output);
            self.data[start + output.len()..end].fill(0);
            self.data[texture.offset + 0x58..texture.offset + 0x5c]
                .copy_from_slice(if to == Format::Bc1 { b"DXT1" } else { b"DXT5" });
        } else {
            self.data.copy_within(pixels_start..end, start);
            self.data[start + end - pixels_start..end].fill(0);
        }
        let offset = texture.offset;
        self.data[offset + 0x50..offset + 0x52].copy_from_slice(&(new_width as u16).to_le_bytes());
        self.data[offset + 0x52..offset + 0x54].copy_from_slice(&(new_height as u16).to_le_bytes());
        self.data[offset + 0x56..offset + 0x58].copy_from_slice(&(new_stride as u16).to_le_bytes());
        self.data[offset + 0x5d] -= skip;
        Ok(true)
    }
}

impl WeaponPackProject {
    pub fn textures(&self, folder: &Path, asset: &str) -> Result<Vec<TextureInfo>> {
        asset_name(asset)?;
        ensure!(self.assets.contains(asset), "Asset is not in this project");
        Resource::load_metadata(&folder.join("assets").join(asset))
    }

    pub fn optimise_textures(
        &self,
        folder: &Path,
        asset: &str,
        index: Option<usize>,
        compression: TextureCompression,
        reduction: u8,
    ) -> Result<Vec<TextureInfo>> {
        self.optimise_texture_asset(folder, asset, index, compression, reduction)?
            .context("No textures could be changed with these options")
    }

    pub fn optimise_texture_asset(
        &self,
        folder: &Path,
        asset: &str,
        index: Option<usize>,
        compression: TextureCompression,
        reduction: u8,
    ) -> Result<Option<Vec<TextureInfo>>> {
        asset_name(asset)?;
        ensure!(self.assets.contains(asset), "Asset is not in this project");
        let assets = folder.join("assets");
        let path = assets.join(asset);
        let mut resource = Resource::load(&path)?;
        ensure!(
            reduction < 100,
            "Enter a reduction between 0 and 99 percent"
        );
        let mut changed = false;
        for entry in index.map_or(0..resource.textures.len(), |index| {
            index..index.saturating_add(1)
        }) {
            changed |= resource.optimise(entry, compression, reduction, false)?;
        }
        if !changed {
            return Ok(None);
        }
        Self::write_texture_asset(folder, asset, resource).map(Some)
    }

    /// Returns whether the dictionary changed and how many textures remain below nine levels.
    pub fn optimise_ytd_with_mips(
        &self,
        folder: &Path,
        asset: &str,
        compression: TextureCompression,
        reduction: u8,
    ) -> Result<(bool, usize)> {
        asset_name(asset)?;
        ensure!(self.assets.contains(asset), "Asset is not in this project");
        ensure!(
            reduction < 100,
            "Enter a reduction between 0 and 99 percent"
        );
        let mut resource = Resource::load(&folder.join("assets").join(asset))?;
        ensure!(
            u32::from_le_bytes(read(&resource.header, 4)?) == 13,
            "Expected a YTD dictionary"
        );
        let mut changed = false;
        for index in 0..resource.textures.len() {
            changed |= resource.optimise(index, compression, reduction, true)?;
        }
        if changed {
            let graphics = resource.data.len() - resource.system;
            resource = Resource::from_data(
                resource.header,
                resource.data,
                resource.system,
                graphics,
                false,
            )?;
        }
        const MIN_MIP_LEVELS: u8 = 9;
        let mut below_target = 0;
        for index in 0..resource.textures.len() {
            let texture = &resource.textures[index];
            let original = texture.info.levels;
            if original >= MIN_MIP_LEVELS {
                continue;
            }
            let offset = texture.offset + 0x5d;
            if texture.info.can_generate_mips && resource.extend_mips(index).is_ok() {
                changed = true;
            }
            below_target += usize::from(resource.data[offset] < MIN_MIP_LEVELS);
        }
        if changed {
            Self::write_texture_asset(folder, asset, resource)?;
        }
        Ok((changed, below_target))
    }

    pub fn optimise_pack_asset(
        &self,
        folder: &Path,
        asset: &str,
        limits: TextureLimits,
    ) -> Result<bool> {
        asset_name(asset)?;
        ensure!(self.assets.contains(asset), "Asset is not in this project");
        let mut resource = Resource::load(&folder.join("assets").join(asset))?;
        let original_len = resource.data.len();
        let mut changed = false;
        for index in 0..resource.textures.len() {
            changed |= resource
                .optimise_pack_texture(index, limits)
                .with_context(|| {
                    format!("Cannot optimise {}", resource.textures[index].info.name)
                })?;
        }
        if changed {
            if resource.data.len() > original_len {
                let size = (resource.data.len() - resource.system)
                    .max(8192)
                    .next_power_of_two();
                ensure!(
                    size + resource.system <= 256 * 1024 * 1024,
                    "Graphics page exceeds resource limit"
                );
                ensure!(
                    resource.set_graphics_page(size)?,
                    "Invalid graphics page table"
                );
                resource.data.resize(resource.system + size, 0);
            }
            Self::write_texture_asset(folder, asset, resource)?;
        }
        Ok(changed)
    }

    pub fn generate_texture_mips(
        &self,
        folder: &Path,
        asset: &str,
        index: usize,
        halve: bool,
    ) -> Result<Vec<TextureInfo>> {
        asset_name(asset)?;
        ensure!(self.assets.contains(asset), "Asset is not in this project");
        let mut resource = Resource::load(&folder.join("assets").join(asset))?;
        resource.generate_mips(index, halve)?;
        Self::write_texture_asset(folder, asset, resource)
    }

    fn write_texture_asset(
        folder: &Path,
        asset: &str,
        mut resource: Resource,
    ) -> Result<Vec<TextureInfo>> {
        resource.compact_dictionary()?;
        let assets = folder.join("assets");
        let path = assets.join(asset);
        let suffix = if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ydr"))
        {
            ".ydr"
        } else {
            ".ytd"
        };
        let mut staged = tempfile::Builder::new()
            .suffix(suffix)
            .tempfile_in(&assets)?;
        staged.write_all(&resource.header)?;
        let mut compressed = DeflateEncoder::new(
            std::io::BufWriter::with_capacity(256 * 1024, staged.as_file_mut()),
            Compression::default(),
        );
        compressed.write_all(&resource.data)?;
        compressed.finish()?.flush()?;
        staged.as_file().sync_all()?;
        drop(resource);
        let verified = Resource::load_metadata(staged.path())?;
        let backup = folder.join(".texture-backups");
        fs::create_dir_all(&backup)?;
        let original = backup.join(asset);
        if !original.exists() {
            let mut copy = tempfile::NamedTempFile::new_in(&backup)?;
            std::io::copy(&mut fs::File::open(&path)?, copy.as_file_mut())?;
            copy.as_file().sync_all()?;
            copy.persist_noclobber(original)?;
        }
        staged.persist(path)?;
        Ok(verified)
    }
}

impl Resource {
    pub(crate) fn buffers(&self) -> (&[u8], usize) {
        (&self.data, self.system)
    }
    // Inspect only the system section when looking for a shared dictionary.
    pub(crate) fn dictionary_names(path: &Path) -> Result<Vec<String>> {
        let mut input = BufReader::new(fs::File::open(path)?);
        let mut header = [0; 16];
        input.read_exact(&mut header)?;
        ensure!(
            &header[..4] == b"RSC7" && u32::from_le_bytes(read(&header, 4)?) == 13,
            "Invalid dictionary"
        );
        let size = ydr::page_size(u32::from_le_bytes(read(&header, 8)?)) as usize;
        ensure!(
            (64..=1024 * 1024).contains(&size),
            "System section too large for lookup"
        );
        let mut system = vec![0; size];
        DeflateDecoder::new(input).read_exact(&mut system)?;
        ydr::texture_offsets(&system, false)?
            .into_iter()
            .map(|off| {
                let pos = u64::from_le_bytes(read(&system, off + 40)?)
                    .checked_sub(0x50000000)
                    .context("Invalid name")? as usize;
                let name = system.get(pos..).context("Missing name")?;
                let len = name
                    .iter()
                    .take(1024)
                    .position(|&c| c == 0)
                    .context("Invalid name")?;
                Ok(String::from_utf8_lossy(&name[..len]).to_ascii_lowercase())
            })
            .collect()
    }
    pub(crate) fn texture_names(&self) -> impl Iterator<Item = &str> {
        self.textures.iter().map(|t| t.info.name.as_str())
    }
    pub(crate) fn thumbnail(&self, index: usize) -> Result<crate::PixelsPreview> {
        self.decode(index, 512)
    }
    // Prefer an authored level when it is complete and belongs to this texture.
    // The editor thumbnail and resize tools must still sample the original surface.
    pub(crate) fn compressed_map(
        &self,
        index: usize,
        limit: usize,
    ) -> Option<(crate::PixelsPreview, crate::BlockMap)> {
        let t = self.textures.get(index)?;
        let info = &t.info;
        if !info.can_generate_mips || !matches!(info.format.as_str(), "DXT1" | "DXT5") {
            return None;
        }
        let codec = block_format(&info.format)?;
        let (mut w, mut h) = (info.width as usize, info.height as usize);
        if w * h > 16_777_216 {
            return None;
        }
        let mut start = self.system + t.graphics;
        let end = self.graphics_end(t);
        for level in 0..info.levels {
            if w.min(h) < 4 {
                break;
            }
            if w.max(h) <= limit {
                let mut bytes = 0;
                let mut levels = 0;
                for shift in 0..info.levels - level {
                    let (x, y) = (w >> shift, h >> shift);
                    if x.min(y) < 4 {
                        break;
                    }
                    let len = codec.compressed_size(x, y);
                    if start + bytes + len > end {
                        break;
                    }
                    bytes += len;
                    levels += 1;
                }
                if levels == 0 {
                    return None;
                }
                return Some((
                    crate::PixelsPreview {
                        width: w,
                        height: h,
                        pixels: Vec::new(),
                        bytes,
                    },
                    crate::BlockMap {
                        bc1: info.format == "DXT1",
                        levels,
                        data: self.data[start..start + bytes].to_vec(),
                    },
                ));
            }
            start += codec.compressed_size(w, h);
            w /= 2;
            h /= 2;
        }
        None
    }
    pub(crate) fn decode_map(&self, index: usize, limit: usize) -> Result<crate::PixelsPreview> {
        let texture = self.textures.get(index).context("Missing texture")?;
        let info = &texture.info;
        let (mut w, mut h) = (usize::from(info.width), usize::from(info.height));
        ensure!(w * h <= 16_777_216, "Preview limited to 16 megapixels");
        if info.can_reduce
            && w.max(h) > limit
            && let Some(codec) = block_format(&info.format)
        {
            let mut start = self.system + texture.graphics;
            let end = self.graphics_end(texture);
            for _ in 1..info.levels {
                start = start
                    .checked_add(codec.compressed_size(w, h))
                    .context("Mip offset overflow")?;
                w /= 2;
                h /= 2;
                if w.min(h) < 4 {
                    break;
                }
                if w.max(h) > limit {
                    continue;
                }
                let bytes = codec.compressed_size(w, h);
                if start <= end && bytes <= end - start {
                    let mut pixels = vec![0; w * h * 4];
                    codec.decompress(&self.data[start..start + bytes], w, h, &mut pixels);
                    return Ok(crate::PixelsPreview {
                        width: w,
                        height: h,
                        pixels,
                        bytes,
                    });
                }
                break;
            }
        }
        self.decode(index, limit)
    }
    pub(crate) fn decode(&self, index: usize, limit: usize) -> Result<crate::PixelsPreview> {
        let texture = self.textures.get(index).context("Missing texture")?;
        let start = self.system + texture.graphics;
        decode_surface(
            &texture.info,
            texture.stride,
            self.data.get(start..).context("Missing pixel data")?,
            limit,
        )
    }
}
fn decode_surface(
    info: &TextureInfo,
    stride: usize,
    data: &[u8],
    limit: usize,
) -> Result<crate::PixelsPreview> {
    let (w, h) = (info.width as usize, info.height as usize);
    ensure!(
        w > 0 && h > 0 && w * h <= 16_777_216,
        "Preview limited to 16 megapixels"
    );

    ensure!(limit > 0, "Invalid preview size");
    let step = w.max(h).div_ceil(limit);
    let width = w.div_ceil(step);
    let height = h.div_ceil(step);
    let mut pixels = vec![0; width * height * 4];
    let bytes = if let Some(codec) = block_format(&info.format) {
        let size = codec.compressed_size(w, h);
        let data = data.get(..size).context("Incomplete texture")?;
        if step == 1 {
            codec.decompress(data, w, h, &mut pixels);
        } else {
            sample_blocks(codec, data, w, step, width, &mut pixels);
        }
        size
    } else {
        // Legacy D3DFMT_A8R8G8B8, X8R8G8B8 and A8 surfaces may have row padding.
        let format = u32::from_le_bytes(read(info.format.as_bytes(), 0)?);
        let channels = match format {
            21 | 22 => 4,
            28 => 1,
            _ => anyhow::bail!("Unsupported preview format"),
        };
        ensure!(stride >= w * channels, "Invalid uncompressed stride");
        let size = h * stride;
        let data = data.get(..size).context("Incomplete texture")?;
        for (line, out) in data
            .chunks_exact(stride)
            .step_by(step)
            .zip(pixels.chunks_exact_mut(width * 4))
        {
            for (p, d) in line
                .chunks_exact(channels)
                .step_by(step)
                .zip(out.as_chunks_mut::<4>().0)
            {
                let color = match format {
                    28 => [255, 255, 255, p[0]],
                    21 => [p[2], p[1], p[0], p[3]],
                    _ => [p[2], p[1], p[0], 255],
                };
                d.copy_from_slice(&color);
            }
        }
        size
    };
    Ok(crate::PixelsPreview {
        width,
        height,
        pixels,
        bytes,
    })
}

impl WeaponPackProject {
    pub fn preview_resize(
        &self,
        folder: &Path,
        asset: &str,
        index: usize,
        halves: u8,
        compression: TextureCompression,
    ) -> Result<(TextureResize, crate::PixelsPreview, crate::PixelsPreview)> {
        let session = self.resize_session(folder, asset)?;
        let before = session.before(index)?;
        let (plan, after) = session.preview(index, halves, compression)?;
        Ok((plan, before, after))
    }
    pub fn resize_session(&self, folder: &Path, asset: &str) -> Result<ResizeSession> {
        asset_name(asset)?;
        ensure!(self.assets.contains(asset), "Unknown asset");
        let resource = Resource::load(&folder.join("assets").join(asset))?;
        Ok(ResizeSession {
            asset: asset.to_owned(),
            signature: resource.signature(),
            resource,
        })
    }

    pub fn apply_resize(&self, folder: &Path, plan: TextureResize) -> Result<Vec<TextureInfo>> {
        ensure!(self.assets.contains(&plan.asset), "Unknown asset");
        let mut r = Resource::load(&folder.join("assets").join(&plan.asset))?;
        ensure!(
            r.signature() == plan.signature,
            "Texture file changed. Reopen the preview."
        );
        plan.patch(&mut r);
        Self::write_texture_asset(folder, &plan.asset, r)
    }

    pub fn compare_texture(
        &self,
        folder: &Path,
        name: &str,
        index: usize,
        compression: TextureCompression,
        reduction: u8,
    ) -> Result<(crate::PixelsPreview, crate::PixelsPreview)> {
        asset_name(name)?;
        ensure!(
            self.assets.contains(name) && reduction < 100,
            "Invalid asset or reduction"
        );
        let mut resource = Resource::load(&folder.join("assets").join(name))?;
        let before = resource.thumbnail(index)?;
        if !resource.optimise(index, compression, reduction, false)? {
            return Ok((before.clone(), before));
        }
        let system = resource.system;
        let graphics = resource.data.len() - system;
        let after = Resource::from_data(
            resource.header,
            resource.data,
            system,
            graphics,
            name.to_ascii_lowercase().ends_with(".ydr"),
        )?
        .thumbnail(index)?;
        Ok((before, after))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn single_level_fixture() -> Resource {
        let mut header = [0; 16];
        header[4..8].copy_from_slice(&13u32.to_le_bytes());
        let mut resource = Resource {
            header,
            data: vec![0; 512 + (1 << 20)],
            system: 512,
            textures: vec![Texture {
                info: TextureInfo {
                    index: 0,
                    name: "diffuse".into(),
                    width: 1024,
                    height: 1024,
                    levels: 1,
                    can_reduce: false,
                    format: "DXT1".into(),
                    can_convert: true,
                    can_generate_mips: true,
                },
                offset: 0,
                graphics: 0,
                stride: 512,
                depth: 1,
            }],
        };
        resource.data[0x54] = 1;
        resource.data[0x58..0x5c].copy_from_slice(b"DXT1");
        resource
    }

    #[test]
    fn weapon_preset_generates_mips_for_all_roles() -> Result<()> {
        for (name, size, format, levels) in [
            ("pistol", 1024, b"DXT5", 9),
            ("pistol_s", 128, b"DXT1", 6),
            ("pistol_n", 128, b"DXT1", 6),
        ] {
            let mut r = single_level_fixture();
            r.textures[0].info.name = name.into();
            assert!(r.optimise_pack_texture(0, TextureLimits::default())?);
            assert_eq!(u16::from_le_bytes(read(&r.data, 0x50)?), size);
            assert_eq!(u16::from_le_bytes(read(&r.data, 0x52)?), size);
            assert_eq!(&r.data[0x58..0x5c], format);
            assert_eq!(r.data[0x5d], levels);
        }
        Ok(())
    }

    #[test]
    fn pack_limits_match_roles_and_never_enlarge() {
        let limits = TextureLimits {
            normal: 256,
            ..Default::default()
        };
        for (name, width, expected) in [
            ("w_pi_pistol", 4096, 1024),
            ("pistol_S.dds", 4096, 128),
            ("pistol_specular_01", 2048, 128),
            ("pistol_N", 4096, 256),
            ("pistol-normal", 1024, 256),
            ("pistol_bump", 128, 128),
            ("pistol_diff", 512, 512),
        ] {
            let info = TextureInfo {
                name: name.into(),
                width,
                height: width / 2,
                index: 0,
                levels: 1,
                can_reduce: false,
                can_convert: false,
                can_generate_mips: false,
                format: String::new(),
            };
            assert_eq!(
                info.size_at(info.halves_to_fit(limits.target(name).0)),
                (expected, expected / 2)
            );
        }
    }

    #[test]
    fn single_level_batch_resizes_and_compacts() -> Result<()> {
        let mut r = single_level_fixture();
        assert!(r.optimise(0, TextureCompression::Keep, 50, true)?);
        assert_eq!(u16::from_le_bytes(read(&r.data, 0x50)?), 512);
        assert_eq!(r.data[0x5d], 8);
        r.data[8..16].copy_from_slice(&0x5000_0100u64.to_le_bytes());
        r.data[0x108] = 1;
        r.data[0x109] = 4;
        r.compact_dictionary()?;
        assert_eq!(r.data[0x109], 1);
        assert_eq!(r.data.len() - r.system, 262144);
        assert_eq!(
            ydr::page_size(u32::from_le_bytes(read(&r.header, 12)?)),
            262144
        );
        Ok(())
    }
    #[test]
    fn compact_preserves_two_surfaces_and_skips_unknown_data() -> Result<()> {
        let mut r = single_level_fixture();
        r.textures.push(Texture {
            offset: 0x100,
            graphics: 65536,
            info: r.textures[0].info.clone(),
            stride: 64,
            depth: 1,
        });
        for pos in [0, 0x100] {
            r.data[pos + 0x50..pos + 0x58].copy_from_slice(&[128, 0, 128, 0, 1, 0, 64, 0]);
            r.data[pos + 0x58..pos + 0x5c].copy_from_slice(b"DXT1");
            r.data[pos + 0x5d] = 1;
        }
        r.data[512..512 + 8192].fill(1);
        r.data[512 + 65536..512 + 65536 + 8192].fill(2);
        r.data[512 + 9000] = 3;
        r.compact_dictionary()?;
        assert_eq!(r.data.len(), 512 + (1 << 20));
        r.data[512 + 9000] = 0;
        r.compact_dictionary()?;
        assert_eq!(r.data.len(), 512 + 16384);
        assert_eq!(u64::from_le_bytes(read(&r.data, 0x170)?), 0x6000_2000);
        assert!(r.data[512 + 8192..].iter().all(|b| *b == 2));
        Ok(())
    }
    #[test]
    fn map_decode_prefers_authored_mips_and_falls_back_on_truncation() -> Result<()> {
        let mut res = single_level_fixture();
        res.textures[0].info.levels = 2;
        res.textures[0].info.can_reduce = true;
        let start = res.system + res.textures[0].graphics + 512 * 1024;
        res.data[start..start + 8].copy_from_slice(&[0, 248, 0, 0, 0, 0, 0, 0]);
        let map = res.decode_map(0, 512)?;
        assert_eq!(map.width, 512);
        assert_eq!(&map.pixels[..4], &[255, 0, 0, 255]);
        res.data.truncate(start + 8);
        assert_eq!(res.decode_map(0, 512)?.pixels, res.decode(0, 512)?.pixels);
        Ok(())
    }
    #[test]
    fn resize_every_step_from_single_level_texture() -> Result<()> {
        let r = single_level_fixture();
        for (step, size) in [1024u16, 512, 256, 128, 64, 32, 16, 8, 4, 2, 1]
            .into_iter()
            .enumerate()
        {
            let resize = r.prepare_resize(
                "fixture.ytd",
                0,
                step as u8,
                TextureCompression::Keep,
                r.signature(),
            )?;
            assert_eq!(u16::from_le_bytes(read(&resize.metadata, 0)?), size);
            assert_eq!(u16::from_le_bytes(read(&resize.metadata, 2)?), size);
            assert_eq!(
                resize.pixels.len(),
                texpresso::Format::Bc1.compressed_size(size as usize, size as usize)
            );
        }
        Ok(())
    }

    #[test]
    fn mip_extension_halves_to_nine_levels() -> Result<()> {
        let mut resource = single_level_fixture();
        resource.extend_mips(0)?;
        assert_eq!(resource.data[0x5d], 9);
        assert_eq!(u16::from_le_bytes(read(&resource.data, 0x50)?), 1024);
        Ok(())
    }

    #[test]
    fn optimises_selected_and_embedded_textures_with_original_backup() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let assets = folder.path().join("assets");
        fs::create_dir(&assets)?;
        let mut project = WeaponPackProject::new("Textures");
        for (asset, version) in [("fixture.ytd", 13u32), ("fixture.ydr", 165)] {
            let path = assets.join(asset);
            project.assets.insert(asset.into());
            let mut data = [0; 1024];
            let dictionary = if version == 165 {
                data[0x10..0x18].copy_from_slice(&0x5000_0040u64.to_le_bytes());
                data[0x48..0x50].copy_from_slice(&0x5000_0080u64.to_le_bytes());
                0x80
            } else {
                0
            };
            data[dictionary + 0x30..dictionary + 0x38]
                .copy_from_slice(&0x5000_0100u64.to_le_bytes());
            data[dictionary + 0x38] = 1;
            data[0x100..0x108].copy_from_slice(&0x5000_0120u64.to_le_bytes());
            data[0x148..0x150].copy_from_slice(&0x5000_01d0u64.to_le_bytes());
            data[0x170..0x178].copy_from_slice(&[16, 0, 16, 0, 1, 0, 16, 0]);
            data[0x178..0x17c].copy_from_slice(b"DXT5");
            data[0x17d] = 2;
            data[0x190..0x198].copy_from_slice(&0x6000_0000u64.to_le_bytes());
            data[0x1d0..0x1d7].copy_from_slice(b"diffuse");
            let mut header = b"RSC7".to_vec();
            header.extend(version.to_le_bytes());
            header.extend((1u32 << 27).to_le_bytes());
            header.extend((1u32 << 27).to_le_bytes());
            let mut writer = DeflateEncoder::new(header, Compression::fast());
            writer.write_all(&data)?;
            let original = writer.finish()?;
            fs::write(&path, &original)?;

            let limits = TextureLimits {
                main: 8,
                ..Default::default()
            };
            assert!(project.optimise_pack_asset(folder.path(), asset, limits)?);
            let saved = project.textures(folder.path(), asset)?;
            assert_eq!(
                (saved[0].width, saved[0].height, saved[0].format.as_str()),
                (8, 8, "DXT5")
            );
            assert!(!project.optimise_pack_asset(folder.path(), asset, limits)?);
            assert_eq!(
                fs::read(folder.path().join(".texture-backups").join(asset))?,
                original
            );
            fs::write(&path, &original)?;

            for (name, source, target) in [
                ("diffuse", b"DXT1", "DXT5"),
                ("gun_s", b"DXT5", "DXT1"),
                ("gun_n", b"DXT5", "DXT1"),
                ("diffuse", b"DXT5", "DXT5"),
            ] {
                data[0x1d0..0x1d8].fill(0);
                data[0x1d0..0x1d0 + name.len()].copy_from_slice(name.as_bytes());
                data[0x178..0x17c].copy_from_slice(source);
                data[0x176] = if source == b"DXT1" { 8 } else { 16 };
                data[0x17d] = 1;
                let mut writer = DeflateEncoder::new(original[..16].to_vec(), Compression::fast());
                writer.write_all(&data)?;
                fs::write(&path, writer.finish()?)?;
                assert!(project.optimise_pack_asset(
                    folder.path(),
                    asset,
                    TextureLimits::default()
                )?);
                let loaded = Resource::load(&path)?;
                let t = &loaded.textures[0];
                assert_eq!(
                    (
                        t.info.width,
                        t.info.height,
                        t.info.levels,
                        t.info.format.as_str()
                    ),
                    (16, 16, 3, target)
                );
                assert!(loaded.system + t.graphics + t.storage_len() <= loaded.data.len());
                assert_eq!(loaded.thumbnail(0)?.width, 16);
                assert!(!project.optimise_pack_asset(
                    folder.path(),
                    asset,
                    TextureLimits::default()
                )?);
            }
            fs::write(&path, &original)?;

            let (original_image, preview) =
                project.compare_texture(folder.path(), asset, 0, TextureCompression::Dxt1, 50)?;
            assert_eq!((original_image.width, preview.width), (16, 8));
            assert!(preview.bytes < original_image.bytes);
            assert_eq!(fs::read(&path)?, original);
            for step in 1..=4 {
                let (plan, _, shown) = project.preview_resize(
                    folder.path(),
                    asset,
                    0,
                    step,
                    TextureCompression::Keep,
                )?;
                let size = 16usize >> step;
                assert_eq!((shown.width, shown.height), (size, size));
                assert_eq!(fs::read(&path)?, original);
                let saved = project.apply_resize(folder.path(), plan)?;
                assert_eq!(
                    (saved[0].width, saved[0].height),
                    (size as u16, size as u16)
                );
                let reopened = Resource::load(&path)?.thumbnail(0)?;
                assert_eq!(reopened.pixels, shown.pixels);
                assert_eq!(
                    fs::read(folder.path().join(".texture-backups").join(asset))?,
                    original
                );
                fs::write(&path, &original)?;
            }
            assert!(
                project
                    .preview_resize(folder.path(), asset, 0, 5, TextureCompression::Keep)
                    .is_err()
            );
            let (stale, _, _) =
                project.preview_resize(folder.path(), asset, 0, 1, TextureCompression::Keep)?;
            let (newer, _, shown) =
                project.preview_resize(folder.path(), asset, 0, 3, TextureCompression::Dxt1)?;
            assert_eq!(shown.bytes, 8);
            project.apply_resize(folder.path(), newer)?;
            let modified = fs::read(&path)?;
            assert!(project.apply_resize(folder.path(), stale).is_err());
            assert_eq!(fs::read(&path)?, modified);
            fs::write(&path, &original)?;
            let mut rectangular = project.textures(folder.path(), asset)?.remove(0);
            rectangular.width = 1024;
            rectangular.height = 512;
            assert_eq!(rectangular.max_halves(), 10);
            assert_eq!(rectangular.size_at(1), (512, 256));
            assert_eq!(rectangular.size_at(9), (2, 1));
            assert_eq!(rectangular.size_at(10), (1, 1));
            assert_eq!(
                halve_rgba(&[0, 0, 0, 0, 100, 100, 100, 100, 200, 200, 200, 200], 1, 3),
                vec![100; 4]
            );
            let before = project.textures(folder.path(), asset)?;
            assert_eq!((before[0].width, before[0].format.as_str()), (16, "DXT5"));
            let after = project.optimise_textures(
                folder.path(),
                asset,
                Some(0),
                TextureCompression::Dxt1,
                50,
            )?;
            assert_eq!(
                (after[0].width, after[0].levels, after[0].format.as_str()),
                (8, 1, "DXT1")
            );
            assert!(
                project
                    .optimise_textures(folder.path(), asset, None, TextureCompression::Dxt5, 0)
                    .is_err()
            );
            assert_eq!(
                fs::read(folder.path().join(".texture-backups").join(asset))?,
                original
            );
            fs::write(&path, &original)?;
            let regenerated = project.generate_texture_mips(folder.path(), asset, 0, false)?;
            let expected = if version == 13 { 3 } else { 2 };
            assert_eq!(
                (regenerated[0].width, regenerated[0].levels),
                (16, expected)
            );

            let halved = project.generate_texture_mips(folder.path(), asset, 0, true)?;
            assert_eq!(
                (halved[0].width, halved[0].height, halved[0].levels),
                (8, 8, 2)
            );
        }
        Ok(())
    }
}

#[test]
#[ignore = "requires VWS_TEST_STREAM containing legacy dictionaries"]
fn decode_stream_dictionaries() -> Result<()> {
    fn visit(dir: &Path, counts: &mut [usize; 2]) -> Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                visit(&path, counts)?;
            } else if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ytd"))
            {
                let dict = Resource::load(&path)?;
                let names = Resource::dictionary_names(&path)?;
                assert_eq!(names.len(), dict.textures.len());
                counts[0] += 1;
                for (index, name) in names.iter().enumerate() {
                    let image = dict
                        .decode(index, 256)
                        .with_context(|| format!("{} / {name}", path.display()))?;
                    assert!(image.width <= 256 && image.height <= 256);
                    assert_eq!(image.pixels.len(), image.width * image.height * 4);
                    counts[1] += 1;
                }
            }
        }
        Ok(())
    }
    let mut counts = [0; 2];
    visit(
        Path::new(&std::env::var_os("VWS_TEST_STREAM").context("Set VWS_TEST_STREAM")?),
        &mut counts,
    )?;
    eprintln!(
        "Decoded {} dictionaries and {} textures",
        counts[0], counts[1]
    );
    assert!(counts[0] > 0 && counts[1] > 0);
    Ok(())
}

// Keep top-mip sampling identical to the full-resolution preview, decoding only touched blocks.
fn sample_blocks(
    codec: texpresso::Format,
    data: &[u8],
    w: usize,
    step: usize,
    width: usize,
    pixels: &mut [u8],
) {
    let stride = w.div_ceil(4);
    let size = codec.block_size();
    use rayon::prelude::*;
    let row_bytes = width * 4;
    pixels
        .par_chunks_mut(16 * row_bytes)
        .enumerate()
        .for_each(|(batch, lines)| {
            for (row, line) in lines.chunks_exact_mut(row_bytes).enumerate() {
                let y = (batch * 16 + row) * step;
                let mut last = usize::MAX;
                let mut block = [[0; 4]; 16];
                for (col, pixel) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let x = col * step;
                    let index = y / 4 * stride + x / 4;
                    if index != last {
                        block = codec.decompress_block(&data[index * size..(index + 1) * size]);
                        last = index;
                    }
                    *pixel = block[y % 4 * 4 + x % 4];
                }
            }
        });
}
#[test]
fn sampled_blocks_match_full_top_mip() {
    use texpresso::Format::*;
    for codec in [Bc1, Bc2, Bc3, Bc4, Bc5] {
        let data = (0..codec.compressed_size(31, 71))
            .map(|i| (i * 73) as u8)
            .collect::<Vec<_>>();
        let mut full = vec![0; 31 * 71 * 4];
        codec.decompress(&data, 31, 71, &mut full);
        for step in [2, 3, 4, 7, 16, 32] {
            let width = 31usize.div_ceil(step);
            let mut sampled = vec![0; width * 71usize.div_ceil(step) * 4];
            sample_blocks(codec, &data, 31, step, width, &mut sampled);
            let expected = full
                .as_chunks::<{ 31 * 4 }>()
                .0
                .iter()
                .step_by(step)
                .flat_map(|line| {
                    line.as_chunks::<4>()
                        .0
                        .iter()
                        .step_by(step)
                        .flatten()
                        .copied()
                })
                .collect::<Vec<_>>();
            assert_eq!(expected, sampled);
        }
    }
}
