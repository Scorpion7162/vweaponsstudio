#[path = "inspector.rs"]
mod inspector;
#[path = "settings.rs"]
mod settings;
#[path = "textures.rs"]
mod textures;
use super::*;
use preferences::{Field, Theme};

fn card() -> Div {
    surface()
        .p_4()
        .border_1()
        .border_color(rgb(theme_color(HAIRLINE)))
}

fn side_pane(width: f32) -> Div {
    div()
        .w(px(width))
        .flex_shrink_0()
        .min_h_0()
        .flex()
        .flex_col()
        .bg(rgb(theme_color(SIDEBAR)))
        .border_l_1()
        .border_color(rgb(theme_color(LINE)))
}

fn button(
    id: impl Into<ElementId>,
    glyph: &'static str,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    bare_control(id, "")
        .gap_2()
        .child(icon(glyph).text_color(rgb(theme_color(MUTED))))
        .child(label.into())
        .hover(|button| button.bg(rgb(theme_color(INPUT))))
}

fn badge(label: &'static str, color: u32) -> Div {
    div()
        .px_2()
        .py_1()
        .text_size(px(11.))
        .text_color(rgb(color))
        .child(label)
}

fn number(value: f64) -> String {
    format!("{value:.2}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}

#[derive(Clone, Copy)]
struct Stat {
    tag: &'static str,
    label: &'static str,
    unit: &'static str,
    max: f64,
    step: f64,
    rpm: bool,
}

const STATS: [Stat; 4] = [
    Stat {
        tag: "Damage",
        label: "Damage",
        unit: "per hit",
        max: 200.,
        step: 1.,
        rpm: false,
    },
    Stat {
        tag: "TimeBetweenShots",
        label: "Fire rate",
        unit: "RPM",
        max: 1600.,
        step: 5.,
        rpm: true,
    },
    Stat {
        tag: "WeaponRange",
        label: "Range",
        unit: "m",
        max: 1500.,
        step: 1.,
        rpm: false,
    },
    Stat {
        tag: "AnimReloadRate",
        label: "Reload animation speed",
        unit: "×",
        max: 12.,
        step: 0.05,
        rpm: false,
    },
];

impl Stat {
    fn numeric(self, value: f64) -> String {
        if self.rpm {
            format!("{value:.0}")
        } else {
            number(value)
        }
    }

    fn delta(self, value: f64, reference: f64) -> String {
        let change = self.numeric(value - reference);
        match change.as_str() {
            "0" | "-0" => "0".into(),
            _ if value > reference => format!("+{change}"),
            _ => change,
        }
    }

    fn locate(self, entry: &Node) -> Option<(usize, usize, f64)> {
        let (path, child) = entry
            .children
            .iter()
            .enumerate()
            .find(|(_, child)| child.tag == self.tag)?;
        let (attribute, (_, raw)) = child
            .attributes
            .iter()
            .enumerate()
            .find(|(_, (key, _))| key == "value")?;
        let stored = raw
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())?;
        let value = if self.rpm && stored > 0. {
            60. / stored
        } else {
            stored
        };
        Some((path, attribute, value))
    }

    fn at(self, x: Pixels, bounds: Bounds<Pixels>) -> String {
        let travel = (bounds.size.width - px(16.)).max(px(1.));
        let fraction = f64::from((x - bounds.origin.x - px(8.)) / travel).clamp(0., 1.);
        let value = (fraction * self.max / self.step).round() * self.step;
        number(if self.rpm {
            value.max(self.step)
        } else {
            value
        })
    }
}

pub(crate) struct StatDrag {
    stat: Stat,
    bounds: Bounds<Pixels>,
}

fn ensure_reload_animation_rate(info: &mut Node) -> bool {
    if STATS[3].locate(info).is_some() {
        return false;
    }
    let index = info
        .children
        .iter()
        .position(|child| child.tag == "AnimReloadRate")
        .unwrap_or_else(|| {
            info.children.push(Node::new("AnimReloadRate"));
            info.children.len() - 1
        });
    let rate = &mut info.children[index];
    if let Some((_, value)) = rate.attributes.iter_mut().find(|(key, _)| key == "value") {
        *value = "1".into();
    } else {
        rate.attributes.push(("value".into(), "1".into()));
    }
    true
}

impl Editor {
    pub(super) fn update_stat_drag(&mut self, x: Pixels, cx: &mut Context<Self>) {
        if let (Some(drag), Some(session)) = (&self.stat_drag, &mut self.input) {
            let next = drag.stat.at(x, drag.bounds);
            if session.text() != next {
                session.set_value(next);
                invalidate_drag_preview(&mut self.preview);
                cx.notify();
            }
        }
    }

    pub(super) fn finish_stat_drag(&mut self, x: Option<Pixels>, cx: &mut Context<Self>) {
        if let Some(x) = x {
            self.update_stat_drag(x, cx);
        }
        self.stat_drag = None;
        let result = self.commit_input();
        self.report(result, cx);
    }

    fn add_reload_animation_rate(&mut self) -> Result<()> {
        ensure!(!self.transferring, "Wait for the current resource transfer");
        self.commit_input()?;
        let (_, project) = self.project.as_mut().context("Open a project first")?;
        let index = self.selection.selected;
        let info = &mut project
            .weapons
            .get_mut(index)
            .context("Select a weapon")?
            .info;
        if ensure_reload_animation_rate(info) {
            self.dirty_entries.insert((false, index));
            self.preview = None;
            self.render_cache.clear();
            self.save_pending = true;
        }
        Ok(())
    }

    fn stat_row(
        &self,
        entry: &Node,
        stat: Stat,
        ordinal: usize,
        reference: f64,
        preset_label: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if stat.rpm && entry.field("Group") == "GROUP_THROWN" {
            return div()
                .text_color(rgb(theme_color(MUTED)))
                .child("Throw timing follows the animation.")
                .into_any_element();
        }
        if stat.rpm && entry.field("FireType") == "MELEE" {
            return div()
                .text_color(rgb(theme_color(MUTED)))
                .child("Swing timing follows the melee animation.")
                .into_any_element();
        }
        let Some((path, attribute, stored)) = stat.locate(entry) else {
            return div()
                .flex()
                .gap_2()
                .text_size(px(15.))
                .text_color(rgb(theme_color(MUTED)))
                .child(stat.label)
                .child(if ordinal == 3 {
                    let label = if entry.child("AnimReloadRate").is_some() {
                        "Repair reload animation speed"
                    } else {
                        "Enable reload animation speed"
                    };
                    control("add-reload-rate", label)
                        .on_click(cx.listener(|this, _, _, cx| {
                            let result = this.add_reload_animation_rate();
                            this.report(result, cx);
                        }))
                        .into_any_element()
                } else {
                    div()
                        .child("Unavailable in this metadata")
                        .into_any_element()
                })
                .into_any_element();
        };
        let stat = Stat {
            max: stat.max.max(stored).max(reference),
            ..stat
        };
        let target = Target::Stat(path, attribute, stat.rpm);
        let active = self.input.as_ref().filter(|s| s.target == target);
        let text = active.map_or_else(|| stat.numeric(stored), |s| s.text().to_owned());
        let displayed = active
            .filter(|s| s.changed_field())
            .and_then(|s| s.text().parse::<f64>().ok())
            .filter(|number| number.is_finite())
            .unwrap_or(stored);
        let span = (displayed / stat.max).clamp(0., 1.) as f32;
        let baseline = (reference / stat.max).clamp(0., 1.) as f32;
        let dragging = active.is_some() && self.stat_drag.is_some();
        let measured = std::rc::Rc::new(std::cell::Cell::new(Bounds::<Pixels>::default()));
        let hit = measured.clone();
        let slider = div()
            .id(("stat-track", ordinal))
            .flex_1()
            .h(px(36.))
            .max_w(px(260.))
            .min_w(px(32.))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    let bounds = hit.get();
                    if this.transferring
                        || this.input.is_some()
                        || this.dialogs.menu.is_some()
                        || this.dialogs.entry_menu.is_some()
                        || bounds.size.width <= px(16.)
                    {
                        return;
                    }
                    this.begin_input(
                        Target::Stat(path, attribute, stat.rpm),
                        stat.numeric(stored),
                    );
                    this.stat_drag = Some(StatDrag { stat, bounds });
                    this.update_stat_drag(event.position.x, cx);
                    window.focus(&this.focus, cx);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        measured.set(bounds);
                        #[cfg(all(test, windows))]
                        if ordinal == 0 {
                            crate::windows_ui::SLIDER_BOUNDS.set(Some(bounds));
                        }
                        if bounds.size.width <= px(16.) {
                            return;
                        }
                        let travel = bounds.size.width - px(16.);
                        let center = bounds.origin + point(px(8.), bounds.size.height / 2.);
                        let origin = center - point(px(0.), px(2.));
                        window.paint_quad(fill(
                            Bounds {
                                origin,
                                size: size(travel, px(4.)),
                            },
                            rgb(theme_color(LINE)),
                        ));
                        window.paint_quad(fill(
                            Bounds {
                                origin,
                                size: size(travel * span, px(4.)),
                            },
                            rgb(theme_color(ACCENT)),
                        ));
                        window.paint_quad(fill(
                            Bounds {
                                origin: center + point(travel * baseline, px(-6.)),
                                size: size(px(1.), px(12.)),
                            },
                            rgb(theme_color(MUTED)),
                        ));
                        window.paint_quad(fill(
                            Bounds {
                                origin: center + point(travel * span - px(8.), px(-8.)),
                                size: size(px(16.), px(16.)),
                            },
                            rgb(theme_color(ACCENT)),
                        ));
                    },
                )
                .size_full(),
            );
        let value = if dragging {
            #[cfg(all(test, windows))]
            if ordinal == 0 {
                crate::windows_ui::SLIDER_VALUE.replace(Some(text.clone()));
            }
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(theme_color(ACCENT)))
                .child(text)
                .into_any_element()
        } else {
            self.text_input(
                ("stat-text", ordinal),
                Target::Stat(path, attribute, stat.rpm),
                text,
                "",
                cx,
            )
            .into_any_element()
        };
        let delta = format!("{} vs {preset_label}", stat.delta(displayed, reference));
        div()
            .w_full()
            .max_w(px(550.))
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(stat.label),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(slider)
                    .child(
                        value_field(4000 + ordinal, value, 132., Some(stat.unit))
                            .border_color(rgb(theme_color(if dragging { ACCENT } else { LINE })))
                            .font_family(MONO)
                            .text_size(px(15.))
                            .overflow_hidden(),
                    )
                    .child(
                        if let Some(raw) = self.preset_change(entry, &[path], Some(attribute)) {
                            let reset = stat.numeric(reference);
                            let tip = format!("{delta} · Reset to {reset} {}", stat.unit);
                            bare_control(("reset-stat", ordinal), "• Reset")
                                .w(px(104.))
                                .text_size(px(12.))
                                .text_color(rgb(theme_color(ACCENT)))
                                .tooltip(move |_, cx| {
                                    cx.new(|_| FullValueTooltip(tip.clone())).into()
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let result = this.apply_field(&[path], Some(attribute), &raw);
                                    this.report(result, cx);
                                }))
                                .into_any_element()
                        } else {
                            div()
                                .w(px(104.))
                                .truncate()
                                .px_1()
                                .text_size(px(12.))
                                .text_color(rgb(theme_color(MUTED)))
                                .child(delta)
                                .into_any_element()
                        },
                    ),
            )
            .into_any_element()
    }

    pub(super) fn builder_workspace(&self, columns: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let content = div()
            .id("builder-scroll")
            .track_scroll(&self.navigation.scroll[0])
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .p_4()
            .flex()
            .flex_col();
        if let Some(draft) = &self.weapon_draft {
            return content.child(self.draft_form(draft, cx));
        }
        let Some(entry) = self.entry() else {
            return content.child(
                card()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().text_size(px(22.)).child("Build your first weapon"))
                    .child(
                        div()
                            .text_color(rgb(theme_color(MUTED)))
                            .child("Choose Add Weapon in the sidebar to start from a preset."),
                    ),
            );
        };
        let weapon = self
            .project
            .as_ref()
            .filter(|_| !self.selection.components)
            .and_then(|(_, project)| project.weapons.get(self.selection.selected));
        let preset = weapon_archetype(weapon.and_then(|w| w.template), entry);
        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .pb_3()
            .child(
                icon(if self.selection.components {
                    "mesh"
                } else {
                    archetype_icon(preset)
                })
                .size(px(24.)),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .truncate()
                            .font_family(MONO)
                            .text_size(px(22.))
                            .child(entry.field("Name").to_owned()),
                    )
                    .child(
                        div()
                            .text_color(rgb(theme_color(MUTED)))
                            .child(entry.field("Model").to_owned()),
                    ),
            );
        let specific_base = weapon.and_then(|w| w.base_weapon);
        let mut base = specific_base.map_or_else(|| preset.stats(), BaseWeapon::stats);
        if specific_base.is_none() {
            base[3] = 1.;
        }
        let preset_label = specific_base.map_or_else(|| preset.label(), BaseWeapon::label);
        let heading_card =
            |title: &'static str, glyph, section: Section, cx: &mut Context<Self>| {
                let open = self.open_sections.contains(&section);
                let panel = card().min_w_0().p_3().flex().flex_col().gap_2();
                panel.child(
                    bare_control(title, "")
                        .w_full()
                        .h(px(42.))
                        .text_size(px(15.))
                        .gap_2()
                        .child(icon(glyph))
                        .child(
                            div()
                                .flex_1()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .child(icon(if open {
                            "chevron-down"
                        } else {
                            "chevron-right"
                        }))
                        .hover(|style| style.bg(rgb(theme_color(INPUT))))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.open_sections.remove(&section) {
                                this.open_sections.insert(section);
                            }
                            cx.notify();
                        })),
                )
            };
        let visible = |section| self.open_sections.contains(&section);
        let fields = |section, cx: &mut Context<Self>| self.section_form(entry, section, cx);
        let identity = heading_card("Identity", "weapon", Section::General, cx)
            .when(visible(Section::General), |card| {
                card.child(fields(Section::General, cx))
            });
        if self.selection.components {
            return content.child(div().w_full().child(header).child(identity));
        }
        let ballistics = heading_card("Ballistics", "chart", Section::Ballistics, cx).when(
            visible(Section::Ballistics),
            |card| {
                card.when(matches!(specific_base, Some(BaseWeapon::Bat | BaseWeapon::Crowbar)), |card| {
                    card.child(div().text_size(px(13.)).text_color(rgb(theme_color(MUTED)))
                        .child("Melee damage follows the game's combat rules. Use the multiplayer damage multipliers below to tune it."))
                }).children(STATS[..3].iter().copied().enumerate().map(|(index, stat)| {
                    self.stat_row(entry, stat, index, base[index], preset_label, cx)
                }))
                .child(fields(Section::Ballistics, cx))
            },
        );
        let ammunition = heading_card("Ammo & Reload", "build", Section::Ammo, cx).when(
            visible(Section::Ammo),
            |card| {
                card.child(self.stat_row(entry, STATS[3], 3, base[3], preset_label, cx))
                    .child(fields(Section::Ammo, cx))
            },
        );
        let recoil = heading_card("Recoil & Spread", "rifle", Section::Recoil, cx)
            .when(visible(Section::Recoil), |card| {
                card.child(fields(Section::Recoil, cx))
            });
        let aim = heading_card("First-Person Aim", "sniper", Section::Aim, cx)
            .when(visible(Section::Aim), |card| {
                card.child(fields(Section::Aim, cx))
            });
        let effects = heading_card("Audio & VFX", "settings", Section::Effects, cx)
            .when(visible(Section::Effects), |card| {
                card.when(entry.field("FireType") == "MELEE", |card| {
                    card.child(div().text_size(px(13.)).text_color(rgb(theme_color(MUTED)))
                        .child("Stock bats and crowbars leave Sound set empty. Effect Group controls melee impact effects."))
                }).child(fields(Section::Effects, cx))
            });
        let left = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(ballistics)
            .child(ammunition)
            .child(identity);
        let right = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(recoil)
            .child(effects)
            .child(aim);
        content.child(
            div().w_full().child(header).child(
                div()
                    .flex()
                    .gap_3()
                    .when(!columns || !self.advanced, |grid| grid.flex_col())
                    .child(left)
                    .child(right),
            ),
        )
    }

    fn draft_form(&self, draft: &WeaponDraft, cx: &mut Context<Self>) -> Div {
        let mut presets = div().flex().flex_wrap().gap_2();
        for (index, preset) in Archetype::ALL.into_iter().enumerate() {
            presets = presets.child(
                bare_control(("preset", index), "")
                    .w(px(120.))
                    .h(px(90.))
                    .px_1()
                    .flex_col()
                    .justify_center()
                    .gap_2()
                    .child(icon(archetype_icon(preset)).size(px(30.)))
                    .child(preset.label())
                    .hover(|tile| tile.bg(rgb(theme_color(INPUT))))
                    .bg(rgb(theme_color(if draft.archetype == preset {
                        INPUT
                    } else {
                        SIDEBAR
                    })))
                    .border_1()
                    .border_color(rgb(theme_color(if draft.archetype == preset {
                        FOCUS
                    } else {
                        LINE
                    })))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(draft) = &mut this.weapon_draft
                            && draft.archetype != preset
                        {
                            draft.archetype = preset;
                            draft.base = BaseWeapon::for_class(preset)[0];
                        }
                        cx.notify();
                    })),
            );
        }
        let mut selected_files = div().flex().flex_col().gap_1();
        for (index, file) in draft.files.iter().enumerate() {
            let name = file
                .file_name()
                .unwrap_or(file.as_os_str())
                .to_string_lossy()
                .into_owned();
            let file = file.clone();
            selected_files = selected_files.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icon("file"))
                    .child(div().flex_1().truncate().child(name))
                    .child(
                        control(("remove-draft-asset", index), "×").on_click(cx.listener(
                            move |this, _, _, cx| {
                                if let Some(draft) = &mut this.weapon_draft
                                    && draft.files.get(index) == Some(&file)
                                {
                                    draft.files.remove(index);
                                }
                                cx.notify();
                            },
                        )),
                    ),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_size(px(26.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Add weapon"),
            )
            .child(
                card()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(heading("WEAPON CLASS"))
                    .child(presets)
                    .child(heading("CHOOSE THE BASE WEAPON"))
                    .child(div().text_color(rgb(theme_color(MUTED))).child("The base sets starting values for damage, reach, ammo, and timing."))
                    .child(div().flex().flex_wrap().gap_2().children(
                        BaseWeapon::for_class(draft.archetype).iter().copied().enumerate().map(|(index, base)| {
                            let selected = draft.base == base;
                            button(("base-weapon", index), if selected { "check" } else { archetype_icon(draft.archetype) }, base.label())
                                .border_1().border_color(rgb(theme_color(if selected { ACCENT } else { LINE })))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(draft) = &mut this.weapon_draft {
                                        draft.base = base;
                                    }
                                    cx.notify();
                                }))
                        })
                    ))
                    .when(matches!(draft.base, BaseWeapon::Bat | BaseWeapon::Crowbar), |card| card.child(
                        div().text_color(rgb(theme_color(MUTED))).child("The game sets the melee hit through its combat rules. The base Damage field starts at 0. Use the multiplayer damage multipliers in Ballistics to tune damage.")
                    ))
                    .when(draft.base == BaseWeapon::Ball, |card| card.child(
                        div().text_color(rgb(theme_color(MUTED))).child("Ball uses throwable ammo and animation. Use your own ball model below.")
                    )),
            )
            .child(
                card()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(heading("WEAPON ID"))
                    .child(
                        div().flex().items_center().px_2().h(px(36.)).gap_2().child(icon("edit")).bg(rgb(theme_color(INPUT))).font_family(MONO)
                            .child(self.text_input("draft-id",Target::Draft,draft.id.clone(),"Enter an ID",cx)),
                    ),
            )
            .child(
                card()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(heading("MODEL AND TEXTURES"))
                    .child(
                        div()
                            .text_color(rgb(theme_color(MUTED)))
                            .child("Drop a main .ydr model and any .ytd textures here."),
                    )
                    .child(selected_files)
                    .child(
                        button("draft-files", "folder", "Browse files…").on_click(cx.listener(
                            |this, _, _, cx| {
                                let result = this.pick(|| rfd::FileDialog::new()
                                    .add_filter("Streaming assets", &["ydr", "ytd"])
                                    .pick_files()
                                    , Editor::add_draft_files);
                                this.report(result, cx);
                            },
                        )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        primary(
                            bare_control("commit-draft", "")
                                .gap_2()
                                .child(icon("add"))
                                .child("Create weapon"),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let result = if this.busy {
                                Err(anyhow::anyhow!("Wait for the current project operation"))
                            } else {
                                this.finish_weapon_draft()
                            };
                            this.report(result, cx);
                        })),
                    )
                    .child(
                        button("cancel-draft", "back", "Cancel").on_click(cx.listener(
                            |this, _, _, cx| {
                                if !this.transferring {
                                    this.weapon_draft = None;
                                }
                                cx.notify();
                            },
                        )),
                    ),
            )
    }
}

