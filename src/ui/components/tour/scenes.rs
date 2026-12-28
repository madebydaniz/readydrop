//! Static poses in the 600 × 280 design space. Fixed angles are baked into the transparent sprites.
use super::{
    documents,
    scene::{Actor, Scene, drawing, pic, tag},
};
use gpui::{Image, ImageFormat};
use std::sync::{Arc, LazyLock};

pub fn topic_icon(n: usize) -> Arc<Image> {
    match n {
        0 => art!("explore/folder"),
        1 => art!("explore/pin"),
        2 => art!("explore/lake"),
        3 => art!("explore/pdf"),
        4 => art!("explore/scan"),
        5 => art!("explore/video"),
        _ => art!("archive"),
    }
}

pub const COLLECT: Scene = Scene::Layers(&[
    pic(
        |_| art!("explore/folder-ccw8"),
        144.,
        151.,
        119.368,
        103.263,
    ),
    pic(|_| art!("explore/folder-cw8"), 456., 151., 119.368, 103.263),
    pic(
        |dark| {
            if dark {
                art!("shelf-night")
            } else {
                art!("shelf-day")
            }
        },
        300.,
        141.,
        230.,
        237.419,
    ),
    pic(|_| art!("explore/lake-ccw12"), 280., 121., 133.664, 109.385).move_by(
        [-134., 17.],
        0.75,
        130,
        1030,
        false,
    ),
    pic(|_| art!("explore/pdf-cw9"), 326., 152., 102.518, 117.781).move_by(
        [122., -10.],
        0.85,
        630,
        1520,
        false,
    ),
    pic(|_| art!("explore/plus"), 361., 199., 61., 61.).pop(1350),
]);

pub const PASTE: Scene = Scene::Layers(&[
    pic(
        |_| art!("explore/clipboard-ccw8"),
        270.,
        137.,
        227.06,
        258.656,
    ),
    pic(|_| art!("explore/bay-cw9"), 336., 151., 194.301, 155.363).move_by(
        [71., 12.],
        0.87,
        210,
        1060,
        false,
    ),
    pic(|_| art!("explore/link"), 390., 195., 77., 77.).pop(900),
]);

pub const REVIEW: Scene = Scene::Layers(&[
    pic(|_| art!("explore/listing"), 191., 145., 197., 148.614),
    pic(|_| art!("explore/grid"), 409., 145., 197., 148.614),
    pic(|_| art!("explore/arrow"), 300., 145., 62., 62.),
    pic(|_| art!("explore/pointer-ccw4"), 449., 186., 47.808, 55.423).move_by(
        [-215., -13.],
        1.,
        160,
        1190,
        false,
    ),
]);

pub const DRAG: Scene = Scene::Layers(&[
    pic(
        |dark| {
            if dark {
                art!("shelf-night")
            } else {
                art!("shelf-day")
            }
        },
        185.,
        142.,
        201.,
        207.484,
    ),
    pic(|_| art!("plan"), 183., 139., 73., 93.857),
    pic(|_| art!("explore/folder"), 412., 149., 187., 154.193),
    pic(|_| art!("explore/bay-ccw12"), 390., 108., 131.398, 107.531).move_by(
        [-208., -7.],
        1.,
        420,
        1500,
        false,
    ),
    pic(|_| art!("explore/notes-cw10"), 436., 124., 85.897, 102.379).move_by(
        [-208., -7.],
        1.,
        420,
        1500,
        false,
    ),
    pic(|_| art!("pointer"), 432., 155., 44., 52.462).move_by([-208., -7.], 1., 420, 1500, false),
    pic(|_| art!("explore/plus"), 454., 171., 45., 45.).pop(1430),
]);

pub const DOCK: Scene = Scene::Layers(&[
    pic(|_| art!("explore/screen"), 300., 142., 333., 209.371),
    pic(
        |dark| {
            if dark {
                art!("shelf-night")
            } else {
                art!("shelf-day")
            }
        },
        401.,
        139.,
        117.,
        120.774,
    )
    .move_by([-112., 0.], 1., 50, 1000, false),
    pic(|_| art!("plan"), 401., 138., 44., 56.571).move_by([-112., 0.], 1., 50, 1000, false),
    pic(|_| art!("explore/handle"), 446., 144., 50., 102.273).pop(990),
    pic(|_| art!("pointer"), 454., 164., 43., 51.269).move_by([-121., 0.], 1., 50, 1000, false),
]);

