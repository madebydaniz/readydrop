use super::*;
use std::io::Cursor;
mod containers;
pub(super) use containers::preserve;
mod fields;
#[cfg(test)]
pub(super) mod tests;

const UNSAFE: &str = "quick-unsafe-tags";
const MAX_BLOCK: usize = 2 << 20;
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Selection(pub [bool; 8]);
impl Default for Selection {
    fn default() -> Self {
        Self([true, true, true, true, false, false, false, false])
    }
}
impl Selection {
    // Saved Strip operations predating the checklist removed every supported category.
    pub(super) fn legacy_strip() -> Self {
        Self([true; 8])
    }
    pub fn empty(self) -> bool {
        !self.0.contains(&true)
    }
    pub fn removes_tag(self, key: &str) -> bool {
        self.removes(fields::named(key))
    }
    fn removes(self, category: Option<Category>) -> bool {
        category.is_some_and(|c| match c {
            GpsTime => self.0[Location as usize] || self.0[Time as usize],
            _ => self.0[c as usize],
        })
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Category {
    Location,
    Time,
    Device,
    Author,
    Description,
    Keywords,
    Software,
    Rights,
    // Both switches cover GPS timestamps. They have no separate checkbox.
    GpsTime,
}
use Category::*;

pub(super) fn strip(data: &[u8], selection: Selection) -> Result<Vec<u8>> {
    if selection.empty() {
        return Err("quick-select-tags");
    }
    match data {
        [0xff, 0xd8, ..] => containers::jpeg(data, selection),
        [137, 80, 78, 71, 13, 10, 26, 10, ..] => containers::png(data, selection),
        [b'R', b'I', b'F', b'F', ..] => containers::webp(data, selection),
        _ => Err(UNSUPPORTED),
    }
}
fn take<'a>(input: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (a, b) = input.split_at_checked(n).ok_or(UNSAFE)?;
    *input = b;
    Ok(a)
}
fn bytes<const N: usize>(input: &mut &[u8]) -> Result<[u8; N]> {
    take(input, N)?.try_into().map_err(|_| UNSAFE)
}
fn zero<'a>(input: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = input.iter().position(|&b| b == 0).ok_or(UNSAFE)?;
    Ok(&take(input, n + 1)?[..n])
}
