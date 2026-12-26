#[path = "../../core/tests/common/mod.rs"]
mod common;
use anyhow::Result;
use vweapons_renderer::{Engine, Options};
#[test]
fn cached_model_reloads_after_replacement() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("sample.ydr");
    common::preview_assets(dir.path(), false)?;
    let mut engine = Engine::default();
    let options = Options {
        cpu: true,
        size: [32, 32],
        ..Default::default()
    };
    engine.render(path.clone(), &options)?;
    std::fs::write(&path, b"truncated")?;
    assert!(engine.render(path.clone(), &options).is_err());
    common::preview_assets(dir.path(), false)?;
    assert_eq!(engine.render(path, &options)?.0.triangles, 1);
    Ok(())
}

#[test]
fn cached_model_notices_added_and_replaced_dictionaries_across_lods() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = mapped_asset(dir.path(), 0)?;
    let ytd = dir.path().join("sample.ytd");
    let shared = dir.path().join("shared.ytd");
    let data = std::fs::read(&ytd)?;
    std::fs::remove_file(&ytd)?;
    let mut engine = Engine::default();
    let mut options = Options {
        cpu: true,
        ..Default::default()
    };
    let mut missing = |o: &Options| -> Result<bool> {
        let (info, _) = engine.render(path.clone(), o)?;
        Ok(info.missing.iter().any(|name| name == "diffuse"))
    };
    assert!(missing(&options)?);
    std::fs::write(&ytd, &data)?;
    assert!(!missing(&options)?);
    options.zoom = 0.7;
    assert!(!missing(&options)?);
    std::fs::write(&ytd, b"truncated")?;
    assert!(missing(&options)?);
    std::fs::rename(&ytd, &shared)?;
    std::fs::write(&shared, &data)?;
    assert!(!missing(&options)?);
    let modified = shared.metadata()?.modified()?;
    std::fs::write(&shared, vec![0; data.len()])?;
    std::fs::File::options()
        .write(true)
        .open(&shared)?
        .set_modified(modified)?;
    options.texture_revision += 1;
    assert!(missing(&options)?);
    Ok(())
}

#[test]
fn cpu_lod_validation_and_recovery() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("sample.ydr");
    common::preview_assets(dir.path(), true)?;
    let mut e = Engine::default();
    let mut o = Options {
        cpu: true,
        ..Default::default()
    };
    assert!(e.render(path.clone(), &o).is_err());
    common::preview_assets(dir.path(), false)?;
    let (info, frame) = e.render(path.clone(), &o)?;
    assert_eq!(frame.pixels.len(), 384 * 384 * 4);
    assert_eq!(info.available, [0, 1]);
    assert_eq!(info.lod, 0);
    assert_eq!(info.triangles, 1);
    assert_eq!(info.vertices, 3);
    assert!(
        frame
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] > 120 && p[1] < 50)
    );
    o.zoom = 0.7;
    assert_eq!(e.render(path.clone(), &o)?.0.lod, 1);
    o.lod = Some(0);
    o.hidden.push(0);
    let (info, empty) = e.render(path.clone(), &o)?;
    assert_eq!(info.lod, 0);
    assert_eq!(empty.pixels.len(), 384 * 384 * 4);
    assert!(
        empty
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| p == &empty.pixels[..4])
    );
    o.size = [u32::MAX, 1];
    assert!(e.render(path.clone(), &o).is_err());
    o.size = [32, 32];
    o.zoom = f32::NAN;
    assert!(e.render(path, &o).is_err());
    Ok(())
}
#[test]
#[ignore = "requires a graphics adapter"]
fn gpu_controls_and_readback() -> Result<()> {
    let dir = tempfile::tempdir()?;
    common::preview_assets(dir.path(), false)?;
    let path = dir.path().join("sample.ydr");
    let mut e = Engine::default();
    let mut o = Options {
        size: [317, 239],
        ..Default::default()
    };
    let mut draw = |o: &Options| -> Result<Vec<u8>> {
        let (info, img) = e.render(path.clone(), o)?;
        assert!(!info.device.starts_with("CPU"), "{}", info.device);
        assert_eq!(img.pixels.len(), (o.size[0] * o.size[1] * 4) as usize);
        assert_eq!(info.samples, if o.aa { 4 } else { 1 });
        assert!(info.memory <= o.mb * 1024 * 1024);
        Ok(img.pixels)
    };
    let lit = draw(&o)?;
    o.lod = Some(1);
    assert_eq!(lit, draw(&o)?);
    o.lod = None;
    assert_eq!(lit, draw(&o)?);
    assert!(
        lit.as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] > 120 && p[1] < 90)
    );
    let mut hdr = [[0.; 4]; 9];
    hdr[0] = [0., 0., 0., 1.];
    o.environment = Some(hdr);
    assert_ne!(lit, draw(&o)?);
    o.environment = None;
    o.azimuth = 2;
    assert_ne!(lit, draw(&o)?);
    o.azimuth = 0;
    o.intensity = 0;
    assert_ne!(lit, draw(&o)?);
    o.intensity = 100;
    o.background = 4;
    let clear = draw(&o)?;
    assert!(clear.as_chunks::<4>().0.iter().any(|p| p[3] == 0));
    assert!(clear.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
    o.background = 0;
    assert_eq!(lit, draw(&o)?);
    for preset in [1, 2] {
        o.preset = preset;
        assert_ne!(lit, draw(&o)?);
    }
    o.preset = 0;
    for i in 1..9 {
        o.channel = i;
        assert_ne!(lit, draw(&o)?);
    }
    o.channel = 0;
    o.shadows = false;
    o.wire = true;
    let wire = draw(&o)?;
    assert_ne!(lit, wire);
    o.aa = false;
    assert_ne!(draw(&o)?, wire);
    o.wire = false;
    o.hidden.push(0);
    let blank = draw(&o)?;
    assert!(blank.as_chunks::<4>().0.iter().all(|p| p == &blank[..4]));
    for bg in 1..4 {
        o.background = bg;
        assert_ne!(blank, draw(&o)?);
    }
    o.hidden.clear();
    o.background = 0;
    o.aa = true;
    o.shadows = true;
    assert_eq!(lit, draw(&o)?);
    o.pan = [0.2, -0.1];
    o.yaw = 0.5;
    o.pitch = 0.4;
    o.zoom = 1.2;
    assert_ne!(lit, draw(&o)?);
    o.transient = true;
    o.size = [3840, 2160];
    let _ = draw(&o)?;
    o.aa = false;
    o.mb = 128;
    let _ = draw(&o)?;
    Ok(())
}