pub const PIN: Scene = Scene::Layers(&[
    pic(
        |dark| {
            if dark {
                art!("shelf-night")
            } else {
                art!("shelf-day")
            }
        },
        300.,
        143.,
        239.,
        246.71,
    ),
    pic(
        |_| art!("explore/sunset-ccw11"),
        293.,
        132.,
        165.212,
        134.316,
    ),
    pic(|_| art!("explore/plan-cw11"), 326., 145., 95.759, 113.518),
    pic(|_| art!("explore/pin-cw13"), 374., 79., 109.2, 109.2).pop(630),
]);

pub const HISTORY: Scene = Scene::Layers(&[
    pic(
        |dark| {
            if dark {
                art!("explore/shelf-night-ccw11")
            } else {
                art!("explore/shelf-day-ccw11")
            }
        },
        238.,
        143.,
        234.708,
        239.923,
    ),
    pic(|_| art!("explore/notes-ccw11"), 228., 138., 96.987, 114.973),
    pic(
        |dark| {
            if dark {
                art!("explore/shelf-night-cw5")
            } else {
                art!("explore/shelf-day-cw5")
            }
        },
        337.,
        146.,
        243.419,
        250.194,
    ),
    pic(|_| art!("explore/lake-cw5"), 337., 139., 147.611, 114.091),
    pic(|_| art!("explore/history"), 397., 193., 90., 90.).pop(220),
]);

pub const RENAME: Scene = Scene::Layers(&[
    pic(|_| art!("explore/bay-ccw14"), 202., 150., 186.013, 154.832),
    pic(|_| art!("explore/sunset-ccw4"), 199., 125., 162.887, 124.48),
    pic(|_| art!("explore/lake-cw8"), 190., 107., 162.845, 129.221),
    pic(|_| art!("explore/name"), 360., 143., 248., 150.394).move_by(
        [20., 0.],
        0.98,
        200,
        970,
        false,
    ),
    pic(|_| art!("explore/check"), 452., 196., 66., 66.).pop(850),
]);

pub const TRANSFER: Scene = Scene::Layers(&[
    pic(
        |_| art!("explore/folder-ccw5"),
        185.,
        141.,
        192.632,
        163.816,
    ),
    pic(|_| art!("explore/folder-cw5"), 415., 141., 192.632, 163.816),
    pic(|_| art!("explore/arrow"), 300., 137., 62., 62.),
    pic(|_| art!("explore/plan-cw5"), 420., 129., 92.263, 113.754).move_by(
        [-226., 0.],
        1.,
        300,
        1430,
        false,
    ),
    pic(|_| art!("explore/copy"), 450., 185., 69., 69.).pop(1340),
]);

pub const QUICK: Scene = Scene::Layers(&[
    pic(|_| art!("explore/pdf-ccw11"), 208., 144., 174.737, 198.737),
    pic(|_| art!("explore/plan-cw11"), 391., 144., 169.42, 200.839),
    pic(|_| art!("explore/lake"), 300., 137., 224., 164.531),
    pic(|_| art!("explore/bolt-ccw3"), 373., 187., 99.17, 99.17).pop(460),
]);

pub const RESIZE: Scene = Scene::Layers(&[
    pic(|_| art!("explore/shrink"), 298., 138., 253., 204.215),
    pic(|_| art!("explore/sunset"), 299., 138., 176., 129.274).move_by(
        [0., 0.],
        1.47,
        220,
        1210,
        false,
    ),
    pic(|_| art!("explore/size"), 382., 187., 81., 81.).pop(1150),
    tag("1200 px", 296., 213., 101.),
]);