impl Editor {
    pub(super) fn model_panel(&self, v: &crate::visual::Viewer, cx: &mut Context<Self>) -> Div {
        let o = &v.options;
        let info = &v.report;
        let expanded = v.expanded;
        let bounds = std::rc::Rc::new(std::cell::Cell::new(Bounds::<Pixels>::default()));
        let measured = bounds.clone();
        let mut canvas = div()
            .id("model-canvas")
            .relative()
            .overflow_hidden()
            .bg(rgb(0x191d23))
            .when(expanded, |d| d.flex_1().min_w_0().h_full())
            .when(!expanded, |d| d.w_full().h(px(294.)).flex_shrink_0())
            .flex()
            .when_some(self.tools.pinned.clone(), |d, pin| {
                d.child(
                    img(pin)
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .object_fit(ObjectFit::Contain),
                )
            })
            .child(
                div()
                    .flex_1()
                    .relative()
                    .min_w_0()
                    .h_full()
                    .child(
                        img(v.frame.clone())
                            .size_full()
                            .object_fit(ObjectFit::Contain),
                    )
                    .child(
                        gpui::canvas(|_, _, _| (), move |b, _, _, _| measured.set(b))
                            .absolute()
                            .inset_0(),
                    ),
            )
            .on_scroll_wheel(cx.listener(|this, event: &ScrollWheelEvent, _, cx| {
                cx.stop_propagation();
                if let Some(v) = this.viewer() {
                    let delta = f32::from(event.delta.pixel_delta(px(16.)).y);
                    v.options.zoom = (v.options.zoom * (delta * 0.0025).exp()).clamp(0.3, 4.);
                    this.redraw(cx);
                }
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let Some(v) = this.viewer() else { return };
                let Some((button, last)) = v.drag else { return };
                if event.pressed_button != Some(button) {
                    v.drag = None;
                    cx.notify();
                    return;
                }
                let dx = f32::from(event.position.x - last.x);
                let dy = f32::from(event.position.y - last.y);
                v.drag = Some((button, event.position));
                if button == MouseButton::Left {
                    v.options.yaw = (v.options.yaw + dx * 0.009) % std::f32::consts::TAU;
                    v.options.pitch = (v.options.pitch + dy * 0.009).clamp(-1.54, 1.54);
                } else {
                    let scale = if v.expanded { 0.0025 } else { 0.0068 };
                    let [x, y] = v.options.pan;
                    v.options.pan = [
                        (x + dx * scale).clamp(-3., 3.),
                        (y - dy * scale).clamp(-3., 3.),
                    ];
                }
                this.redraw(cx);
            }));
        canvas = canvas.on_mouse_down(
            MouseButton::Middle,
            cx.listener(move |e, event: &MouseDownEvent, _, cx| {
                if let Some(v) = e.viewer() {
                    let b = bounds.get();
                    let [w, h] = v.report.size.map(|n| n as f32);
                    let scale = (f32::from(b.size.width) / w).min(f32::from(b.size.height) / h);
                    let pos = event.position - b.center();
                    let point = [
                        2. * f32::from(pos.x) / (w * scale),
                        -2. * f32::from(pos.y) / (h * scale),
                    ];
                    if point.iter().all(|n| n.abs() <= 1.) && !v.report.device.starts_with("CPU") {
                        v.options.pick = Some(point);
                        e.redraw(cx);
                    }
                }
            }),
        );
        for button in [MouseButton::Left, MouseButton::Right] {
            let release =
                move |this: &mut Self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>| {
                    if let Some(v) = this.viewer()
                        && v.drag.is_some_and(|(b, _)| b == button)
                    {
                        v.drag = None;
                        cx.notify();
                    }
                };
            canvas = canvas
                .on_mouse_up(button, cx.listener(release))
                .on_mouse_up_out(button, cx.listener(release))
                .on_mouse_down(
                    button,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        if let Some(v) = this.viewer() {
                            v.drag = Some((button, event.position));
                        }
                    }),
                );
        }
        let mut canvas = Some(canvas);
        use crate::visual::Panel::*;
        let muted = rgb(theme_color(MUTED));
        let line = rgb(theme_color(LINE));
        let filename = v
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let header = div()
            .flex()
            .items_center()
            .gap_1()
            .px_3()
            .py_2()
            .flex_shrink_0()
            .child(icon("mesh"))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(filename),
            )
            .child(
                control("expand-model", if expanded { "Dock" } else { "Expand" }).on_click(
                    cx.listener(|this, _, _, cx| {
                        if let Some(v) = this.viewer() {
                            v.expanded = !v.expanded;
                            cx.notify();
                        }
                    }),
                ),
            )
            .child(
                control("close-model", "")
                    .child(icon("close"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.visual = None;
                        cx.notify();
                    })),
            );
        let mut tools = div()
            .id("model-tools")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .px_3()
            .pb_3()
            .text_size(px(12.));
        if !expanded {
            tools = tools.child(canvas.take().unwrap().rounded_md());
        }
        tools = tools
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .py_2()
                    .flex_shrink_0()
                    .child(
                        button("fit-view", "refresh", "Reset view").on_click(cx.listener(
                            |this, _, _, cx| {
                                if let Some(v) = this.viewer() {
                                    v.options.yaw = 0.;
                                    v.options.pitch = 0.2;
                                    v.options.zoom = 1.;
                                    v.options.pan = [0.; 2];
                                    this.redraw(cx);
                                }
                            },
                        )),
                    )
                    .child(
                        button("save-model", "save", "Save PNG").on_click(cx.listener(
                            |this, _, _, cx| {
                                let r = this.screenshot();
                                this.report(r, cx);
                            },
                        )),
                    ),
            )
            .child(div().text_color(muted).text_size(px(11.)).pb_3().child(
                "Drag to orbit · Right drag to pan · Scroll to zoom · Middle click to inspect mesh",
            ));
        tools = tools.child(
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .child(control("camera-store", "Save camera").on_click(cx.listener(
                    |e, _, _, cx| {
                        if let Some(v) = e.viewer() {
                            let o = &v.options;
                            let camera = [o.yaw, o.pitch, o.zoom, o.pan[0], o.pan[1]];
                            let mut p = e.preferences.clone();
                            p.camera = Some(camera);
                            let r = e.apply_preferences(p);
                            e.report(r, cx);
                        }
                    },
                )))
                .when_some(self.preferences.camera, |d, [yaw, pitch, zoom, x, y]| {
                    d.child(
                        control("camera-restore", "Recall camera").on_click(cx.listener(
                            move |e, _, _, cx| {
                                if let Some(v) = e.viewer() {
                                    let o = &mut v.options;
                                    o.yaw = yaw;
                                    o.pitch = pitch;
                                    o.zoom = zoom;
                                    o.pan = [x, y];
                                    e.redraw(cx);
                                }
                            },
                        )),
                    )
                })
                .child(
                    control(
                        "pin-frame",
                        if self.tools.pinned.is_some() {
                            "Clear comparison"
                        } else {
                            "Pin comparison"
                        },
                    )
                    .on_click(cx.listener(|e, _, _, cx| {
                        if e.tools.pinned.take().is_none() {
                            e.tools.pinned = e.viewer().map(|v| v.frame.clone());
                        }
                        cx.notify();
                    })),
                ),
        );
        let cpu = info.device.starts_with("CPU");
        let toggle = |on| if on { "On" } else { "Off" }.to_string();
        for (panel, title, glyph, summary) in [
            (
                Appearance,
                "Appearance",
                "appearance",
                if cpu {
                    "Basic".into()
                } else {
                    ["Studio", "Daylight", "Dark"][o.preset].to_string()
                },
            ),
            (
                Meshes,
                "Meshes & materials",
                "mesh",
                if info.missing.is_empty() {
                    if info.parts.len() == 1 {
                        "1 mesh".into()
                    } else {
                        format!("{} meshes", info.parts.len())
                    }
                } else {
                    format!("{} missing", info.missing.len())
                },
            ),
            (
                Animation,
                "Animation",
                "refresh",
                if v.playing {
                    "Playing".into()
                } else {
                    format!("{} bones", info.bone_tags.len())
                },
            ),
            (
                Performance,
                "Performance",
                "chart",
                if cpu { "CPU".into() } else { "GPU".into() },
            ),
        ] {
            if panel == Animation && (!cfg!(windows) || cpu || info.bone_tags.is_empty()) {
                continue;
            }
            let open = v.panel == Some(panel);
            tools = tools.child(
                div()
                    .border_t_1()
                    .border_color(line)
                    .flex_shrink_0()
                    .py_1()
                    .child(
                        control(("model-panel", panel as usize), "")
                            .w_full()
                            .h(px(34.))
                            .gap_2()
                            .child(icon(glyph))
                            .child(div().flex_1().font_weight(FontWeight::MEDIUM).child(title))
                            .child(div().text_color(muted).text_size(px(11.)).child(summary))
                            .child(icon(if open {
                                "chevron-down"
                            } else {
                                "chevron-right"
                            }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(v) = this.viewer() {
                                    v.panel = (!open).then_some(panel);
                                    cx.notify();
                                }
                            })),
                    ),
            );
            if !open {
                continue;
            }
            let labels = ["High", "Medium", "Low", "Very low"];
            let rows = match panel {
                Appearance if !cpu => vec![
                    (
                        2,
                        "Lighting",
                        ["Studio", "Daylight", "Dark"][o.preset].to_string(),
                    ),
                    (
                        3,
                        "Background",
                        ["Slate", "Grey", "White", "Black", "Transparent"][o.background]
                            .to_string(),
                    ),
                    (
                        4,
                        "Channel",
                        [
                            "Lit",
                            "RGB",
                            "Alpha",
                            "Normal map",
                            "Specular map",
                            "Surface normals",
                            "UV checker",
                            "Direct light",
                            "Indirect light",
                        ][o.channel as usize]
                            .to_string(),
                    ),
                    (
                        11,
                        "Light direction",
                        format!("{}°", u16::from(o.azimuth) * 45),
                    ),
                    (12, "Light intensity", format!("{}%", o.intensity)),
                    (6, "Wireframe", toggle(o.wire)),
                    (7, "Shadows", toggle(o.shadows)),
                ],
                Meshes => vec![
                    (
                        1,
                        "Detail level",
                        format!(
                            "{}{}",
                            if o.lod.is_none() { "Auto · " } else { "" },
                            labels[info.lod]
                        ),
                    ),
                    (9, "Highlight missing", toggle(o.highlight)),
                ],
                Performance => vec![
                    (10, "Use CPU", toggle(o.cpu)),
                    (8, "Anti-aliasing", toggle(o.aa)),
                    (5, "Memory budget", format!("{} MiB", o.mb)),
                ],
                _ => vec![],
            };
            for (id, label, value) in rows {
                if cpu && matches!(id, 8 | 9) {
                    continue;
                }
                tools = tools.child(
                    control(("view-option", id as usize), "")
                        .w_full()
                        .h(px(32.))
                        .gap_2()
                        .child(div().flex_1().text_color(muted).child(label))
                        .child(
                            div()
                                .rounded_md()
                                .bg(rgb(theme_color(INPUT)))
                                .px_2()
                                .py_1()
                                .child(value),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let Some(v) = this.viewer() else { return };
                            let o = &mut v.options;
                            match id {
                                1 => {
                                    o.lod = match o.lod {
                                        None => v.report.available.first().copied(),
                                        Some(i) => {
                                            v.report.available.iter().copied().find(|&j| j > i)
                                        }
                                    };
                                    o.hidden.clear();
                                    v.detail = None;
                                }
                                2 => o.preset = (o.preset + 1) % 3,
                                3 => o.background = (o.background + 1) % 5,
                                4 => o.channel = (o.channel + 1) % 9,
                                5 => o.mb = if o.mb == 1024 { 128 } else { o.mb * 2 },
                                6 => o.wire = !o.wire,
                                7 => o.shadows = !o.shadows,
                                8 => o.aa = !o.aa,
                                9 => o.highlight = !o.highlight,
                                11 => o.azimuth = (o.azimuth + 1) % 8,
                                12 => {
                                    o.intensity = if o.intensity >= 200 {
                                        0
                                    } else {
                                        o.intensity + 25
                                    }
                                }
                                _ => {
                                    o.cpu = !o.cpu;
                                    v.playing = false;
                                }
                            }
                            this.redraw(cx);
                            cx.notify();
                        })),
                );
            }
            match panel {
                Appearance if !cpu => {
                    tools = tools
                        .child(Self::action(
                            "Load HDR panorama…",
                            Self::load_environment,
                            cx,
                        ))
                        .when(o.environment.is_some(), |d| {
                            d.child(control("clear-hdr", "Clear HDR lighting").on_click(
                                cx.listener(|e, _, _, cx| {
                                    if let Some(v) = e.viewer() {
                                        v.options.environment = None;
                                        e.redraw(cx);
                                    }
                                }),
                            ))
                        });
                }
                Appearance => tools = tools.child("GPU effects are unavailable in CPU mode."),
                Performance => {
                    tools = tools.child(
                        div()
                            .px_2()
                            .py_2()
                            .text_color(muted)
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(info.device.clone())
                            .child(format!(
                                "{} × {} · {}× AA · {:.1} MiB estimated",
                                info.size[0],
                                info.size[1],
                                info.samples,
                                info.memory as f32 / 1048576.
                            ))
                            .child(format!(
                                "{} vertices · {} triangles",
                                info.vertices, info.triangles
                            )),
                    )
                }
                Animation => {
                    #[cfg(windows)]
                    if !info.bone_tags.is_empty() && !cpu {
                        tools = tools.child(
                            control(
                                "load-clip",
                                format!("Open YCD · {} bones", info.bone_tags.len()),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                let result = this.load_clip();
                                this.report(result, cx);
                            })),
                        );
                    }
                    if !v.clips.is_empty() {
                        tools = tools.child(
                            div()
                                .flex()
                                .gap_1()
                                .child(
                                    control("play-clip", if v.playing { "Pause" } else { "Play" })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            if let Some(v) = this.viewer() {
                                                if v.playing {
                                                    v.paused = v.start.elapsed();
                                                } else {
                                                    v.start = std::time::Instant::now() - v.paused;
                                                }
                                                v.playing = !v.playing;
                                                cx.notify();
                                            }
                                        })),
                                )
                                .child(
                                    control(
                                        "next-clip",
                                        format!("Clip {}/{}", v.clip + 1, v.clips.len()),
                                    )
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            if let Some(v) = this.viewer() {
                                                v.clip = (v.clip + 1) % v.clips.len();
                                                v.start = std::time::Instant::now();
                                                v.playing = true;
                                                cx.notify();
                                            }
                                        },
                                    )),
                                )
                                .child(control("stop-clip", "Reset").on_click(cx.listener(
                                    |this, _, _, cx| {
                                        if let Some(v) = this.viewer() {
                                            v.paused = Default::default();
                                            v.playing = false;
                                            v.options.pose.clear();
                                            v.start = std::time::Instant::now();
                                            this.redraw(cx);
                                            cx.notify();
                                        }
                                    },
                                ))),
                        );
                    }
                }
                Meshes => {
                    #[cfg(windows)]
                    if !info.missing.is_empty() {
                        tools = tools.child(
                            control("import-legacy", "Import GTA textures via CodeWalker")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let result = this.import_library();
                                    this.report(result, cx);
                                })),
                        );
                    }
                    if !info.missing.is_empty() {
                        tools =
                            tools.child(format!("Unresolved maps · {}", info.missing.join(", ")));
                    }
                    for (id, part) in info.parts.iter().enumerate() {
                        let detail = v.detail == Some(id);
                        tools = tools.child(
                            div()
                                .flex()
                                .items_center()
                                .flex_shrink_0()
                                .child(
                                    control(("mesh-details", id), "")
                                        .flex_1()
                                        .gap_2()
                                        .child(icon(if detail {
                                            "chevron-down"
                                        } else {
                                            "chevron-right"
                                        }))
                                        .child(format!("Mesh {}", id + 1))
                                        .child(
                                            div()
                                                .text_color(muted)
                                                .child(format!("{} tris", part.count)),
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(v) = this.viewer() {
                                                v.detail = (!detail).then_some(id);
                                                cx.notify();
                                            }
                                        })),
                                )
                                .child(
                                    control(
                                        ("mesh", id),
                                        if o.hidden.contains(&id) {
                                            "Show"
                                        } else {
                                            "Hide"
                                        },
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            let Some(v) = this.viewer() else { return };
                                            let hidden = &mut v.options.hidden;
                                            if hidden.contains(&id) {
                                                hidden.retain(|&i| i != id)
                                            } else {
                                                hidden.push(id)
                                            }
                                            this.redraw(cx);
                                            cx.notify();
                                        },
                                    )),
                                ),
                        );
                        if detail {
                            let mat = &info.materials[part.material];
                            tools = tools.child(div().text_color(muted).child(format!(
                                "Shader {:08X} · bucket {}",
                                mat.shader, mat.bucket
                            )));
                            for (label, name) in ["RGB", "Normal", "Specular"].iter().zip(&mat.maps)
                            {
                                if !name.is_empty() {
                                    tools = tools.child(format!("{label} · {name}"));
                                }
                            }
                        }
                    }
                }
            }
            tools = tools.child(div().h(px(10.)).flex_shrink_0());
        }
        let pane = side_pane(if expanded { 320. } else { self.panes.width[1] })
            .child(header)
            .child(tools);
        let mut layout = div().flex().min_h_0();
        if expanded {
            layout = layout.flex_1().child(canvas.take().unwrap());
        }
        layout.child(pane)
    }
}

