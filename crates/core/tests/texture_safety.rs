mod common;

use anyhow::Result;
use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};
use vweapons_core::{Mesh, TextureCompression, WeaponPackProject};

fn edit_dictionary(path: &Path, edit: impl FnOnce(&mut Vec<u8>)) -> Result<()> {
    let bytes = fs::read(path)?;
    let mut data = Vec::new();
    DeflateDecoder::new(&bytes[16..]).read_to_end(&mut data)?;
    edit(&mut data);
    let mut header = bytes[..16].to_vec();
    if data.len() == 1536 {
        header[12..16].copy_from_slice(&(1u32 << 26).to_le_bytes());
    }
    let mut writer = DeflateEncoder::new(header, Compression::fast());
    writer.write_all(&data)?;
    fs::write(path, writer.finish()?)?;
    Ok(())
}

fn two_surfaces(path: &Path, start: u64, first_levels: u8, second_levels: u8) -> Result<()> {
    edit_dictionary(path, |data| {
        data.resize(512 + 1024, 0);
        data[0x38] = 2;
        data[0x108..0x110].copy_from_slice(&0x5000_0040u64.to_le_bytes());
        data.copy_within(0x120..0x1b0, 0x40);
        data[0x68..0x70].copy_from_slice(&0x5000_01e0u64.to_le_bytes());
        data[0x1e0..0x1e6].copy_from_slice(b"second");
        data[0xb0..0xb8].copy_from_slice(&(0x6000_0000 + start).to_le_bytes());
        data[0x17d] = first_levels;
        data[0x9d] = second_levels;
    })
}

#[test]
fn edits_reject_overlapping_mip_chains_without_writing() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    let assets = root.join("assets");
    let asset = "sample.ytd";
    let path = assets.join(asset);
    let mut project = WeaponPackProject::new("Textures");
    project.assets.insert(asset.into());
    for (start, first_levels, second_levels) in [(256, 2, 2), (0, 2, 2), (256, 2, 1), (344, 4, 2)] {
        common::preview_assets(&assets, false)?;
        two_surfaces(&path, start, first_levels, second_levels)?;
        let original = fs::read(&path)?;
        for index in 0..2 {
            assert!(
                project
                    .generate_texture_mips(root, asset, index, true)
                    .is_err()
            );
            assert!(
                project
                    .optimise_textures(root, asset, Some(index), TextureCompression::Keep, 50)
                    .is_err()
            );
            assert!(
                project
                    .preview_resize(root, asset, index, 1, TextureCompression::Dxt1)
                    .is_err()
            );
        }
        assert!(
            project
                .optimise_ytd_with_mips(root, asset, TextureCompression::Keep, 50)
                .is_err()
        );
        assert_eq!(fs::read(&path)?, original);
        assert!(!root.join(".texture-backups").exists());
    }
    // An earlier volume's second slice can overlap an otherwise editable 2D surface.
    common::preview_assets(&assets, false)?;
    two_surfaces(&path, 320, 1, 2)?;
    edit_dictionary(&path, |data| data[0x174] = 2)?;
    let original = fs::read(&path)?;
    assert!(project.generate_texture_mips(root, asset, 1, true).is_err());
    assert_eq!(fs::read(&path)?, original);
    Ok(())
}

#[test]
fn adjacent_mip_chains_remain_editable() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    let assets = root.join("assets");
    common::preview_assets(&assets, false)?;
    let mut project = WeaponPackProject::new("Textures");
    project.assets.insert("sample.ytd".into());
    two_surfaces(&assets.join("sample.ytd"), 320, 2, 2)?;
    let textures = project.generate_texture_mips(root, "sample.ytd", 1, true)?;
    assert_eq!((textures[0].width, textures[1].width), (16, 8));
    Ok(())
}

#[test]
fn native_blocks_render_like_rgba_and_reject_truncated_data() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("sample.ydr");
    common::preview_assets(dir.path(), false)?;
    for bc1 in [false, true] {
        if bc1 {
            edit_dictionary(&path.with_extension("ytd"), |data| {
                data[374] = 8;
                data[376..380].copy_from_slice(b"DXT1");
                for block in data[512..].as_chunks_mut::<8>().0 {
                    *block = [0, 248, 0, 0, 0, 0, 0, 0];
                }
            })?;
        }
        for limit in [16, 8] {
            let load = |native| Mesh::load_maps(&path, 0, 4096, None, None, limit, native);
            let expected = load(false)?.render(0., 0., 1.)?;
            let mut mesh = load(true)?;
            assert!(mesh.textures["diffuse"].pixels.is_empty());
            assert_eq!(mesh.blocks["diffuse"].bc1, bc1);
            assert_eq!(mesh.render(0., 0., 1.)?.pixels, expected.pixels);
            mesh.blocks.get_mut("diffuse").unwrap().data.truncate(1);
            assert!(mesh.render(0., 0., 1.).is_err());
            mesh.render_visible(0., 0., 1., &[0], [0.; 2])?;
        }
    }
    Ok(())
}

#[test]
fn library_index_requires_a_usable_texture_before_publication() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let index = root.join("textures.json");
    fs::write(root.join("broken.ytd"), b"invalid")?;
    assert!(Mesh::index_library(root).is_err());
    assert!(!index.exists());
    for offset in [
        464, // Empty name
        376, // Unsupported format
        403, // Invalid graphics pointer
    ] {
        common::preview_assets(root, false)?;
        edit_dictionary(&root.join("sample.ytd"), |data| data[offset] = 0)?;
        assert!(Mesh::index_library(root).is_err());
        assert!(!index.exists());
    }
    common::preview_assets(root, false)?;
    // A complete system section can advertise names without any pixel data.
    let path = root.join("sample.ytd");
    edit_dictionary(&path, |data| data.truncate(512))?;
    assert!(Mesh::index_library(root).is_err());
    assert!(!index.exists());
    fs::rename(path, root.join("a_truncated.ytd"))?;
    common::preview_assets(root, false)?;
    Mesh::index_library(root)?;
    let published = fs::read(&index)?;
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&published)?,
        serde_json::json!({"diffuse":"sample.ytd"})
    );
    assert!(Mesh::index_library(root).is_err());
    assert_eq!(fs::read(&index)?, published);
    Ok(())
}