pub const CONVERT: Scene = Scene::Layers(&[
    pic(|_| art!("explore/lake"), 182., 119., 190., 139.558),
    pic(|_| art!("explore/lake"), 418., 119., 190., 139.558),
    pic(|_| art!("explore/arrow"), 300., 120., 62., 62.),
    tag("PNG", 182., 209., 94.),
    tag("WebP", 418., 209., 94.),
]);

pub const COMPRESS: Scene = Scene::Layers(&[
    pic(|_| art!("explore/bay"), 186., 118., 194., 142.496),
    pic(|_| art!("explore/bay"), 416., 118., 151.32, 111.147).move_by(
        [0., 0.],
        1.3,
        210,
        1240,
        false,
    ),
    pic(|_| art!("explore/arrow"), 300., 118., 62., 62.),
    tag("4.8 MB", 186., 217., 105.),
    tag("1.6 MB", 416., 217., 105.),
    pic(|_| art!("explore/size"), 472., 157., 58., 58.).pop(1090),
]);

pub const STRIP: Scene = Scene::Layers(&[
    pic(|_| art!("explore/sunset-ccw6"), 226., 140., 285.42, 222.451),
    drawing(documents::metadata, 1420),
]);

pub const IMAGES: Scene = Scene::Layers(&[
    pic(|_| art!("explore/bay-ccw9"), 191., 181., 154.558, 123.584),
    pic(|_| art!("explore/sunset-ccw2"), 191., 137., 142.69, 107.018),
    pic(|_| art!("explore/lake-cw8"), 195., 98., 153.009, 121.416),
    pic(|_| art!("explore/arrow"), 300., 137., 62., 62.),
    pic(|_| art!("explore/pdf"), 402., 140., 165., 199.737).move_by(
        [-100., -5.],
        0.72,
        250,
        1230,
        true,
    ),
    pic(|_| art!("explore/check"), 455., 192., 68., 68.).pop(1120),
]);

pub const MERGE: Scene = Scene::Layers(&[
    pic(|_| art!("explore/pdf-ccw11"), 167., 135., 151.681, 172.515),
    pic(|_| art!("explore/pdf-cw7"), 229., 150., 143.684, 166.895),
    pic(|_| art!("explore/arrow"), 312., 137., 62., 62.),
    pic(|_| art!("explore/pdf"), 416., 139., 162., 196.105).move_by(
        [-38., 0.],
        0.75,
        130,
        940,
        true,
    ),
    pic(|_| art!("explore/check"), 467., 193., 69., 69.).pop(820),
]);

pub const COMBINE: Scene = Scene::Layers(&[
    pic(|_| art!("explore/pdf-ccw6"), 150., 138., 129.123, 150.643),
    pic(|_| art!("explore/sunset-cw8"), 251., 151., 143.173, 113.611),
    pic(|_| art!("explore/plus"), 195., 123., 53., 53.),
    pic(|_| art!("explore/arrow"), 340., 137., 62., 62.),
    pic(|_| art!("explore/pdf"), 433., 139., 142., 171.895).pop(530),
]);

pub const OPTIMIZE: Scene = Scene::Layers(&[
    pic(|_| art!("explore/pdf"), 186., 118., 132., 159.789),
    pic(|_| art!("explore/pdf"), 416., 118., 102.96, 124.636).move_by(
        [0., 0.],
        1.3,
        210,
        1240,
        false,
    ),
    pic(|_| art!("explore/arrow"), 300., 118., 62., 62.),
    tag("8.2 MB", 186., 217., 105.),
    tag("3.5 MB", 416., 217., 105.),
    pic(|_| art!("explore/size"), 472., 157., 58., 58.).pop(1090),
]);

pub const WORD: Scene = Scene::Layers(&[
    pic(|_| art!("explore/pdf"), 179., 130., 129., 156.).move_by([-36., 0.], 1., 150, 750, false),
    pic(|_| art!("explore/arrow"), 300., 132., 62., 62.).pop(440),
    pic(|_| art!("explore/docx-ccw12"), 424., 132., 161., 182.).pop(860),
    tag("PDF", 179., 228., 96.),
    tag("DOCX", 424., 228., 96.),
]);

