use std::ops::Range;

/// Each layer contains sorted, disjoint source ranges.
#[derive(Default)]
pub(crate) struct Highlights {
    pub checked: Vec<Range<usize>>,
    pub unchecked: Vec<Range<usize>>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Shade {
    Unchecked,
    Checked,
    Active,
    Selection,
}

impl Shade {
    pub(super) fn color(self, dark: bool) -> u32 {
        match (self, dark) {
            (Self::Unchecked, false) => 0xffcd532e,
            (Self::Unchecked, true) => 0xe4ab3729,
            (Self::Checked, false) => 0xffcd537c,
            (Self::Checked, true) => 0xe4ab375e,
            (Self::Active, false) => 0xffbe32ac,
            (Self::Active, true) => 0xe4ab3785,
            (Self::Selection, _) => 0x398af35a,
        }
    }
}

pub(super) fn spans(
    row: Range<usize>,
    matches: Option<&Highlights>,
    active: Option<&Range<usize>>,
    selection: Range<usize>,
) -> Vec<(Range<usize>, Option<Shade>)> {
    let checked = matches.map_or(&[][..], |m| m.checked.as_slice());
    let unchecked = matches.map_or(&[][..], |m| m.unchecked.as_slice());
    let layers = [
        (Shade::Selection, std::slice::from_ref(&selection)),
        (Shade::Active, active.map_or(&[][..], std::slice::from_ref)),
        (Shade::Checked, checked),
        (Shade::Unchecked, unchecked),
    ];
    let mut breaks = Vec::new();
    for (_, ranges) in layers {
        let start = ranges.partition_point(|r| r.end <= row.start);
        for r in ranges[start..].iter().take_while(|r| r.start < row.end) {
            if !r.is_empty() {
                breaks.extend([r.start.max(row.start), r.end.min(row.end)]);
            }
        }
    }
    if breaks.is_empty() {
        return Vec::new();
    }
    breaks.extend([row.start, row.end]);
    breaks.sort_unstable();
    breaks.dedup();
    let mut parts: Vec<(Range<usize>, Option<Shade>)> = Vec::new();
    for pair in breaks.windows(2) {
        let [a, b] = [pair[0], pair[1]];
        let color = layers.iter().find_map(|(shade, ranges)| {
            let at = ranges.partition_point(|r| r.end <= a);
            ranges.get(at).filter(|r| r.contains(&a)).map(|_| *shade)
        });
        if let Some((part, previous)) = parts.last_mut()
            && *previous == color
        {
            part.end = b;
        } else {
            parts.push((a..b, color));
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn redaction_text_highlights_clip_overlaps_and_preserve_blue_selection() {
        use Shade::*;
        let ranges = Highlights {
            checked: vec![1..8, 11..21],
            unchecked: vec![6..10, 25..32],
        };
        let collected = spans(3..16, Some(&ranges), Some(&(5..7)), 6..9);
        assert_eq!(
            collected,
            vec![
                (3..5, Some(Checked)),
                (5..6, Some(Active)),
                (6..9, Some(Selection)),
                (9..10, Some(Unchecked)),
                (10..11, None),
                (11..16, Some(Checked))
            ]
        );
        assert_eq!(
            spans(20..22, Some(&ranges), None, 0..0),
            vec![(20..21, Some(Checked)), (21..22, None)]
        );
        assert!(spans(3..16, None, None, 0..0).is_empty());
    }
}
