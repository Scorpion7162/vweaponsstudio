use super::*;

fn settings_card(title: &'static str) -> Div {
    card().flex().flex_col().gap_3().child(heading(title))
}

fn matching_sections(query: &str) -> [bool; 4] {
    let query = query.to_ascii_lowercase();
    [
        "appearance theme carbon dark pitch black light accent orange blue green violet \
         density: compact comfortable",
        "external tools & paths codewalker fxserver resources default projects folder \
         browse… detected not found no path selected",
        "mcp & automation local server: on off enabled but unavailable · click to disable \
         port copy claude code codex cli config autosave delay (seconds) minimum time \
         between backups to retain",
        "weapon defaults manifest author id prefix textures auto-pair matching .ytd: on off",
    ]
    .map(|terms| query.split_whitespace().all(|q| terms.contains(q)))
}

fn mcp_toggle_label(enabled: bool, running: bool) -> &'static str {
    match (enabled, running) {
        (false, _) => "Local MCP server: Off",
        (true, true) => "Local MCP server: On",
        (true, false) => "Local MCP server: Enabled but unavailable · Click to disable",
    }
}

impl Editor {
    pub(in crate::workbench) fn settings_page(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let prefs = &self.preferences;
        let sections = matching_sections(&self.tools.settings);
        let appearance = settings_card("APPEARANCE")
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
        let detected = self.detected_paths.get_or_insert_with(|| {
            let result = std::sync::Arc::new(std::sync::OnceLock::new());
            let output = result.clone();
            let prefs = prefs.clone();
            let task = cx.background_spawn(async move {
                let _ = output.set([
                    if cfg!(windows) {
                        prefs.codewalker_path()
                    } else {
                        None
                    },
                    prefs.fxserver.filter(|p| p.is_dir()),
                    prefs.projects.filter(|p| p.is_dir()),
                ]);
            });
            cx.spawn(async move |this, cx| {
                task.await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
            result
        });
        let [codewalker, fxserver, projects] = detected.get().cloned().unwrap_or_default();
        let paths = settings_card("EXTERNAL TOOLS & PATHS")
            .when(cfg!(windows), |section| {
                section.child(self.path_row("CodeWalker", codewalker, 0, cx))
            })
            .child(self.path_row("FXServer resources", fxserver, 1, cx))
            .child(self.path_row("Default projects folder", projects, 2, cx));
        let automation = settings_card("MCP & AUTOMATION")
            .child(
                button(
                    "mcp-toggle",
                    "code",
                    mcp_toggle_label(prefs.mcp_enabled, self.mcp_server.is_some()),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    let mut next = this.preferences.clone();
                    next.mcp_enabled = !next.mcp_enabled;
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
        let defaults = settings_card("WEAPON DEFAULTS")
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
            .track_scroll(&self.navigation.scroll[1])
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
                                this.dialogs.settings_open = false;
                                cx.notify();
                            },
                        )),
                    )
                    .child(page_title("Settings"))
                    .child(self.text_input(
                        "settings-query",
                        Target::SettingsQuery,
                        self.tools.settings.clone(),
                        "Search settings…",
                        cx,
                    ))
                    .when(!sections.contains(&true), |d| {
                        d.child("No matching settings")
                    })
                    .when(sections[0], |d| d.child(appearance))
                    .when(sections[1], |d| d.child(paths))
                    .when(sections[2], |d| d.child(automation))
                    .when(sections[3], |d| d.child(defaults))
                    .child(
                        div()
                            .text_color(rgb(theme_color(MUTED)))
                            .child(self.status.clone()),
                    ),
            )
    }

    pub(in crate::workbench) fn settings_field(
        &self,
        label: &'static str,
        field: Field,
        cx: &mut Context<Self>,
    ) -> Div {
        let index = 5000 + field as usize;
        div()
            .flex()
            .justify_between()
            .items_center()
            .gap_2()
            .child(label)
            .child(
                value_field(
                    index,
                    self.text_input(
                        ("setting-text", index),
                        Target::Setting(field),
                        field.value(&self.preferences),
                        "—",
                        cx,
                    ),
                    240.,
                    None,
                )
                .border_color(rgb(theme_color(LINE)))
                .text_size(px(12.)),
            )
    }

    pub(in crate::workbench) fn path_row(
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
}

#[cfg(test)]
mod tests {
    use super::{matching_sections, mcp_toggle_label};

    #[test]
    fn search_matches_visible_labels_within_one_section() {
        for (query, section) in [
            ("  CaRbOn   Dark ", 0),
            ("Density: Comfortable", 0),
            ("Pitch Black", 0),
            ("FXServer resources", 1),
            ("Default projects folder", 1),
            ("Copy Codex CLI config", 2),
            ("Claude Code", 2),
            ("Minimum time between backups (seconds)", 2),
            ("Manifest author", 3),
            ("Auto-pair matching .ytd", 3),
        ] {
            let mut expected = [false; 4];
            expected[section] = true;
            assert_eq!(matching_sections(query), expected, "{query}");
        }
        assert_eq!(matching_sections("   "), [true; 4]);
        assert_eq!(matching_sections("Carbon Codex"), [false; 4]);
    }

    #[test]
    fn enabled_mcp_without_a_listener_is_distinct_from_off_and_running() {
        assert_eq!(mcp_toggle_label(false, false), "Local MCP server: Off");
        assert_eq!(mcp_toggle_label(true, true), "Local MCP server: On");
        let unavailable = mcp_toggle_label(true, false);
        assert!(unavailable.contains("unavailable"));
        assert!(unavailable.contains("disable"));
        assert_eq!(matching_sections(unavailable), [false, false, true, false]);
    }
}