pub const SEARCHABLE: Scene = Scene::Layers(&[
    pic(|_| art!("explore/pdf-ccw9"), 196., 138., 185., 212.54),
    pic(|_| art!("explore/scan"), 308., 141., 210., 242.98),
    drawing(documents::search, 1660),
    pic(|_| art!("explore/match"), 308., 141., 210., 242.98).move_by(
        [0., 0.],
        1.,
        1660,
        1980,
        true,
    ),
    drawing(documents::query, 1660),
]);

pub const OCR: Scene = Scene::Layers(&[
    pic(|_| art!("explore/scan-ccw3"), 216., 142., 203.56, 232.209),
    pic(|_| art!("explore/beam"), 214., 175., 196., 33.888).move_by(
        [0., -99.],
        1.,
        50,
        1190,
        false,
    ),
    pic(|_| art!("explore/read"), 389., 136., 208., 88.864).move_by(
        [-26., 0.],
        0.92,
        610,
        1420,
        true,
    ),
    pic(|_| art!("explore/copy"), 454., 173., 62., 62.).pop(1370),
]);

pub const COPYTEXT: Scene = Scene::Layers(&[
    pic(
        |_| art!("explore/notes-ccw11"),
        163.,
        149.,
        142.411,
        168.821,
    ),
    pic(|_| art!("explore/plan-cw4"), 223., 137., 129.625, 160.969),
    pic(|_| art!("explore/arrow"), 300., 137., 62., 62.),
    pic(|_| art!("explore/clipboard"), 399., 144., 163., 194.175),
    pic(|_| art!("explore/copy"), 460., 192., 67., 67.).pop(610),
]);

pub const MARKDOWN: Scene = Scene::Layers(&[
    pic(|_| art!("explore/docx-ccw12"), 145., 141., 136.64, 154.816),
    pic(|_| art!("explore/xlsx-cw12"), 222., 141., 136.64, 154.816),
    pic(|_| art!("explore/pdf"), 184., 155., 113., 136.789),
    pic(|_| art!("explore/arrow"), 305., 137., 62., 62.),
    pic(|_| art!("explore/md"), 416., 140., 162., 196.105).pop(450),
]);

pub const REDACT: Scene = Scene::Layers(&[
    drawing(documents::review, 2020),
    pic(|_| art!("pointer"), 211., 174., 40., 47.69).move_by([206., 68.], 1., 800, 1480, true),
]);

pub const MANUAL: Scene = Scene::Layers(&[
    pic(|_| art!("explore/match"), 196., 142., 166., 192.073),
    pic(|_| art!("explore/arrow"), 300., 137., 62., 62.),
    pic(|_| art!("explore/scan"), 402., 142., 166., 192.073),
    pic(|_| art!("explore/covered"), 402., 142., 166., 192.073).wipe(),
    pic(|_| art!("pointer"), 466., 158., 45., 53.654).move_by([-107., -35.], 1., 170, 1170, false),
]);

pub const VCONVERT: Scene = Scene::Layers(&[
    pic(|_| art!("explore/video"), 182., 119., 183., 136.878),
    pic(|_| art!("explore/video"), 418., 119., 183., 136.878),
    pic(|_| art!("explore/arrow"), 300., 120., 62., 62.),
    tag("MOV", 182., 209., 94.),
    tag("MP4", 418., 209., 94.),
]);

pub const VCOMPRESS: Scene = Scene::Layers(&[
    pic(|_| art!("explore/video"), 186., 118., 197., 147.35),
    pic(|_| art!("explore/video"), 416., 118., 153.66, 114.933).move_by(
        [0., 0.],
        1.3,
        210,
        1240,
        false,
    ),
    pic(|_| art!("explore/arrow"), 300., 118., 62., 62.),
    tag("48 MB", 186., 217., 105.),
    tag("12 MB", 416., 217., 105.),
    pic(|_| art!("explore/size"), 472., 157., 58., 58.).pop(1090),
]);

pub const MUTE: Scene = Scene::Layers(&[
    pic(|_| art!("explore/video-ccw4"), 293., 137., 291.075, 226.329),
    pic(|_| art!("explore/muted"), 393., 186., 99., 99.).pop(630),
]);

