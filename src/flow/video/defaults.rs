use super::*;

/// A missing output means the encoder follows the input format.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(in crate::flow) struct Encoding {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) output: Option<Output>,
    pub(super) quality: u8,
    pub(super) effort: Effort,
    pub(super) hardware: bool,
}

impl Encoding {
    pub(in crate::flow) fn factory(tool: Tool) -> Self {
        Self {
            output: (tool == Tool::Convert).then(|| Codec::H264.into()),
            quality: 75,
            effort: Effort::Balanced,
            hardware: false,
        }
    }

    pub(super) fn from_step(s: &Step) -> Self {
        Self {
            output: (s.tool == Tool::Convert).then_some(s.output),
            quality: s.quality,
            effort: s.effort,
            hardware: s.hardware,
        }
    }
    pub(super) fn apply(self, s: &mut Step) {
        if let Some(output) = self.output {
            s.output = output;
        }
        s.quality = self.quality;
        s.effort = self.effort;
        s.hardware = self.hardware;
    }
    pub(in crate::flow) fn valid(self, t: Tool) -> bool {
        (1..=100).contains(&self.quality)
            && match (t, self.output) {
                (Tool::Convert, Some(output)) => output.container == output.codec.output(),
                (Tool::Compress, None) => true,
                _ => false,
            }
    }
    pub(super) fn available(self, encoders: &[runtime::Encoder]) -> bool {
        encoders
            .iter()
            .any(|e| self.output.is_none_or(|o| o.codec == e.codec))
    }
    pub(super) fn accelerated(self, encoders: &[runtime::Encoder]) -> bool {
        encoders
            .iter()
            .any(|e| e.hardware.is_some() && self.output.is_none_or(|o| o.codec == e.codec))
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Defaults {
    convert: Encoding,
    compress: Encoding,
}
impl Default for Defaults {
    fn default() -> Self {
        Self {
            convert: Encoding::factory(Tool::Convert),
            compress: Encoding::factory(Tool::Compress),
        }
    }
}
impl Defaults {
    pub(super) fn valid(&self) -> bool {
        self.convert.valid(Tool::Convert) && self.compress.valid(Tool::Compress)
    }
}
impl Library {
    pub(in crate::flow) fn encoding(&self, t: Tool) -> Option<Encoding> {
        match t {
            Tool::Convert => Some(self.defaults.convert),
            Tool::Compress => Some(self.defaults.compress),
            _ => None,
        }
    }
    pub(in crate::flow) fn set_encoding(&mut self, t: Tool, value: Encoding) {
        debug_assert!(value.valid(t));
        match t {
            Tool::Convert => self.defaults.convert = value,
            Tool::Compress => self.defaults.compress = value,
            _ => unreachable!(),
        }
    }
}