fn mapped_asset(dir: &std::path::Path, bucket: u8) -> Result<std::path::PathBuf> {
    use std::io::{Read, Write};
    common::preview_assets(dir, false)?;
    let path = dir.join("sample.ydr");
    let bytes = std::fs::read(&path)?;
    let mut data = vec![];
    flate2::read::DeflateDecoder::new(&bytes[16..]).read_to_end(&mut data)?;
    // Exporter uses Data2 and stores material parameters in system memory.
    data.copy_within(384..392, 400);
    data[384..392].fill(0);
    for (at, pos) in [
        (16, 544),
        (560, 584),
        (584, 600),
        (600, 640),
        (648, 704),
        (664, 768),
        (680, 832),
        (744, 900),
        (808, 920),
        (872, 940),
        (200, 960),
    ] {
        data[at..at + 8].copy_from_slice(&(0x50000000u64 + pos).to_le_bytes());
    }
    data[568] = 1;
    data[608] = 77;
    data[616] = 3;
    data[617] = bucket;
    for (at, hash) in [(688, 4059966321u32), (692, 1186448975), (696, 1619499462)] {
        data[at..at + 4].copy_from_slice(&hash.to_le_bytes());
    }
    data[900..907].copy_from_slice(b"diffuse");
    data[920..926].copy_from_slice(b"normal");
    data[940..944].copy_from_slice(b"spec");
    let mut encoder =
        flate2::write::DeflateEncoder::new(bytes[..16].to_vec(), flate2::Compression::fast());
    encoder.write_all(&data)?;
    std::fs::write(&path, encoder.finish()?)?;
    Ok(path)
}
#[test]
fn secondary_buffer_and_shared_dictionary() -> Result<()> {
    let d = tempfile::tempdir()?;
    let path = mapped_asset(d.path(), 2)?;
    let shared = d.path().join("shared.ytd");
    std::fs::rename(d.path().join("sample.ytd"), &shared)?;
    let mesh = vweapons_core::Mesh::load(&path, 0, 1024)?;
    assert_eq!(mesh.materials[0].maps, ["diffuse", "normal", "spec"]);
    assert_eq!(mesh.materials[0].bucket, 2);
    assert_eq!(mesh.textures.len(), 1);
    std::fs::copy(&shared, d.path().join("ambiguous.ytd"))?;
    assert!(
        vweapons_core::Mesh::load(&path, 0, 1024)?
            .textures
            .is_empty()
    );
    Ok(())
}
#[test]
#[ignore = "requires a graphics adapter"]
fn missing_material_and_alpha_passes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut engine = Engine::default();
    for bucket in 0..4 {
        let sub = dir.path().join(bucket.to_string());
        let path = mapped_asset(&sub, bucket)?;
        let mut o = Options {
            size: [128, 128],
            ..Default::default()
        };
        let (info, img) = engine.render(path.clone(), &o)?;
        assert_eq!(info.size, o.size);
        assert_eq!(info.missing, ["normal", "spec"]);
        assert!(
            img.pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[0] > 120 && p[1] < 90)
        );
        o.highlight = true;
        let (_, marked) = engine.render(path, &o)?;
        assert!(
            marked
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[0] == 255 && p[1] == 0 && p[2] > 180)
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires a graphics adapter, VWS_TEST_EXE and VWS_TEST_STREAM"]
fn render_stream_in_worker() -> Result<()> {
    use anyhow::{Context, ensure};
    let root = std::env::var_os("VWS_TEST_STREAM").context("Set VWS_TEST_STREAM")?;
    let exe = std::env::var_os("VWS_TEST_EXE").context("Set VWS_TEST_EXE")?;
    let mut session = vweapons_renderer::Session::with_executable(exe.into());
    let mut count = 0;
    let mut unresolved = 0;
    let opts = Options {
        size: [321, 256],
        ..Default::default()
    };
    for item in walkdir::WalkDir::new(root) {
        let entry = item?;
        let path = entry.path();
        if !entry.file_type().is_file()
            || !path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("ydr"))
        {
            continue;
        }
        let (report, img) = session
            .render(path.to_owned(), opts.clone())
            .with_context(|| path.display().to_string())?;
        ensure!(
            report.size == opts.size && !report.device.starts_with("CPU"),
            "{} fell back to {}",
            path.display(),
            report.device
        );
        ensure!(
            img.pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p != &img.pixels[..4]),
            "Blank frame for {}",
            path.display()
        );
        count += 1;
        unresolved += usize::from(!report.missing.is_empty());
    }
    ensure!(count > 0, "No models encountered");
    eprintln!("Rendered {count} models on GPU, {unresolved} with unresolved maps");
    Ok(())
}