pub const GIF: Scene = Scene::Layers(&[
    pic(|_| art!("explore/video-ccw5"), 192., 140., 201.972, 158.333),
    pic(|_| art!("explore/arrow"), 303., 137., 62., 62.),
    pic(|_| art!("explore/bay-cw6"), 417., 129., 173.827, 135.478),
    tag("GIF", 420., 187., 88.),
]);

pub const WATCH: Scene = Scene::Layers(&[
    pic(
        |_| art!("explore/folder-ccw5"),
        274.,
        151.,
        237.579,
        202.039,
    ),
    pic(|_| art!("explore/video-cw9"), 340., 125., 206.764, 167.616).move_by(
        [30., -19.],
        0.87,
        130,
        920,
        false,
    ),
    pic(|_| art!("explore/watch"), 387., 189., 90., 90.).pop(970),
]);

pub const WORKFLOW: Scene = Scene::Layers(&[
    pic(|_| art!("explore/flowline"), 300., 134., 313., 48.357),
    pic(|_| art!("explore/lake-ccw6"), 154., 134., 147.002, 114.571),
    pic(|_| art!("explore/size"), 300., 134., 90., 90.).pop(460),
    pic(|_| art!("explore/lake"), 446., 130., 120., 88.142).pop(980),
    tag("WebP", 447., 174., 79.),
]);

pub const COMPARE: Scene = Scene::Layers(&[
    pic(|_| art!("explore/video"), 296., 142., 284., 212.423),
    pic(|_| art!("explore/compare"), 296., 143., 43., 189.829).move_by(
        [-61., 0.],
        1.,
        175,
        1100,
        false,
    ),
    pic(|_| art!("explore/slide"), 296., 141., 76., 76.).move_by([-61., 0.], 1., 175, 1100, false),
]);

pub const RETRY: Scene = Scene::Layers(&[
    pic(|_| art!("explore/plan-ccw7"), 181., 133., 125.545, 152.795),
    pic(|_| art!("explore/check"), 213., 189., 60., 60.),
    pic(|_| art!("notes"), 300., 133., 109., 140.143),
    pic(|_| art!("explore/check"), 333., 189., 60., 60.),
    pic(|_| art!("explore/pdf-cw7"), 422., 132., 131.14, 152.325),
    pic(|_| art!("explore/retry"), 457., 189., 70., 70.).pop(390),
]);

pub const ARCHIVE: Scene = Scene::Layers(&[
    pic(|_| art!("explore/plan-ccw14"), 202., 133., 156.857, 181.911),
    pic(|_| art!("explore/notes-cw14"), 395., 133., 156.857, 181.911),
    pic(|_| art!("archive"), 300., 142., 190., 195.278).pop(560),
]);

pub const PROTECT: Scene = Scene::Layers(&[
    pic(
        |_| art!("explore/archive-ccw7"),
        287.,
        133.,
        226.128,
        231.178,
    ),
    pic(|_| art!("explore/lock"), 353., 181., 109., 109.).pop(410),
    tag("••••••", 289., 220., 113.),
]);

const BOARD: Actor = pic(|_| art!("explore/clipboard-ccw8"), 218., 134., 142., 169.).move_by(
    [18., 4.],
    0.95,
    0,
    500,
    false,
);
const LOCK: Actor =
    pic(|_| art!("explore/lock"), 390., 134., 128., 128.).move_by([-18., 4.], 0.95, 0, 500, false);
const LOGO: Actor = pic(|_| crate::settings::about::logo(), 300., 132., 184., 184.).move_by(
    [0., 12.],
    0.93,
    0,
    450,
    false,
);
pub const PERMISSIONS: Scene = Scene::Layers(&[BOARD, LOCK]);
pub const ALLOWED: Scene = Scene::Layers(&[BOARD, LOCK, drawing(super::setup::shield, 760)]);
pub const NEUTRAL: Scene = Scene::Layers(&[LOGO]);
pub const READY: Scene = Scene::Layers(&[
    drawing(super::setup::celebrate, 970),
    LOGO,
    pic(|_| art!("explore/check"), 373., 199., 98., 98.).pop(380),
]);
