use super::*;
use std::io::{BufWriter, Write};

// PQ is absolute. For HLG assume the 1000 nit reference display and gamma 1.2.
fn linear(x: f64, hlg: bool) -> f64 {
    if hlg {
        let a = 0.17883277;
        let b = 0.28466892;
        let c = 0.55991073;
        if x <= 0.5 {
            x * x / 3.
        } else {
            (((x - c) / a).exp() + b) / 12.
        }
    } else {
        let t = x.powf(32. / 2523.);
        10000.
            * ((t - 3424. / 4096.).max(0.) / (2413. / 128. - 2392. / 128. * t)).powf(16384. / 2610.)
    }
}
fn map([r, g, b]: [f64; 3], hlg: bool) -> [f64; 3] {
    let y = r * 0.2627 + g * 0.678 + b * 0.0593;
    let nits = if hlg { 1000. * y.powf(0.2) } else { 1. };
    let l = y * nits / 100.;
    // Luminance-preserving shoulder above 60 nits, then linear Rec.2020 to Rec.709.
    let k = if l > 0.6 {
        (1. - 0.16 / (l - 0.2)) / l
    } else {
        1.
    } * nits
        / 100.;
    [
        1.660491 * r - 0.587641 * g - 0.072850 * b,
        -0.124550 * r + 1.1329 * g - 0.00835 * b,
        -0.018151 * r - 0.100579 * g + 1.11873 * b,
    ]
    .map(|v| {
        let x = (v * k).clamp(0., 1.);
        if x < 0.018 {
            4.5 * x
        } else {
            1.099 * x.powf(0.45) - 0.099
        }
    })
}
pub(super) fn filter(dir: &Path, i: &Info, p: &Progress) -> Result<String> {
    let v = i.video();
    if !i.hdr()
        || v.color_space != "bt2020nc"
        || v.color_primaries != "bt2020"
        || !matches!(v.color_range.as_str(), "tv" | "pc")
        || v.side_data_list
            .iter()
            .any(|d| d.to_string().contains("DOVI"))
    {
        return Err(HDR.into());
    }
    let hlg = v.color_transfer == "arib-std-b67";
    let mut lut = BufWriter::new(fs::File::create(dir.join("sdr.cube")).map_err(io)?);
    const N: usize = 65;
    writeln!(lut, "LUT_3D_SIZE {N}").map_err(io)?;
    let levels: [f64; N] = std::array::from_fn(|n| linear(n as f64 / (N - 1) as f64, hlg));
    for b in levels {
        p.check()?;
        for g in levels {
            for r in levels {
                let [x, y, z] = map([r, g, b], hlg);
                writeln!(lut, "{x:.7} {y:.7} {z:.7}").map_err(io)?;
            }
        }
    }
    lut.flush().map_err(io)?;
    Ok(format!(
        "scale=in_color_matrix=bt2020:in_range={}:out_range=full,format=gbrp16le,lut3d=file=sdr.cube:interp=tetrahedral,scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,sidedata=mode=delete:type=MASTERING_DISPLAY_METADATA,sidedata=mode=delete:type=CONTENT_LIGHT_LEVEL,setparams=range=tv:color_primaries=bt709:color_trc=bt709:colorspace=bt709",
        v.color_range
    ))
}
#[test]
fn pq_hlg_reference_points() {
    assert!((linear(0.50807842, false) - 100.).abs() < 0.001);
    assert!((linear(1., true) - 1.).abs() < 1e-6);
    assert_eq!(map([0.; 3], false), [0.; 3]);
    let mid = map([18.; 3], false);
    assert!((mid[0] - 0.409).abs() < 0.002);
    assert!(map([1000.; 3], false)[0] > map([100.; 3], false)[0]);
}