#[test]
#[ignore = "requires a graphics adapter"]
fn transparent_pixels_respect_the_draw_bucket() -> Result<()> {
    use std::io::{Read, Write};
    let dir = tempfile::tempdir()?;
    let mut engine = Engine::default();
    for bucket in 0..4 {
        let sub = dir.path().join(bucket.to_string());
        let path = mapped_asset(&sub, bucket)?;
        let ytd = sub.join("sample.ytd");
        let mut o = Options {
            size: [128, 128],
            pitch: 0.,
            aa: false,
            pick: Some([0.2, -0.2]),
            ..Default::default()
        };
        let (info, original) = engine.render(path.clone(), &o)?;
        assert!(!info.device.starts_with("CPU"), "{}", info.device);
        assert_eq!(info.picked, Some(0));
        assert!(
            original
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[0] > 120)
        );
        let bytes = std::fs::read(&ytd)?;
        let mut data = vec![];
        flate2::read::DeflateDecoder::new(&bytes[16..]).read_to_end(&mut data)?;
        // Set DXT5 endpoint zero to fully transparent. Leave red RGB intact.
        for block in data[512..].as_chunks_mut::<16>().0 {
            block[0] = 0;
        }
        let mut encoder =
            flate2::write::DeflateEncoder::new(bytes[..16].to_vec(), flate2::Compression::fast());
        encoder.write_all(&data)?;
        std::fs::write(&ytd, encoder.finish()?)?;
        std::fs::File::options()
            .write(true)
            .open(&ytd)?
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(100))?;
        let (info, img) = engine.render(path.clone(), &o)?;
        assert!(!info.device.starts_with("CPU"), "{}", info.device);
        assert_eq!(info.picked, (bucket == 0).then_some(0));
        assert_eq!(img.pixels.len(), 128 * 128 * 4);
        assert_eq!(
            img.pixels.as_chunks::<4>().0.iter().any(|p| p[0] > 120),
            bucket == 0
        );
        o.channel = 1;
        let (info, rgb) = engine.render(path.clone(), &o)?;
        assert_eq!(info.picked, Some(0));
        assert!(rgb.pixels.as_chunks::<4>().0.iter().any(|p| p[0] > 120));
        o.channel = 0;
        o.highlight = true;
        assert_eq!(engine.render(path.clone(), &o)?.0.picked, Some(0));
        o.hidden.push(0);
        assert_eq!(engine.render(path, &o)?.0.picked, None);
    }
    Ok(())
}

