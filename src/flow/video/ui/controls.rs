use super::*;
use Tool::*;
fn preset(id: &'static str, selected: bool) -> form::Button {
    form::button(
        id,
        id,
        if selected {
            form::ButtonStyle::Primary
        } else {
            form::ButtonStyle::Normal
        },
    )
    .radio_choice(selected)
}
impl Codec {
    fn label(self) -> &'static str {
        match self {
            Self::H264 => "video-h264",
            Self::Hevc => "video-hevc",
            Self::Vp9 => "video-vp9",
            Self::Av1 => "video-av1",
        }
    }
}

pub(in crate::flow) fn encoding_controls<V: 'static>(
    value: Encoding,
    rt: Option<&Runtime>,
    pickers: &crate::ui::components::picker::Pickers,
    cx: &Context<V>,
    set: fn(&mut V, Encoding, &mut Context<V>),
) -> Div {
    let encoders = rt.map_or(&[][..], |rt| rt.encoders.as_slice());
    let mut group = section();
    if let Some(output) = value.output {
        let mut formats = row().flex_wrap();
        for e in encoders {
            let codec = e.codec;
            formats = formats.child(preset(codec.label(), output.codec == codec).on_click(
                cx.listener(move |v, _, _, cx| {
                    set(
                        v,
                        Encoding {
                            output: Some(codec.into()),
                            ..value
                        },
                        cx,
                    )
                }),
            ));
        }
        if !value.available(encoders) {
            group = group.child(form::validation(format!(
                "{} · {}",
                tr(output.codec.label()),
                tr("pref-unavailable")
            )));
        }
        if !encoders.is_empty() {
            group = group.child(formats).child(divider())
        }
    } else if encoders.is_empty() {
        group = group.child(form::validation(tr("video-codec")));
    }
    let weak = cx.weak_entity();
    let effort = pickers.select(
        "video-effort",
        value.effort,
        &[
            (Effort::Fast, "flow-fast"),
            (Effort::Balanced, "video-balanced"),
            (Effort::Small, "video-small"),
        ],
        move |effort, cx| {
            let _ = weak.update(cx, |v, cx| set(v, Encoding { effort, ..value }, cx));
        },
    );
    group = group
        .child(field_row("video-quality").child(percent_slider(
            "video-quality",
            value.quality,
            cx.listener(move |v, n: &u8, _, cx| {
                set(
                    v,
                    Encoding {
                        quality: *n,
                        ..value
                    },
                    cx,
                )
            }),
        )))
        .child(divider())
        .child(field_row("video-effort").child(effort));
    if value.accelerated(encoders) {
        group = group.child(divider()).child(toggle_row(
            "video-hardware",
            value.hardware,
            cx,
            move |v, cx| {
                set(
                    v,
                    Encoding {
                        hardware: !value.hardware,
                        ..value
                    },
                    cx,
                )
            },
        ));
    } else if value.hardware {
        group = group
            .child(divider())
            .child(form::validation(format!(
                "{} · {}",
                tr("video-hardware"),
                tr("pref-unavailable")
            )))
            .child(
                secondary("software-only", "video-software").on_click(cx.listener(
                    move |v, _, _, cx| {
                        set(
                            v,
                            Encoding {
                                hardware: false,
                                ..value
                            },
                            cx,
                        )
                    },
                )),
            );
    }
    group
}

