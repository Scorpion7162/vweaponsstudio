//! Measure a supplied pack without modifying it. All outputs live in a temporary directory.
use anyhow::{Context, Result};
use std::{
    collections::BTreeMap,
    env,
    path::PathBuf,
    time::{Duration, Instant},
};
use vweapons_core::{BuildOptions, WeaponPackProject};

fn measure<T>(
    samples: &mut BTreeMap<&'static str, Vec<Duration>>,
    label: &'static str,
    f: impl FnOnce() -> Result<T>,
) -> Result<T> {
    let start = Instant::now();
    let value = f()?;
    samples.entry(label).or_default().push(start.elapsed());
    Ok(value)
}

fn main() -> Result<()> {
    let resource = PathBuf::from(
        env::args_os()
            .nth(1)
            .context("Pass a FiveM resource folder")?,
    );
    let mut samples = BTreeMap::new();
    for _ in 0..9 {
        let temp = tempfile::tempdir()?;
        let folder = temp.path().join("project");
        let project = measure(&mut samples, "Import", || {
            WeaponPackProject::import(&resource, &folder)
        })?;
        let reopened = measure(&mut samples, "Open project", || {
            WeaponPackProject::load(&folder)
        })?;
        assert_eq!(project, reopened);
        measure(&mut samples, "Recent project summary", || {
            WeaponPackProject::summary(&folder)
        })?;
        measure(&mut samples, "Validate assets", || {
            Ok(project.validation_warnings(&folder))
        })?;
        measure(&mut samples, "Compile preview", || project.compile())?;
        measure(&mut samples, "Save unchanged", || {
            project.autosave(&folder, 5)
        })?;
        measure(&mut samples, "Export folder", || {
            project.build(&folder, &temp.path().join("pack"), BuildOptions::default())
        })?;
        measure(&mut samples, "Export ZIP", || {
            project.build_zip(
                &folder,
                &temp.path().join("pack.zip"),
                BuildOptions::default(),
            )
        })?;
        if let Some(asset) = project
            .assets
            .iter()
            .find(|name| name.to_ascii_lowercase().ends_with(".ytd"))
        {
            measure(&mut samples, "Inspect first YTD", || {
                project.textures(&folder, asset)
            })?;
            measure(&mut samples, "Optimize first YTD + mips", || {
                project.optimise_ytd_with_mips(
                    &folder,
                    asset,
                    vweapons_core::TextureCompression::Dxt1,
                    50,
                )
            })?;
        }
    }
    for (label, mut times) in samples {
        times.sort();
        println!(
            "{label}: {:.2} ms median (9 runs)",
            times[4].as_secs_f64() * 1000.
        );
    }
    Ok(())
}
