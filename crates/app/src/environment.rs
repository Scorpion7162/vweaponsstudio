use crate::{Editor, JobResult};
use anyhow::{Context, Result, ensure};
use image::ImageDecoder;
use std::{io::BufReader, path::Path};

type Probe = [[f32; 4]; 9];

fn decode(path: &Path) -> Result<Probe> {
    let file = std::fs::File::open(path)?;
    ensure!(
        file.metadata()?.len() <= 64 * 1024 * 1024,
        "HDR file exceeds 64 MiB"
    );
    let decoder = image::codecs::hdr::HdrDecoder::new(BufReader::new(file))?;
    let (w, h) = decoder.dimensions();
    ensure!(
        (4..=4096).contains(&w) && h == w / 2 && w.is_multiple_of(2),
        "Use a 2:1 Radiance HDR panorama up to 4096 × 2048"
    );
    let mut pixels = vec![0u8; decoder.total_bytes() as usize];
    decoder.read_image(&mut pixels)?;
    let mut sums = [[0f64; 3]; 9];
    let mut total = 0.;
    // Integrate the equirectangular panorama with solid-angle weighting.
    let columns = (0..w)
        .map(|x| ((f64::from(x) + 0.5) * std::f64::consts::TAU / f64::from(w)).sin_cos())
        .collect::<Vec<_>>();
    use rayon::prelude::*;
    let rows = pixels
        .par_chunks_exact(w as usize * 12)
        .enumerate()
        .map(|(row, scanline)| {
            let mut sums = [[0f64; 3]; 9];
            let mut total = 0.;
            let (s, z) = ((row as f64 + 0.5) * std::f64::consts::PI / f64::from(h)).sin_cos();
            for (&(sin, cos), rgb) in columns.iter().zip(scanline.as_chunks::<12>().0) {
                let (x, y) = (cos * s, sin * s);
                let color = std::array::from_fn::<_, 3, _>(|i| {
                    f64::from(f32::from_ne_bytes(rgb.as_chunks::<4>().0[i])).clamp(0., 65504.)
                });
                total += s;
                let basis = [
                    1.,
                    3. * y,
                    3. * z,
                    3. * x,
                    15. * x * y,
                    15. * y * z,
                    1.25 * (3. * z * z - 1.),
                    15. * x * z,
                    3.75 * (x * x - y * y),
                ];
                for (sum, weight) in sums.iter_mut().zip(basis) {
                    for (channel, value) in sum.iter_mut().zip(color) {
                        *channel += value * weight * s;
                    }
                }
            }
            (sums, total)
        })
        .collect::<Vec<_>>();
    for (row, weight) in rows {
        total += weight;
        for (sum, value) in sums.as_flattened_mut().iter_mut().zip(row.as_flattened()) {
            *sum += value;
        }
    }
    let mut probe = sums.map(|rgb| {
        [
            (rgb[0] / total) as f32,
            (rgb[1] / total) as f32,
            (rgb[2] / total) as f32,
            0.,
        ]
    });
    probe[0][3] = 1.;
    Ok(probe)
}

impl Editor {
    pub fn load_environment(&mut self) -> Result<()> {
        let generation = self.preview_generation;
        self.pick(
            || {
                rfd::FileDialog::new()
                    .set_title("Choose a 2:1 Radiance panorama")
                    .add_filter("Radiance HDR", &["hdr"])
                    .pick_file()
            },
            move |e, path| {
                e.job = Some(Box::new(move || {
                    let probe = decode(&path)?;
                    Ok(JobResult::DialogCompleted(Box::new(move |e| {
                        ensure!(generation == e.preview_generation, "Preview changed");
                        let viewer = e.viewer().context("Open a model first")?;
                        viewer.options.environment = Some(probe);
                        viewer.dirty = true;
                        e.status = "HDR lighting applied".into();
                        Ok(())
                    })))
                }));
                Ok(())
            },
        )
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn radiance_probe_is_bounded_and_preserves_highlights() -> anyhow::Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("studio.hdr");
        let write_hdr = |w, h, pixels| {
            let mut bytes =
                format!("#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y {h} +X {w}\n").into_bytes();
            bytes.extend_from_slice(&[128, 64, 32, 130].repeat(pixels));
            std::fs::write(&path, bytes)
        };
        write_hdr(64, 32, 64 * 32)?;
        let probe = super::decode(&path)?;
        assert_eq!(probe[0], [2., 1., 0.5, 1.]);
        assert!(probe[1..].iter().flatten().all(|c| c.abs() < 0.01));
        for (w, h, pixels) in [
            (1, 1, 1),
            (64, 16, 64 * 16),
            (65, 32, 65 * 32),
            (8192, 4096, 0),
        ] {
            write_hdr(w, h, pixels)?;
            assert_eq!(
                super::decode(&path).unwrap_err().to_string(),
                "Use a 2:1 Radiance HDR panorama up to 4096 × 2048"
            );
        }
        write_hdr(64, 32, 0)?;
        assert!(matches!(
            super::decode(&path).unwrap_err().downcast_ref::<image::ImageError>(),
            Some(image::ImageError::IoError(err)) if err.kind() == std::io::ErrorKind::UnexpectedEof
        ));
        Ok(())
    }
}
