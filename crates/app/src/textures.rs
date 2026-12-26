use super::*;
impl Editor {
    pub(in crate::workbench) fn texture_options(&self, cx: &mut Context<Self>) -> Div {
        use vweapons_core::TextureCompression;
        let mut options = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Compression"));
        for (mode, label) in [
            (TextureCompression::Keep, "Keep original"),
            (TextureCompression::Dxt1, "DXT1 - Smaller, removes alpha"),
            (TextureCompression::Dxt5, "DXT5 - Larger, preserves alpha"),
        ] {
            options = options.child(
                button(
                    ("texture-compression", mode as usize),
                    if self.textures.texture_compression == mode {
                        "check"
                    } else {
                        "mesh"
                    },
                    label,
                )
                .h(px(34.))
                .px_3()
                .rounded_md()
                .border_1()
                .border_color(rgb(theme_color(LINE)))
                .when(self.textures.texture_compression == mode, |row| {
                    row.bg(rgb(theme_color(INPUT)))
                        .border_color(rgb(theme_color(ACCENT)))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.textures.texture_compression = mode;
                    cx.notify();
                })),
            );
        }
        options
            .child(div().pt_2().font_weight(FontWeight::SEMIBOLD).child("Reduce dimensions (%)"))
            .child(div().flex().items_center().px_2().h(px(34.)).bg(rgb(theme_color(INPUT)))
                .child(self.text_input("texture-reduction",Target::Reduction,self.textures.texture_reduction.clone(),"0",cx)).child("%"))
            .child(div().text_size(px(12.)).text_color(rgb(theme_color(MUTED)))
                .child("Enter 0 to keep the dimensions. Other percentages use an available smaller mip."))
    }

    fn resolution_slider(
        id: impl Into<ElementId>,
        role: Option<usize>,
        step: u8,
        max: u8,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let bounds = std::rc::Rc::new(std::cell::Cell::new(Bounds::<Pixels>::default()));
        let measured = bounds.clone();
        div()
            .id(id)
            .w_full()
            .h(px(32.))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    if let Some(index) = role {
                        this.textures.limit_drag = Some((index, bounds.get()));
                        this.slide_limit(event.position.x, cx);
                        cx.stop_propagation();
                    } else if let Some(crate::visual::Visual::Compare(v)) = &mut this.visual {
                        v.drag = Some(bounds.get());
                        this.slide_resize(event.position.x, cx);
                        cx.stop_propagation();
                    }
                }),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, _, window, _| {
                        measured.set(b);
                        let travel = b.size.width - px(16.);
                        if travel <= px(0.) {
                            return;
                        }
                        let origin = b.origin + point(px(8.), b.size.height / 2.);
                        let at = |i: u8| travel * (i as f32 / max.max(1) as f32);
                        for (width, color) in [(travel, LINE), (at(step), ACCENT)] {
                            window.paint_quad(fill(
                                Bounds {
                                    origin: origin - point(px(0.), px(2.)),
                                    size: size(width, px(4.)),
                                },
                                rgb(theme_color(color)),
                            ));
                        }
                        for i in 0..=max {
                            let r = px(if i == step { 8. } else { 3. });
                            window.paint_quad(fill(
                                Bounds {
                                    origin: origin + point(at(i) - r, -r),
                                    size: size(r * 2., r * 2.),
                                },
                                rgb(theme_color(if i <= step { ACCENT } else { MUTED })),
                            ));
                        }
                    },
                )
                .size_full(),
            )
    }

    pub(crate) fn slide_limit(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some((index, bounds)) = self.textures.limit_drag else {
            return;
        };
        let fraction = ((x - bounds.origin.x - px(8.)) / (bounds.size.width - px(16.)).max(px(1.)))
            .clamp(0., 1.);
        let value = 32u16 << (fraction * 8.).round() as u8;
        let limits = &mut self.textures.limits;
        let slot = match index {
            0 => &mut limits.main,
            1 => &mut limits.specular,
            _ => &mut limits.normal,
        };
        if *slot != value {
            *slot = value;
            cx.notify();
        }
    }

    pub(in crate::workbench) fn ytd_confirmation(&self, cx: &mut Context<Self>) -> Div {
        use vweapons_core::TextureLimits;
        let count = self.pack_texture_assets().count();
        let enabled = count > 0 && !self.busy && !self.transferring;
        let limits = self.textures.limits;
        let mut presets = div().flex().gap_2();
        for (index, (label, preset)) in [
            (
                "512",
                TextureLimits {
                    main: 512,
                    specular: 64,
                    normal: 64,
                },
            ),
            ("1K suggested", TextureLimits::default()),
            (
                "2K",
                TextureLimits {
                    main: 2048,
                    specular: 256,
                    normal: 256,
                },
            ),
        ]
        .into_iter()
        .enumerate()
        {
            presets = presets.child(
                bare_control(("pack-preset", index), "")
                    .h(px(32.))
                    .px_2()
                    .gap_1()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(theme_color(if limits == preset {
                        ACCENT
                    } else {
                        LINE
                    })))
                    .when(limits == preset, |row| {
                        row.child(icon("check").text_color(rgb(theme_color(ACCENT))))
                    })
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.textures.limits = preset;
                        cx.notify();
                    })),
            );
        }
        let mut sliders = div().flex().flex_col();
        for (index, (label, value)) in [
            ("Main texture · DXT5", limits.main),
            ("Specular · DXT1", limits.specular),
            ("Normal · DXT1", limits.normal),
        ]
        .into_iter()
        .enumerate()
        {
            sliders = sliders
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(label)
                        .child(format!("{value} × {value}")),
                )
                .child(Self::resolution_slider(
                    ("pack-resolution", index),
                    Some(index),
                    value.ilog2() as u8 - 5,
                    8,
                    cx,
                ));
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Optimise pack"),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(rgb(theme_color(MUTED)))
                    .child(match count {
                        0 => "Add a YTD or YDR file to optimise this pack.".to_owned(),
                        1 => "1 file · Original backed up · No upscaling".to_owned(),
                        _ => format!("{count} files · Originals backed up · No upscaling"),
                    }),
            )
            .child(presets)
            .child(sliders)
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(theme_color(MUTED)))
                    .child("Map types use texture names. Unknown names use the main settings."),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icon("check").text_color(rgb(theme_color(ACCENT))))
                    .child("Missing mipmaps generated automatically"),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(theme_color(MUTED)))
                    .child("DXT1 removes alpha from specular and normal maps."),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .pt_3()
                    .border_t_1()
                    .border_color(rgb(theme_color(LINE)))
                    .child(
                        bare_control("cancel-ytd-batch", "Cancel")
                            .h(px(34.))
                            .px_3()
                            .rounded_md()
                            .border_1()
                            .border_color(rgb(theme_color(LINE)))
                            .hover(|row| row.bg(rgb(theme_color(HOVER))))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.dialogs.menu = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        primary(
                            bare_control("confirm-ytd-batch", "")
                                .gap_2()
                                .child(icon("refresh").text_color(rgb(theme_color(CANVAS))))
                                .child("Optimise all"),
                        )
                        .h(px(34.))
                        .px_3()
                        .rounded_md()
                        .when(enabled, |control| {
                            control.on_click(cx.listener(|this, _, _, cx| {
                                let result = this.optimise_pack();
                                if result.is_ok() {
                                    this.dialogs.menu = None;
                                }
                                this.report(result, cx);
                            }))
                        })
                        .when(!enabled, |control| control.opacity(0.5)),
                    ),
            )
    }

    pub(in crate::workbench) fn resize_panel(
        &self,
        v: &crate::visual::Comparison,
        wide: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        use vweapons_core::TextureCompression::{Dxt1, Dxt5, Keep};
        let info = &v.plan.info;
        let max = info.max_halves();
        let step = v.halves;
        let (w, h) = info.size_at(step);
        let ready = !v.pending && v.error.is_none();
        let slider = Self::resolution_slider("resize-slider", None, step, max, cx);
        let frame = |label: String, data: &std::sync::Arc<RenderImage>, show: bool| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .min_w_0()
                .min_h_0()
                .when(wide, |d| d.flex_1())
                .when(!wide, |d| d.h(px(235.)).flex_shrink_0())
                .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .bg(rgb(theme_color(INPUT)))
                        .rounded_md()
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(show, |d| {
                            d.child(img(data.clone()).size_full().object_fit(ObjectFit::Contain))
                        })
                        .when(!show, |d| {
                            d.child(
                                v.error
                                    .clone()
                                    .unwrap_or_else(|| "Updating preview…".into()),
                            )
                        }),
                )
        };
        let mut actions = div().flex().flex_wrap().gap_2().items_center();
        if info.can_convert {
            for (mode, label) in [(Keep, "Original format"), (Dxt1, "DXT1"), (Dxt5, "DXT5")] {
                actions = actions.child(
                    bare_control(("resize-format", mode as usize), label)
                        .when(mode == v.compression, |d| {
                            d.bg(rgb(theme_color(INPUT)))
                                .text_color(rgb(theme_color(ACCENT)))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(crate::visual::Visual::Compare(v)) = &mut this.visual {
                                v.compression = mode;
                                this.refresh_resize(cx);
                            }
                        })),
                );
            }
        }
        let changed = step > 0
            || match v.compression {
                Keep => false,
                Dxt1 => info.format != "DXT1",
                Dxt5 => info.format != "DXT5",
            };
        let content = div()
            .id("resize-content")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_3()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .gap_3()
                    .when(wide, |d| d.flex_1().min_h(px(180.)))
                    .when(!wide, |d| d.flex_col().flex_shrink_0())
                    .child(frame(
                        format!("Before   {} × {}", info.width, info.height),
                        &v.before,
                        true,
                    ))
                    .child(frame(format!("After   {w} × {h}"), &v.after, ready)),
            )
            .child(
                card()
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .flex_wrap()
                            .items_center()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child("Resolution")
                                    .child(
                                        div()
                                            .px_2()
                                            .py_1()
                                            .rounded_md()
                                            .bg(rgb(theme_color(INPUT)))
                                            .font_family(MONO)
                                            .text_color(rgb(theme_color(ACCENT)))
                                            .child(format!("{w} × {h}")),
                                    ),
                            )
                            .when(ready, |d| {
                                d.child(format!(
                                    "Top level   {} → {}",
                                    display_size(v.bytes.0 as u64),
                                    display_size(v.bytes.1 as u64)
                                ))
                            }),
                    )
                    .when(max > 0, |d| {
                        d.child(slider).child(
                            div()
                                .flex()
                                .justify_between()
                                .text_size(px(12.))
                                .text_color(rgb(theme_color(MUTED)))
                                .child(format!("{} × {}", info.width, info.height))
                                .child(format!("Halvings   {step} / {max}"))
                                .child("1 × 1"),
                        )
                    })
                    .child(actions)
                    .when(v.compression == Dxt1, |d| {
                        d.child("DXT1 can lose transparency.")
                    }),
            );
        div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(heading("OPTIMISE TEXTURE"))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family(MONO)
                            .child(info.name.clone()),
                    ),
            )
            .child(content)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .justify_end()
                    .child(
                        bare_control("cancel-resize", "Cancel").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.visual = None;
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        button("apply-resize", "check", "Apply changes")
                            .when(ready && changed, |d| {
                                d.bg(rgb(theme_color(INPUT))).on_click(cx.listener(
                                    |this, _, _, cx| {
                                        let result = this.apply_resize();
                                        this.report(result, cx);
                                    },
                                ))
                            })
                            .when(!ready || !changed, |d| d.opacity(0.4)),
                    ),
            )
    }
}