impl Panel {
    pub(super) fn choices(&self, rt: &Runtime, t: Tool) -> bool {
        match t {
            Mute | Strip => true,
            Gif => rt.has("palettegen") && rt.has("paletteuse"),
            Watermark => {
                !rt.encoders.is_empty()
                    && ["movie", "overlay", "rotate", "colorchannelmixer"]
                        .iter()
                        .all(|f| rt.has(f))
            }
            Sdr => !rt.encoders.is_empty() && rt.has("lut3d") && rt.has("sidedata"),
            Speed => !rt.encoders.is_empty() && rt.has("atempo"),
            _ => !rt.encoders.is_empty(),
        }
    }
    pub(super) fn val(&self, key: &'static str, k: Field, cx: &Context<Self>) -> Div {
        field_row(key).child(div().w(px(167.)).child(self.input(key, k, cx)))
    }
    fn percent(
        &self,
        key: &'static str,
        value: u8,
        set: fn(&mut Step, u8),
        cx: &Context<Self>,
    ) -> Div {
        field_row(key).child(percent_slider(
            key,
            value,
            cx.listener(move |v, n: &u8, _, cx| {
                v.field = None;
                set(v.change(), *n);
                cx.notify()
            }),
        ))
    }
    fn controls(&self, cx: &Context<Self>) -> Div {
        let s = self.step();
        let mut group = section();
        let rt = self.rt.unwrap();
        match s.tool {
            Convert | Compress => encoding_controls(
                Encoding::from_step(s),
                Some(rt),
                &self.pickers,
                cx,
                Self::set_encoding,
            ),
            Resize | Gif => {
                if s.tool == Resize {
                    group = group
                        .child(field_row("quick-axis").child(self.pickers.field(
                            "quick-axis",
                            s.axis,
                            &[
                                (Axis::Long, "quick-long"),
                                (Axis::Width, "flow-width"),
                                (Axis::Height, "flow-height"),
                                (Axis::Percent, "video-percent"),
                            ],
                            cx,
                            |v, a| {
                                let size = if a == Axis::Percent { 50 } else { 1280 };
                                v.change().axis = a;
                                v.change().size = size;
                                v.fields[0] = size.to_string().into();
                            },
                        )))
                        .child(divider())
                }
                group = group.child(self.val(
                    if s.axis == Axis::Percent {
                        "video-percent"
                    } else {
                        "quick-size"
                    },
                    Field::Size,
                    cx,
                ));
                if s.tool == Gif {
                    return group
                        .child(divider())
                        .child(self.val("video-fps", Field::Fps, cx))
                        .child(divider())
                        .child(toggle_row("video-loop", s.repeat, cx, |v, cx| {
                            v.change().repeat ^= true;
                            cx.notify()
                        }));
                }
                let mut sizes = row().flex_wrap();
                let values = if s.axis == Axis::Percent {
                    [
                        (25, "video-25"),
                        (50, "video-50"),
                        (75, "video-75"),
                        (100, "video-100"),
                    ]
                } else {
                    [
                        (640, "video-640"),
                        (1280, "video-1280"),
                        (1920, "video-1920"),
                        (3840, "video-3840"),
                    ]
                };
                for (n, k) in values {
                    sizes = sizes.child(preset(k, s.size == n).on_click(cx.listener(
                        move |v, _, _, cx| {
                            v.fields[0] = n.to_string().into();
                            v.change().size = n;
                            cx.notify()
                        },
                    )))
                }
                group.child(sizes).child(divider()).child(toggle_row(
                    "video-upscale",
                    s.upscale,
                    cx,
                    |v, cx| {
                        v.change().upscale ^= true;
                        cx.notify()
                    },
                ))
            }
            Speed => group
                .child(self.val("video-tempo", Field::Speed, cx))
                .child(divider())
                .child(field_row("video-frames").child(self.pickers.field(
                    "video-frames",
                    s.constant,
                    &[(false, "video-variable"), (true, "video-constant")],
                    cx,
                    |v, c| v.change().constant = c,
                ))),
            Mute => group.child(hint(tr("video-audio-note"))),
            Sdr => group.child(hint(tr("video-tone-note"))),
            Fit => group
                .child(self.val("video-target", Field::Cap, cx))
                .child(divider())
                .child(toggle_row("video-reduce", s.reduce, cx, |v, cx| {
                    v.change().reduce ^= true;
                    cx.notify()
                })),
            Strip => form::metadata_checklist(s.metadata.0, cx, |v, values, _| {
                v.change().metadata.0 = values
            }),
            Watermark => self.watermark(cx),
            Crop => {
                group = group.child(field_row("video-aspect").child(self.pickers.field(
                    "video-aspect",
                    s.crop.shape,
                    &[
                        (Shape::Wide, "video-wide"),
                        (Shape::Tall, "video-tall"),
                        (Shape::Square, "video-square"),
                        (Shape::Pixels, "video-pixels"),
                    ],
                    cx,
                    |v, shape| v.model.plan.steps[v.model.active].crop.shape = shape,
                )));
                if s.crop.shape == Shape::Pixels {
                    group = group
                        .child(divider())
                        .child(self.val("flow-width", Field::Width, cx))
                        .child(divider())
                        .child(self.val("flow-height", Field::Height, cx))
                }
                group
            }
        }
    }
    fn watermark(&self, cx: &Context<Self>) -> Div {
        let mark = &self.step().mark;
        let mut group = section().child(
            row()
                .child(
                    preset("video-text", mark.logo.is_none()).on_click(cx.listener(
                        |v, _, _, cx| {
                            v.change().mark.logo = None;
                            cx.notify()
                        },
                    )),
                )
                .child(action("video-logo", mark.logo.is_some(), cx, |_, w, cx| {
                    let response = crate::platform::choose_path(w, cx, "video-logo", true);
                    cx.spawn(async move |this, cx| {
                        let choice = response.await;
                        let _ = this.update(cx, |v, cx| {
                            match choice {
                                Ok(Some(p)) => v.change().mark.logo = Some(p),
                                Err(e) => v.note = Some(e),
                                _ => (),
                            }
                            cx.notify()
                        });
                    })
                    .detach();
                })),
        );
        for (n, path) in self.logos.iter().enumerate() {
            let path = path.clone();
            group = group.child(
                row()
                    .child(
                        small(
                            path.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string(),
                        )
                        .truncate(),
                    )
                    .child(secondary(("logo", n), "video-use").on_click(cx.listener(
                        move |v, _, _, cx| {
                            v.change().mark.logo = Some(path.clone());
                            cx.notify()
                        },
                    ))),
            )
        }
        group = if let Some(path) = &mark.logo {
            group.child(small(path.display().to_string()).truncate())
        } else {
            group.child(self.val("video-caption", Field::Text, cx))
        };
        group
            .child(divider())
            .child(field_row("video-position").child(self.pickers.field(
                "video-position",
                mark.anchor,
                &[
                    (Anchor::TopLeft, "video-tl"),
                    (Anchor::TopRight, "video-tr"),
                    (Anchor::Center, "video-center"),
                    (Anchor::BottomLeft, "video-bl"),
                    (Anchor::BottomRight, "video-br"),
                ],
                cx,
                |v, a| v.change().mark.anchor = a,
            )))
    }
    pub(super) fn settings(&self, cx: &Context<Self>) -> Div {
        let s = self.step();
        let tool = s.tool;
        let mut body = form::stack();
        if !matches!(tool, Convert | Compress) && !self.choices(self.rt.unwrap(), tool) {
            return body.child(hint(tr("video-codec")));
        }
        body = body.child(self.controls(cx));
        if tool == Watermark {
            body = body.child(row().child(action("quick-more", self.more, cx, |v, _, cx| {
                v.more ^= true;
                cx.notify()
            })));
            if self.more {
                let m = &s.mark;
                let mut more = section()
                    .child(self.percent("video-size", m.width, |s, n| s.mark.width = n, cx))
                    .child(divider())
                    .child(self.percent("video-opacity", m.opacity, |s, n| s.mark.opacity = n, cx))
                    .child(divider())
                    .child(self.val("video-margin", Field::Margin, cx))
                    .child(divider())
                    .child(self.val("video-angle", Field::Angle, cx));
                if m.logo.is_none() {
                    more = more
                        .child(divider())
                        .child(self.val("video-font-name", Field::Font, cx))
                        .child(divider())
                        .child(self.val("video-font-size", Field::Points, cx))
                        .child(divider())
                        .child(self.val("video-color", Field::Color, cx))
                }
                body = body.child(more)
            }
        }
        let note = match tool {
            Gif => Some("video-gif-note"),
            Strip => Some("video-tags-note"),
            Crop => Some("video-drag"),
            Speed => Some("video-speed-note"),
            Resize => Some("quick-ratio"),
            _ => None,
        };
        if let Some(key) = note {
            body = body.child(hint(tr(key)))
        }
        if matches!(tool, Watermark | Gif | Crop) {
            if self.pending {
                body = body.child(form::loading("flow-working"))
            } else {
                if let Some(f) = self.frames.first()
                    && (self.plan.steps == self.sample || tool == Crop)
                {
                    let mut area = div().flex().justify_center().w_full();
                    if tool == Crop {
                        if let Ok(rect) = s.crop.rect(f.dims) {
                            area = area.child(frame::crop_area(
                                &f.path,
                                f.dims,
                                rect,
                                cx.listener(|v, pos: &(u8, u8), _, cx| {
                                    let crop = &mut v.model.plan.steps[v.model.active].crop;
                                    (crop.x, crop.y) = *pos;
                                    cx.notify()
                                }),
                            ))
                        } else {
                            area = area.child(hint(tr(INVALID)))
                        }
                    } else {
                        area = area.child(frame::picture(&f.path, 348., 172.))
                    }
                    body = body.child(area)
                }
                body = body.child(
                    row().child(action("video-preview", false, cx, |v, _, cx| v.preview(cx))),
                )
            }
        }
        body
    }
}
