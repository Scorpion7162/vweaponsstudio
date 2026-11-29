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

struct Texture {
    info: TextureInfo,
    offset: usize,
    graphics: usize,
    stride: usize,
    block: Option<usize>,
}

struct Resource {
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
    fn load(path: &Path) -> Result<Self> {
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
        let size = system + graphics;
        ensure!(
            system >= 64 && size <= 256 * 1024 * 1024,
            "Invalid or oversized texture resource"
        );
        let mut data = Vec::new();
        DeflateDecoder::new(input)
            .take(size as u64 + 1)
            .read_to_end(&mut data)?;
        ensure!(data.len() == size, "Unexpected resource size");
        Self::from_data(header, data, system, graphics, drawable)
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
            let format = read::<4>(metadata, offset + 0x58)?;
            let levels = read::<1>(metadata, offset + 0x5d)?[0];
            let pointer = u64::from_le_bytes(read(metadata, offset + 0x70)?);
            let graphics_offset = pointer
                .checked_sub(0x6000_0000)
                .filter(|offset| *offset < graphics as u64)
                .context("Invalid texture graphics pointer")?
                as usize;
            let block = match &format {
                b"DXT1" | b"ATI1" => Some(8),
                b"DXT3" | b"DXT5" | b"ATI2" => Some(16),
                _ => None,
            };
            let can_reduce = depth == 1
                && levels > 1
                && width >= 16
                && height >= 16
                && width.is_power_of_two()
                && height.is_power_of_two()
                && block.is_some_and(|bytes| stride == width as usize * bytes / 16);
            textures.push(Texture {
                info: TextureInfo {
                    index,
                    name,
                    width,
                    height,
                    levels,
                    can_reduce,
                    format: String::from_utf8_lossy(&format).into_owned(),
                    can_generate_mips: depth == 1
                        && levels > 0
                        && width >= 8
                        && height >= 8
                        && width.is_power_of_two()
                        && height.is_power_of_two()
                        && block.is_some_and(|bytes| stride == width as usize * bytes / 16),
                    can_convert: depth == 1 && matches!(&format, b"DXT1" | b"DXT3" | b"DXT5"),
                },
                offset,
                graphics: graphics_offset,
                stride,
                block,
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
        ensure!(
            info.can_generate_mips && info.levels <= 16,
            "Unsupported mipmap layout"
        );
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
        ensure!(
            start + old_size <= self.data.len(),
            "Invalid texture pixel bounds"
        );
        ensure!(
            !self.textures.iter().any(|other| {
                other.info.index != index
                    && (texture.graphics..texture.graphics + old_size).contains(&other.graphics)
            }),
            "This texture shares pixel storage with another texture"
        );

        let standalone = u32::from_le_bytes(read(&self.header, 4)?) == 13;
        let next_start = self
            .textures
            .iter()
            .filter(|other| other.graphics > texture.graphics)
            .map(|other| self.system + other.graphics)
            .min()
            .unwrap_or(self.data.len());
        let capacity = if standalone {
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
            let mut smaller = vec![0; w * h];
            for y in 0..h / 2 {
                for x in 0..w / 2 {
                    let offset = (y * 2 * w + x * 2) * 4;
                    for channel in 0..4 {
                        let base = offset + channel;
                        let sum = u16::from(rgba[base])
                            + u16::from(rgba[base + 4])
                            + u16::from(rgba[base + w * 4])
                            + u16::from(rgba[base + w * 4 + 4]);
                        smaller[(y * (w / 2) + x) * 4 + channel] = ((sum + 2) / 4) as u8;
                    }
                }
            }
            rgba = smaller;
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

    fn optimise(
        &mut self,
        index: usize,
        compression: TextureCompression,
        reduction: u8,
    ) -> Result<bool> {
        let texture = self
            .textures
            .get(index)
            .context("Texture no longer exists")?;
        use texpresso::Format;
        let info = &texture.info;
        let source = match info.format.as_str() {
            "DXT1" => Some(Format::Bc1),
            "DXT3" => Some(Format::Bc2),
            "DXT5" => Some(Format::Bc3),
            _ => None,
        };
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
        let block = texture.block.context("Unsupported texture format")?;
        ensure!(
            info.levels > 0
                && info.levels <= 16
                && width > 0
                && height > 0
                && texture.stride == width * block / 16,
            "Invalid texture layout"
        );
        let mip_lengths: Vec<_> = (0..info.levels)
            .map(|level| (texture.stride * height) >> (2 * level as usize))
            .collect();
        let total: usize = mip_lengths.iter().sum();
        let start = self.system + texture.graphics;
        let end = start + total;
        ensure!(
            end <= self.data.len(),
            "Texture pixels extend past the graphics block"
        );
        ensure!(
            !self.textures.iter().any(|other| other.info.index != index
                && (texture.graphics..texture.graphics + total).contains(&other.graphics)),
            "This texture shares pixel storage with another texture"
        );

        let new_width = width >> skip;
        let new_height = height >> skip;
        let mut new_stride = texture.stride >> skip;
        let mut pixels_start = start + mip_lengths[..skip as usize].iter().sum::<usize>();
        if convert {
            let from = source.context("Unsupported source compression")?;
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
            for level in skip..info.levels {
                let w = (width >> level).max(1);
                let h = (height >> level).max(1);
                let old_len = mip_lengths[level as usize];
                let new_len = (new_stride * new_height) >> (2 * (level - skip) as usize);
                if old_len != 0 && new_len != 0 {
                    ensure!(w * h <= 16 * 1024 * 1024, "Texture is too large to convert");
                    let mut compressed = vec![0; from.compressed_size(w, h)];
                    ensure!(old_len <= compressed.len(), "Unexpected mip size");
                    compressed[..old_len]
                        .copy_from_slice(&self.data[pixels_start..pixels_start + old_len]);
                    let mut rgba = vec![0; w * h * 4];
                    from.decompress(&compressed, w, h, &mut rgba);
                    if to == Format::Bc1 {
                        for pixel in rgba.chunks_exact_mut(4) {
                            pixel[3] = 255;
                        }
                    }
                    let mut encoded = vec![0; to.compressed_size(w, h)];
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
        Ok(Resource::load(&folder.join("assets").join(asset))?
            .textures
            .into_iter()
            .map(|t| t.info)
            .collect())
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
            changed |= resource.optimise(entry, compression, reduction)?;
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
        const MIN_MIP_LEVELS: u8 = 9;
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
            changed |= resource.optimise(index, compression, reduction)?;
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
        resource: Resource,
    ) -> Result<Vec<TextureInfo>> {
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
        let mut compressed = DeflateEncoder::new(staged.as_file_mut(), Compression::default());
        compressed.write_all(&resource.data)?;
        compressed.finish()?;
        staged.as_file().sync_all()?;
        let verified = Resource::load(staged.path())?;
        let backup = folder.join(".texture-backups");
        fs::create_dir_all(&backup)?;
        let original = backup.join(asset);
        if !original.exists() {
            let mut copy = tempfile::NamedTempFile::new_in(&backup)?;
            std::io::copy(&mut fs::File::open(&path)?, &mut copy)?;
            copy.as_file().sync_all()?;
            copy.persist_noclobber(original)?;
        }
        staged.persist(path)?;
        Ok(verified.textures.into_iter().map(|t| t.info).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mip_extension_halves_to_nine_levels() -> Result<()> {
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
                block: Some(8),
            }],
        };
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