#[cfg(test)]
mod tests {
    use super::{BaseWeapon, Bounds, Node, STATS, ensure_reload_animation_rate, point, px, size};

    #[test]
    fn reload_rate_repair_preserves_existing_attributes_and_valid_values() {
        for inner in [
            "",
            "<AnimReloadRate/>",
            r#"<AnimReloadRate value="invalid"/>"#,
            r#"<AnimReloadRate value="NaN"/>"#,
            r#"<AnimReloadRate value="inf"/>"#,
        ] {
            let mut info = Node::parse(&format!("<Item>{inner}</Item>")).unwrap();
            assert!(ensure_reload_animation_rate(&mut info));
            assert_eq!(STATS[3].locate(&info), Some((0, 0, 1.)));
            assert_eq!(info.children.len(), 1);
            assert!(!ensure_reload_animation_rate(&mut info));
        }
        let mut info = Node::parse(r#"<Item><AnimReloadRate other="keep"/></Item>"#).unwrap();
        assert!(ensure_reload_animation_rate(&mut info));
        assert_eq!(info.children[0].attr("other"), Some("keep"));
        assert_eq!(STATS[3].locate(&info), Some((0, 1, 1.)));
        info.children[0].attributes[1].1 = "1.250000".into();
        assert!(!ensure_reload_animation_rate(&mut info));
        assert_eq!(info.children[0].attr("value"), Some("1.250000"));
    }

    #[test]
    fn preset_delta_only_signs_visible_changes() {
        let rpm = STATS[1];
        let reference = BaseWeapon::LegacyAutoshotgun.stats()[1];
        assert_eq!(rpm.numeric(reference), "163");
        assert_eq!(rpm.delta(163., reference), "0");
        assert_eq!(rpm.delta(reference, reference), "0");
        assert_eq!(rpm.delta(165., reference), "+2");
        assert_eq!(rpm.delta(162., reference), "-1");
        assert_eq!(STATS[3].delta(1.001, 1.), "0");
        assert_eq!(STATS[3].delta(0.999, 1.), "0");
        assert_eq!(STATS[3].delta(1.05, 1.), "+0.05");
    }

    #[test]
    fn slider_coordinates_and_stored_units_match_the_controls() {
        let bounds = Bounds {
            origin: point(px(10.), px(0.)),
            size: size(px(260.), px(24.)),
        };
        let damage = STATS[0];
        assert_eq!(damage.at(px(18.), bounds), "0");
        assert_eq!(damage.at(px(140.), bounds), "100");
        assert_eq!(STATS[1].at(px(18.), bounds), "5");
        assert_eq!(STATS[1].at(px(140.), bounds), "800");
        assert_eq!(STATS[2].at(px(140.), bounds), "750");
        assert_eq!(STATS[3].at(px(19.), bounds), "0.05");
        assert_eq!(STATS[3].at(px(140.), bounds), "6");
        assert_eq!(damage.at(px(262.), bounds), "200");
        let entry = Node::parse(
            r#"<Item><TimeBetweenShots value="0.420000"/><ReloadTimeMP value="-1.0"/><ReloadTimeSP value="2.0"/><AnimReloadRate value="1.25"/></Item>"#,
        )
        .unwrap();
        assert_eq!(STATS[1].locate(&entry).unwrap().2.round(), 143.);
        assert_eq!(STATS[3].locate(&entry), Some((3, 0, 1.25)));
    }
}
