use super::*;
use preferences::{Field, Theme};

fn card() -> Div {
    surface()
        .p_4()
        .border_1()
        .border_color(rgb(theme_color(HAIRLINE)))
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
    tags: &'static [&'static str],
    label: &'static str,
    unit: &'static str,
    max: f64,
    step: f64,
    rpm: bool,
}

const STATS: [Stat; 4] = [
    Stat {
        tags: &["Damage"],
        label: "Damage",
        unit: "per hit",
        max: 200.,
        step: 1.,
        rpm: false,
    },
    Stat {
        tags: &["TimeBetweenShots"],
        label: "Fire rate",
        unit: "RPM",
        max: 1600.,
        step: 5.,
        rpm: true,
    },
    Stat {
        tags: &["WeaponRange"],
        label: "Range",
        unit: "m",
        max: 1500.,
        step: 1.,
        rpm: false,
    },
    Stat {
        tags: &["ReloadTimeMP", "ReloadTimeSP"],
        label: "Reload time",
        unit: "s",
        max: 12.,
        step: 0.05,
        rpm: false,
    },
];

impl Stat {
    fn locate(self, entry: &Node) -> Option<(usize, usize, f64)> {
        self.tags.iter().find_map(|tag| {
            let (path, child) = entry
                .children
                .iter()
                .enumerate()
                .find(|(_, child)| child.tag == *tag)?;
            let (attribute, (_, raw)) = child
                .attributes
                .iter()
                .enumerate()
                .find(|(_, (key, _))| key == "value")?;
            let stored = raw
                .parse::<f64>()
                .ok()
                .filter(|number| number.is_finite())?;
            Some((
                path,
                attribute,
                if self.rpm && stored > 0. {
                    60. / stored
                } else {
                    stored
                },
            ))
        })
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

#[cfg(test)]
mod tests {
    use super::{Bounds, Node, STATS, point, px, size};

    #[test]
    fn slider_coordinates_and_stored_units_match_the_controls() {
        let bounds = Bounds {
            origin: point(px(10.), px(0.)),
            size: size(px(260.), px(24.)),
        };
        let damage = STATS[0];
        assert_eq!(damage.at(px(18.), bounds), "0");
        assert_eq!(damage.at(px(140.), bounds), "100");
        assert_eq!(damage.at(px(262.), bounds), "200");
        let entry = Node::parse(
            r#"<Item><TimeBetweenShots value="0.420000"/><ReloadTimeMP value="-1.0"/></Item>"#,
        )
        .unwrap();
        assert_eq!(STATS[1].locate(&entry).unwrap().2.round(), 143.);
        assert_eq!(STATS[3].locate(&entry).unwrap().2, -1.);
    }
}

pub(crate) struct StatDrag {
    stat: Stat,
    bounds: Bounds<Pixels>,
}

impl Editor {
    pub(super) fn settings_page(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let prefs = &self.preferences;
        let appearance = card()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("APPEARANCE"))
            .child(
                div().flex().flex_wrap().gap_2().children(
                    [
                        (Theme::Carbon, "Carbon Dark"),
                        (Theme::Black, "Pitch Black"),
                        (Theme::Light, "Light"),
                    ]
                    .map(|(theme, label)| {
                        button(label, "appearance", label)
                            .when(theme == prefs.theme, |item| {
                                item.bg(rgb(theme_color(INPUT)))
                                    .text_color(rgb(theme_color(ACCENT)))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let mut next = this.preferences.clone();
                                next.theme = theme;
                                let result = this.apply_preferences(next);
                                this.report(result, cx);
                            }))
                    }),
                ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child("Accent")
                    .children(
                        [
                            (0xf97316, "Orange"),
                            (0x60a5fa, "Blue"),
                            (0x34d399, "Green"),
                            (0xc084fc, "Violet"),
                        ]
                        .map(|(color, label)| {
                            div()
                                .id(label)
                                .w(px(22.))
                                .h(px(22.))
                                .rounded_full()
                                .bg(rgb(color))
                                .border_2()
                                .border_color(rgb(if color == prefs.accent {
                                    theme_color(FG)
                                } else {
                                    color
                                }))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let mut next = this.preferences.clone();
                                    next.accent = color;
                                    let result = this.apply_preferences(next);
                                    this.report(result, cx);
                                }))
                        }),
                    ),
            )
            .child(
                button(
                    "density",
                    "settings",
                    if prefs.compact {
                        "Density: Compact"
                    } else {
                        "Density: Comfortable"
                    },
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    let mut next = this.preferences.clone();
                    next.compact = !next.compact;
                    let result = this.apply_preferences(next);
                    this.report(result, cx);
                })),
            );
        let paths = card()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("EXTERNAL TOOLS & PATHS"))
            .when(cfg!(windows), |section| {
                section.child(self.path_row("CodeWalker", prefs.codewalker_path(), 0, cx))
            })
            .child(self.path_row(
                "FXServer resources",
                prefs.fxserver.clone().filter(|path| path.is_dir()),
                1,
                cx,
            ))
            .child(self.path_row(
                "Default projects folder",
                prefs.projects.clone().filter(|path| path.is_dir()),
                2,
                cx,
            ));
        let automation = card()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("MCP & AUTOMATION"))
            .child(
                button(
                    "mcp-toggle",
                    "code",
                    if self.mcp_server.is_some() {
                        "Local MCP server: On"
                    } else {
                        "Local MCP server: Off"
                    },
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    let mut next = this.preferences.clone();
                    next.mcp_enabled = this.mcp_server.is_none();
                    let result = this.apply_preferences(next);
                    this.report(result, cx);
                })),
            )
            .child(self.settings_field("Local port", Field::Port, cx))
            .child(div().flex().flex_wrap().gap_2().children(
                [(true, "Claude Code"), (false, "Codex CLI")].map(|(claude, label)| {
                    button(label, "copy", format!("Copy {label} config")).on_click(cx.listener(
                        move |this, _, _, cx| {
                            let url = format!("http://127.0.0.1:{}/mcp", this.preferences.mcp_port);
                            let config = if claude {
                                format!("claude mcp add --transport http vweapons-studio {url}")
                            } else {
                                format!("[mcp_servers.vweapons-studio]\nurl = \"{url}\"")
                            };
                            cx.write_to_clipboard(ClipboardItem::new_string(config));
                            this.status = format!("{label} configuration copied");
                            cx.notify();
                        },
                    ))
                }),
            ))
            .child(self.settings_field("Autosave delay (seconds)", Field::Autosave, cx))
            .child(self.settings_field(
                "Minimum time between backups (seconds)",
                Field::BackupInterval,
                cx,
            ))
            .child(self.settings_field("Backups to retain", Field::Backups, cx));
        let defaults = card()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("WEAPON DEFAULTS"))
            .child(self.settings_field("Manifest author", Field::Author, cx))
            .child(self.settings_field("Weapon ID prefix", Field::Prefix, cx))
            .child(
                button(
                    "pair-textures",
                    "file",
                    if prefs.pair_textures {
                        "Auto-pair matching .ytd: On"
                    } else {
                        "Auto-pair matching .ytd: Off"
                    },
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    let mut next = this.preferences.clone();
                    next.pair_textures = !next.pair_textures;
                    let result = this.apply_preferences(next);
                    this.report(result, cx);
                })),
            );
        div()
            .id("settings")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                div()
                    .max_w(px(860.))
                    .mx_auto()
                    .p_5()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        button("back-to-project", "back", "Back to Project").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.settings_open = false;
                                this.settings_edit = None;
                                cx.notify();
                            },
                        )),
                    )
                    .child(page_title("Settings"))
                    .child(appearance)
                    .child(paths)
                    .child(automation)
                    .child(defaults)
                    .child(
                        div()
                            .text_color(rgb(theme_color(MUTED)))
                            .child(self.status.clone()),
                    ),
            )
    }

    fn settings_field(&self, label: &'static str, field: Field, cx: &mut Context<Self>) -> Div {
        let active = self
            .settings_edit
            .as_ref()
            .filter(|(current, _, _)| *current == field);
        let text = active
            .map(|(_, value, _)| value.clone())
            .unwrap_or_else(|| field.value(&self.preferences));
        let shown = if text.is_empty() && active.is_none() {
            "—".into()
        } else {
            text
        };
        div()
            .flex()
            .justify_between()
            .items_center()
            .gap_2()
            .child(label)
            .child(
                value_field(
                    5000 + field as usize,
                    shown,
                    240.,
                    active.is_some(),
                    active.is_some_and(|(_, _, replace)| *replace),
                    None,
                )
                .bg(rgb(theme_color(INPUT)))
                .border_1()
                .border_color(rgb(theme_color(LINE)))
                .text_size(px(12.))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if !this
                        .settings_edit
                        .as_ref()
                        .is_some_and(|(current, _, _)| *current == field)
                    {
                        this.settings_edit = Some((field, field.value(&this.preferences), true));
                    }
                    window.focus(&this.focus, cx);
                    cx.notify();
                })),
            )
    }

    fn path_row(
        &self,
        label: &'static str,
        path: Option<PathBuf>,
        slot: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let configured = match slot {
            0 => self.preferences.codewalker.as_ref(),
            1 => self.preferences.fxserver.as_ref(),
            _ => self.preferences.projects.as_ref(),
        };
        let display = path
            .as_ref()
            .or(configured)
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "No path selected".into());
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div().flex_1().min_w_0().child(label).child(
                    div()
                        .truncate()
                        .text_size(px(11.))
                        .text_color(rgb(theme_color(MUTED)))
                        .child(display),
                ),
            )
            .child(if path.is_some() {
                badge("Detected", 0x22a864)
            } else {
                badge("Not Found", 0xd97706)
            })
            .child(button(label, "folder", "Browse…").on_click(cx.listener(
                move |this, _, _, cx| {
                    let result = this.pick(
                        move || {
                            let dialog = rfd::FileDialog::new().set_title(label);
                            if slot == 0 {
                                dialog
                                    .add_filter("Windows executable", &["exe"])
                                    .pick_file()
                            } else {
                                dialog.pick_folder()
                            }
                        },
                        move |this, path| {
                            let mut next = this.preferences.clone();
                            match slot {
                                0 => next.codewalker = Some(path),
                                1 => next.fxserver = Some(path),
                                _ => next.projects = Some(path),
                            }
                            this.apply_preferences(next)
                        },
                    );
                    this.report(result, cx);
                },
            )))
    }

    pub(super) fn update_stat_drag(&mut self, x: Pixels) {
        if let (Some(drag), Some((_, _, value))) = (&self.stat_drag, &mut self.edit) {
            *value = drag.stat.at(x, drag.bounds);
            self.preview = None;
        }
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
                .child("Unavailable in this metadata")
                .into_any_element();
        };
        let stat = Stat {
            max: stat.max.max(stored).max(reference),
            ..stat
        };
        let automatic = stat.label == "Reload time" && stored < 0.;
        let numeric = move |value: f64| {
            if stat.rpm {
                format!("{value:.0}")
            } else {
                number(value)
            }
        };
        let active = self.edit.as_ref().filter(|(indices, attr, _)| {
            self.rpm_edit == stat.rpm && indices.as_slice() == [path] && *attr == Some(attribute)
        });
        let text = active
            .map(|(_, _, value)| value.clone())
            .unwrap_or_else(|| {
                if automatic {
                    "Auto (Anim)".into()
                } else {
                    numeric(stored)
                }
            });
        let displayed = text
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())
            .unwrap_or(stored);
        let span = (displayed / stat.max).clamp(0., 1.) as f32;
        let show_thumb = !automatic || displayed >= 0.;
        let baseline = (reference / stat.max).clamp(0., 1.) as f32;
        let entity = cx.entity().downgrade();
        let slider = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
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
                if show_thumb {
                    window.paint_quad(fill(
                        Bounds {
                            origin: center + point(travel * span - px(8.), px(-8.)),
                            size: size(px(16.), px(16.)),
                        },
                        rgb(theme_color(ACCENT)),
                    ));
                }
                let entity = entity.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble
                        || event.button != MouseButton::Left
                        || !bounds.contains(&event.position)
                    {
                        return;
                    }
                    let _ = entity.update(cx, |this, cx| {
                        if this.transferring {
                            return;
                        }
                        this.edit = Some((
                            vec![path],
                            Some(attribute),
                            stat.at(event.position.x, bounds),
                        ));
                        this.stat_drag = Some(StatDrag { stat, bounds });
                        this.rpm_edit = stat.rpm;
                        this.replace_on_type = false;
                        this.choices_open = false;
                        this.preview = None;
                        window.focus(&this.focus, cx);
                        cx.stop_propagation();
                        cx.notify();
                    });
                });
            },
        )
        .flex_1()
        .h(px(36.))
        .max_w(px(260.))
        .min_w(px(32.));
        let delta = if displayed < 0. && stat.label == "Reload time" {
            format!("— vs {}", preset_label)
        } else {
            let change = displayed - reference;
            format!(
                "{}{} vs {}",
                if change > 0. { "+" } else { "" },
                if stat.rpm {
                    format!("{change:.0}")
                } else {
                    number(change)
                },
                preset_label
            )
        };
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
                        value_field(
                            4000 + ordinal,
                            text,
                            132.,
                            active.is_some(),
                            self.replace_on_type,
                            (!(automatic && active.is_none())).then_some(stat.unit),
                        )
                        .bg(rgb(theme_color(INPUT)))
                        .border_1()
                        .border_color(rgb(theme_color(LINE)))
                        .font_family(MONO)
                        .text_size(px(15.))
                        .overflow_hidden()
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.edit = Some((vec![path], Some(attribute), numeric(stored)));
                                this.rpm_edit = stat.rpm;
                                this.replace_on_type = true;
                                this.choices_open = false;
                                window.focus(&this.focus, cx);
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        div()
                            .w(px(104.))
                            .truncate()
                            .px_1()
                            .text_size(px(12.))
                            .text_color(rgb(theme_color(MUTED)))
                            .bg(rgb(theme_color(SIDEBAR)))
                            .child(delta),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn builder_workspace(&self, columns: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let content = div()
            .id("builder-scroll")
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
        let preset = weapon_archetype(
            self.project.as_ref().and_then(|(_, project)| {
                (!self.components)
                    .then(|| {
                        project
                            .weapons
                            .get(self.selected)
                            .and_then(|entry| entry.template)
                    })
                    .flatten()
            }),
            entry,
        );
        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .pb_3()
            .child(
                icon(if self.components {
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
        let specific_base = self.project.as_ref().and_then(|(_, project)| {
            project
                .weapons
                .get(self.selected)
                .and_then(|entry| entry.base_weapon)
        });
        let base = specific_base.map_or_else(|| preset.stats(), BaseWeapon::stats);
        let preset_label = specific_base.map_or_else(|| preset.label(), BaseWeapon::label);
        let heading_card =
            |title: &'static str, glyph, section: Section, cx: &mut Context<Self>| {
                let open = self.advanced || self.components || self.open_section == Some(section);
                let panel = card().min_w_0().p_3().flex().flex_col().gap_2();
                if self.advanced || self.components {
                    panel.child(
                        div()
                            .flex()
                            .items_center()
                            .h(px(42.))
                            .px_2()
                            .gap_2()
                            .child(icon(glyph))
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title),
                            ),
                    )
                } else {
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
                                this.open_section =
                                    (this.open_section != Some(section)).then_some(section);
                                cx.notify();
                            })),
                    )
                }
            };
        let visible =
            |section| self.advanced || self.components || self.open_section == Some(section);
        let fields = |section, cx: &mut Context<Self>| self.section_form(entry, section, cx);
        let identity = heading_card("Identity", "weapon", Section::General, cx)
            .when(visible(Section::General), |card| {
                card.child(fields(Section::General, cx))
            });
        if self.components {
            return content.child(div().w_full().child(header).child(identity));
        }
        let ballistics = heading_card("Ballistics", "chart", Section::Ballistics, cx).when(
            visible(Section::Ballistics),
            |card| {
                card.when(matches!(specific_base, Some(BaseWeapon::Bat | BaseWeapon::Crowbar)), |card| {
                    card.child(div().text_size(px(13.)).text_color(rgb(theme_color(MUTED)))
                        .child("Melee damage comes from the game's combat rules. Use the multiplayer damage multipliers below to tune it."))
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
                card.child(fields(Section::Effects, cx))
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

    fn texture_options(&self, cx: &mut Context<Self>) -> Div {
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
                    if self.texture_compression == mode {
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
                .when(self.texture_compression == mode, |row| {
                    row.bg(rgb(theme_color(INPUT)))
                        .border_color(rgb(theme_color(ACCENT)))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.texture_compression = mode;
                    this.texture_reduction_edit = false;
                    cx.notify();
                })),
            );
        }
        options
            .child(div().pt_2().font_weight(FontWeight::SEMIBOLD).child("Reduce dimensions (%)"))
            .child(button("texture-reduction", "edit", format!("{}{} %", self.texture_reduction, if self.texture_reduction_edit { "|" } else { "" }))
                .h(px(34.)).px_3().rounded_md().border_1().border_color(rgb(theme_color(LINE))).bg(rgb(theme_color(INPUT)))
                .on_click(cx.listener(|this, _, window, cx| {
                    if !this.texture_reduction_edit {
                        this.texture_reduction.clear();
                    }
                    this.texture_reduction_edit = true;
                    window.focus(&this.focus, cx);
                    cx.notify();
                })))
            .child(div().text_size(px(12.)).text_color(rgb(theme_color(MUTED)))
                .child("Enter 0 to keep the dimensions. Other percentages use an available smaller mip."))
    }

    pub(super) fn ytd_confirmation(&self, cx: &mut Context<Self>) -> Div {
        let count = self.project.as_ref().map_or(0, |(_, project)| {
            project
                .assets
                .iter()
                .filter(|asset| {
                    std::path::Path::new(asset)
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("ytd"))
                })
                .count()
        });
        let valid = self
            .texture_reduction
            .parse::<u8>()
            .is_ok_and(|value| value < 100);
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Optimise all YTDs?"),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(rgb(theme_color(MUTED)))
                    .child(if count == 1 {
                        "Optimise 1 texture dictionary. The original will be backed up.".into()
                    } else {
                        format!(
                            "Optimise {count} texture dictionaries. Originals will be backed up."
                        )
                    }),
            )
            .child(self.texture_options(cx))
            .child(button("batch-generate-mips",
                if self.texture_batch_mips { "check" } else { "refresh" },
                if self.texture_batch_mips { "Generate mipmaps: On" } else { "Generate mipmaps: Off" })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.texture_batch_mips = !this.texture_batch_mips;
                    cx.notify();
                })))
            .when(self.texture_batch_mips, |panel| panel.child(
                div().text_size(px(12.)).text_color(rgb(theme_color(MUTED)))
                    .child("Targets 9 levels or more after resizing. Each level halves both dimensions. Small textures or limited space can yield fewer.")
            ))

            .when(!valid, |panel| {
                panel.child("Enter a percentage from 0 to 99.")
            })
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
                                this.menu = None;
                                this.texture_reduction_edit = false;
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
                        .when(
                            valid && count > 0 && !self.busy && !self.transferring,
                            |control| {
                                control.on_click(cx.listener(|this, _, _, cx| {
                                    let result = this.optimise_all_ytds();
                                    if result.is_ok() {
                                        this.menu = None;
                                    }
                                    this.report(result, cx);
                                }))
                            },
                        )
                        .when(
                            !valid || count == 0 || self.busy || self.transferring,
                            |control| control.opacity(0.5),
                        ),
                    ),
            )
    }

    pub(super) fn inspection_panel(&self, drawer: Option<&Drawer>, cx: &mut Context<Self>) -> Div {
        let pane = div()
            .w(px(320.))
            .flex_shrink_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(rgb(theme_color(SIDEBAR)))
            .border_l_1()
            .border_color(rgb(theme_color(LINE)));
        if let Some(asset) = self.texture_asset.as_ref().filter(|_| drawer.is_none()) {
            let mut list =
                div()
                    .id("texture-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_2()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(button("back-to-assets", "back", "Back to assets").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.texture_asset = None;
                            cx.notify();
                        }),
                    ))
                    .child(div().font_family(MONO).truncate().child(asset.clone()))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(theme_color(MUTED)))
                            .child(self.status.clone()),
                    );
            if !self.texture_entries.is_empty() {
                let name = asset.clone();
                list = list.child(
                    card().p_2().child(self.texture_options(cx)).child(
                        button(
                            "optimise-all-textures",
                            "refresh",
                            "Optimise all in this file",
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let result = this.queue_textures(name.clone(), Some(None));
                            this.report(result, cx);
                        })),
                    ),
                );
            }
            if self.texture_entries.is_empty() && self.status == "Textures ready" {
                list = list.child("This asset contains no textures.");
            }
            for texture in &self.texture_entries {
                let name = asset.clone();
                let index = texture.index;
                list = list.child(
                    card()
                        .p_2()
                        .child(
                            div()
                                .font_family(MONO)
                                .text_size(px(13.))
                                .child(texture.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(theme_color(MUTED)))
                                .child(format!(
                                    "{} × {} · {} mip levels",
                                    texture.width, texture.height, texture.levels
                                )),
                        )
                        .when(texture.can_generate_mips, |row| {
                            let full_asset = asset.clone();
                            let half_asset = asset.clone();
                            row.child(
                                button(("generate-mips", index), "refresh", "Generate mipmaps")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let result = this.queue_mip_generation(
                                            full_asset.clone(),
                                            index,
                                            false,
                                        );
                                        this.report(result, cx);
                                    })),
                            )
                            .when(
                                texture.width.min(texture.height) >= 16,
                                |row| {
                                    row.child(
                                        button(
                                            ("generate-half-mips", index),
                                            "refresh",
                                            "Generate at half size",
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                let result = this.queue_mip_generation(
                                                    half_asset.clone(),
                                                    index,
                                                    true,
                                                );
                                                this.report(result, cx);
                                            }),
                                        ),
                                    )
                                },
                            )
                        })
                        .when(texture.can_reduce || texture.can_convert, |row| {
                            row.child(
                                button(("reduce-texture", index), "refresh", "Optimise texture")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let result =
                                            this.queue_textures(name.clone(), Some(Some(index)));
                                        this.report(result, cx);
                                    })),
                            )
                        })
                        .when(!texture.can_reduce && !texture.can_convert, |row| {
                            row.child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgb(theme_color(MUTED)))
                                    .child("No supported smaller mip"),
                            )
                        }),
                );
            }
            return pane.child(list);
        }
        if let Some(drawer) = drawer {
            return pane.child(self.drawer(drawer, cx));
        }
        let mut header = div()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(rgb(theme_color(LINE)))
            .child(heading("ASSETS & OUTPUT"));
        if self.advanced {
            header = header.child(
                button("output-preview", "code", "Generated XML / manifest").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.show(Drawer::SelectedXml);
                        cx.notify();
                    },
                )),
            );
        }
        #[cfg(windows)]
        {
            header = header.child(Self::action(
                "Open in CodeWalker",
                Self::open_codewalker,
                cx,
            ));
        }
        let mut details = div()
            .id("output-assets")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_2();
        if let Some(entry) = self.entry() {
            details = details.child(self.asset_workspace(entry, cx));
        } else {
            details = details.child(
                div()
                    .p_2()
                    .text_color(rgb(theme_color(MUTED)))
                    .child("Select a weapon to inspect its assets."),
            );
        }
        pane.child(header).child(details)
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
                        if let Some(draft) = &mut this.weapon_draft {
                            if draft.archetype != preset {
                                draft.archetype = preset;
                                draft.base = BaseWeapon::for_class(preset)[0];
                            }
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
                                if let Some(draft) = &mut this.weapon_draft {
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
                        bare_control("draft-id", "")
                            .h(px(36.))
                            .gap_2()
                            .when(self.draft_edit, |field| field.cursor_text())
                            .child(icon("edit"))
                            .child(
                                div()
                                    .flex()
                                    .min_w_0()
                                    .items_center()
                                    .overflow_hidden()
                                    .child(div().truncate().child(draft.id.clone()))
                                    .when(self.draft_edit, |value| {
                                        value.child(
                                            div()
                                                .ml(px(1.))
                                                .w(px(1.))
                                                .h(px(17.))
                                                .flex_shrink_0()
                                                .bg(rgb(theme_color(ACCENT))),
                                        )
                                    }),
                            )
                            .bg(rgb(theme_color(INPUT)))
                            .border_1()
                            .border_color(rgb(theme_color(if self.draft_edit {
                                FOCUS
                            } else {
                                LINE
                            })))
                            .font_family(MONO)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.draft_edit = true;
                                window.focus(&this.focus, cx);
                                cx.notify();
                            })),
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
                                    this.draft_edit = false;
                                }
                                cx.notify();
                            },
                        )),
                    ),
            )
    }

    fn asset_workspace(&self, entry: &Node, cx: &mut Context<Self>) -> Div {
        let (_, project) = self.project.as_ref().unwrap();
        let assets = if self.components {
            project
                .components
                .get(self.selected)
                .map(|entry| entry.assets.as_slice())
        } else {
            project
                .weapons
                .get(self.selected)
                .map(|entry| entry.assets.as_slice())
        }
        .unwrap_or_default();
        let mut files = card()
            .flex()
            .flex_col()
            .gap_2()
            .child(heading("MODELS & TEXTURES"));
        if assets.is_empty() {
            files = files.child("No project assets are linked to this entry.");
        }
        for (index, asset) in assets.iter().enumerate() {
            let name = asset.clone();
            let missing = self
                .diagnostics
                .iter()
                .any(|warning| missing_texture_model(warning) == Some(asset.as_str()));
            files = files.child(
                div()
                    .px_2()
                    .py_2()
                    .bg(rgb(theme_color(SIDEBAR)))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(icon(if asset.to_ascii_lowercase().ends_with(".ydr") {
                                "mesh"
                            } else {
                                "file"
                            }))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(MONO)
                                    .text_size(px(12.))
                                    .child(asset.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(if missing {
                                badge("Missing .ytd", 0xd97706)
                            } else {
                                badge("Linked", 0x22a864)
                            })
                            .child({
                                let asset_name = asset.clone();
                                button(("inspect-textures", index), "mesh", "Textures…").on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        let result = this.queue_textures(asset_name.clone(), None);
                                        this.report(result, cx);
                                    }),
                                )
                            })
                            .child(
                                button(("replace-asset", index), "refresh", "Replace…").on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        let result = this.replace_project_asset(name.clone());
                                        this.report(result, cx);
                                    }),
                                ),
                            ),
                    ),
            );
        }
        let mut attachments = card()
            .flex()
            .flex_col()
            .gap_2()
            .child(heading("ATTACHMENTS"));
        let (point_root, points) = entry
            .children
            .iter()
            .enumerate()
            .find(|(_, child)| child.tag == "AttachPoints")
            .map(|(index, node)| (index, node.children.as_slice()))
            .unwrap_or_default();
        if points.is_empty() {
            attachments = attachments.child("No attachments are configured for this weapon.");
        }
        for (point_index, point) in points.iter().enumerate() {
            let group = match point.field("AttachBone") {
                "WAPClip" => "Magazine",
                "WAPScop" | "WAPScop_2" => "Scope",
                "WAPSupp" => "Suppressor",
                "WAPGrip" => "Grip",
                "WAPFlsh" | "WAPFlshLasr" => "Flashlight",
                _ => "Attachment",
            };
            if let Some((list_index, entries)) = point
                .children
                .iter()
                .enumerate()
                .find(|(_, child)| child.tag == "Components")
            {
                for (component_index, component) in entries.children.iter().enumerate() {
                    let name = component.field("Name");
                    let attachment_key = (point_index, component_index);
                    let bone = point.field("AttachBone");
                    let compatible: Vec<_> = project
                        .components
                        .iter()
                        .filter(|replacement| {
                            replacement
                                .info
                                .field("WeaponAttachBone")
                                .eq_ignore_ascii_case(bone)
                        })
                        .map(|replacement| replacement.info.field("Name"))
                        .filter(|candidate| {
                            !candidate.is_empty() && !candidate.eq_ignore_ascii_case(name)
                        })
                        .collect();
                    let name_index = component
                        .children
                        .iter()
                        .position(|child| child.tag == "Name");
                    let linked = project
                        .components
                        .iter()
                        .any(|component| component.info.field("Name").eq_ignore_ascii_case(name));
                    attachments = attachments.child(
                        div()
                            .px_2()
                            .py_2()
                            .bg(rgb(theme_color(SIDEBAR)))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(icon("mesh"))
                                    .child(div().flex_1().child(group))
                                    .child(if linked {
                                        badge("Linked", 0x22a864)
                                    } else {
                                        badge("Game reference", theme_color(MUTED))
                                    }),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .font_family(MONO)
                                    .text_size(px(11.))
                                    .child(name.to_owned()),
                            )
                            .when(!compatible.is_empty() && name_index.is_some(), |row| {
                                row.child(
                                    button(
                                        (
                                            "replace-attachment",
                                            point_index * 65536 + component_index,
                                        ),
                                        "refresh",
                                        "Replace…",
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.attachment_picker =
                                                if this.attachment_picker == Some(attachment_key) {
                                                    None
                                                } else {
                                                    Some(attachment_key)
                                                };
                                            cx.notify();
                                        },
                                    )),
                                )
                            }),
                    );
                    if let Some(name_index) =
                        name_index.filter(|_| self.attachment_picker == Some(attachment_key))
                    {
                        let options = compatible.iter().enumerate().map(|(index, candidate)| {
                            let candidate = candidate.to_string();
                            button(("attachment-choice", index), "mesh", candidate.clone())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.edit = Some((
                                        vec![
                                            point_root,
                                            point_index,
                                            list_index,
                                            component_index,
                                            name_index,
                                        ],
                                        None,
                                        candidate.clone(),
                                    ));
                                    this.rpm_edit = false;
                                    this.replace_on_type = false;
                                    this.attachment_picker = None;
                                    let result = this.apply();
                                    this.report(result, cx);
                                }))
                        });
                        attachments = attachments.child(
                            div()
                                .ml_4()
                                .p_2()
                                .flex()
                                .flex_col()
                                .border_l_1()
                                .border_color(rgb(theme_color(LINE)))
                                .children(options),
                        );
                    }
                }
            }
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(files)
            .child(attachments)
    }
}