#[test]
fn library_index_preserves_lookup_and_recovers_from_invalid_entries() -> Result<()> {
    use vweapons_core::Mesh;
    let source = tempfile::tempdir()?;
    let library = tempfile::tempdir()?;
    let model = mapped_asset(source.path(), 0)?;
    std::fs::rename(
        source.path().join("sample.ytd"),
        library.path().join("shared.ytd"),
    )?;
    let load = || Mesh::load_with_maps(&model, 0, 4096, None, Some(library.path()));
    let expected = load()?.textures["diffuse"].pixels.clone();
    Mesh::index_library(library.path())?;
    assert!(Mesh::index_library(library.path()).is_err());
    assert_eq!(load()?.textures["diffuse"].pixels, expected);
    for invalid in [
        "{",
        "{}",
        "{\"diffuse\":\"../outside.ytd\"}",
        "{\"diffuse\":\"missing.ytd\"}",
    ] {
        std::fs::write(library.path().join("textures.json"), invalid)?;
        assert_eq!(load()?.textures["diffuse"].pixels, expected);
    }
    Ok(())
}

#[test]
#[ignore = "requires built studio and a graphics adapter"]
fn native_display_rows_and_1440p_latency() -> Result<()> {
    use std::time::Instant;
    let exe = std::env::var_os("VWS_TEST_EXE").expect("Set VWS_TEST_EXE");
    let file = std::env::var_os("VWS_TEST_MODEL").expect("Set VWS_TEST_MODEL");
    let mut viewer = vweapons_renderer::Session::with_executable(exe.clone().into());
    let mut options = Options {
        size: [317, 123],
        bgra: true,
        ..Default::default()
    };
    let dir = tempfile::tempdir()?;
    common::preview_assets(dir.path(), false)?;
    let sample = dir.path().join("sample.ydr");
    for cpu in [false, true] {
        options.cpu = cpu;
        let (_, native) = viewer.render(sample.clone(), options.clone())?;
        let (_, rgba) = Engine::default().render(
            sample.clone(),
            &Options {
                bgra: false,
                ..options.clone()
            },
        )?;
        let [w, h] = if cpu { [384, 384] } else { options.size };
        assert_eq!(native.pixels.len(), (w * h * 4) as usize);
        assert_eq!(native.pixels.len(), rgba.pixels.len());
        for (bg, rg) in native
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(rgba.pixels.as_chunks::<4>().0)
        {
            assert_eq!(*bg, [rg[2], rg[1], rg[0], rg[3]]);
        }
    }
    options.cpu = false;
    options.size = [2560, 1440];
    let mut times = Vec::new();
    for frame in 0..125 {
        options.yaw = frame as f32 * 0.02;
        let start = Instant::now();
        let (report, image) = viewer.render(file.clone().into(), options.clone())?;
        if frame >= 5 {
            times.push(start.elapsed());
        }
        assert!(!report.parts.is_empty() && !report.materials.is_empty());
        assert_eq!(report.size, options.size);
        assert_eq!(image.pixels.len(), 2560 * 1440 * 4);
    }
    times.sort();
    eprintln!(
        "1440p worker including IPC, 120 frames: median {:?}, p95 {:?}",
        times[60], times[113]
    );
    Ok(())
}

#[test]
#[ignore = "requires a graphics adapter"]
fn tiled_export_matches_full_frame() -> Result<()> {
    let dir = tempfile::tempdir()?;
    common::preview_assets(dir.path(), false)?;
    let path = dir.path().join("sample.ydr");
    let mut engine = Engine::default();
    for transparent in [false, true] {
        let mut opts = Options {
            size: [640, 360],
            yaw: 0.18,
            pan: [0.08, -0.09],
            background: if transparent { 4 } else { 0 },
            aa: !transparent,
            ..Default::default()
        };
        let (report, full) = engine.render(path.clone(), &opts)?;
        assert!(!report.device.starts_with("CPU"), "{}", report.device);
        assert_eq!(full.pixels.len(), 640 * 360 * 4);
        let mut tiles = Vec::new();
        opts.size[1] = 24;
        for i in 0..15 {
            opts.strip = Some([i, 15]);
            let (info, frame) = engine.render(path.clone(), &opts)?;
            assert!(info.memory < report.memory);
            tiles.extend(frame.pixels);
        }
        assert_eq!(tiles.len(), full.pixels.len());
        let different = tiles
            .iter()
            .zip(&full.pixels)
            .filter(|(a, b)| a.abs_diff(**b) > 1)
            .count();
        assert!(different < 16, "{different} changed bytes");
        opts.strip = Some([15, 15]);
        assert!(engine.render(path.clone(), &opts).is_err());
    }
    Ok(())
}
