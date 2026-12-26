use super::*;
impl Editor {
    pub(super) fn action(
        label: &'static str,
        command: Command,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        bare_control(label, "")
            .gap_2()
            .when(label != "Add Weapon", |button| {
                button.hover(|style| style.bg(rgb(theme_color(HOVER))))
            })
            .when_some(action_icon(label), |button, glyph| {
                button.child(if label == "Add Weapon" {
                    icon(glyph).text_color(rgb(theme_color(CANVAS)))
                } else {
                    icon(glyph)
                })
            })
            .child(match label {
                "↗ Asset folder" => "Asset folder",
                "＋ Metadata" => "Metadata",
                "＋ Assets" => "Assets",
                _ => label,
            })
            .when(label == "Add Weapon", primary)
            .when(matches!(label, "Save" | "● Save"), |button| {
                button.h(px(36.)).px_3().bg(rgb(theme_color(INPUT)))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.dialogs.menu = None;
                let result = if this.busy
                    && !matches!(label, "Save" | "● Save" | "Save project" | "fxmanifest.lua")
                {
                    Err(anyhow::anyhow!("Wait for the current project operation"))
                } else {
                    command(this)
                };
                this.report(result, cx);
            }))
    }

    pub(super) fn menu_button(
        &self,
        menu: Menu,
        label: &'static str,
        glyph: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        let accent = menu == Menu::Export;
        let item = bare_control(label, "")
            .gap_2()
            .child(icon(glyph).when(accent, |icon| icon.text_color(rgb(theme_color(CANVAS)))))
            .child(label)
            .when(menu == Menu::YtdConfirmation, |item| {
                item.bg(rgb(theme_color(INPUT)))
                    .border_1()
                    .border_color(rgb(theme_color(if self.dialogs.menu == Some(menu) {
                        ACCENT
                    } else {
                        LINE
                    })))
                    .tooltip(|_, cx| {
                        cx.new(|_| {
                            FullValueTooltip(
                                "Resize, compress and generate mipmaps for the entire pack".into(),
                            )
                        })
                        .into()
                    })
            });
        let trigger = (if accent {
            primary(item)
        } else {
            item.hover(|style| style.bg(rgb(theme_color(HOVER))))
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.dialogs.menu = if this.dialogs.menu == Some(menu) {
                None
            } else {
                Some(menu)
            };
            if this.dialogs.menu == Some(Menu::Export) {
                this.refresh_pending = true;
                this.start_job(cx);
            }
            cx.notify();
        }));
        let owner = match self.dialogs.menu {
            Some(Menu::Preview) => Menu::Preview,
            Some(Menu::YtdConfirmation) => Menu::YtdConfirmation,
            Some(Menu::File | Menu::Import | Menu::Resources | Menu::Edit | Menu::Help) => {
                Menu::File
            }
            _ => Menu::Export,
        };
        let mut host = div().relative().flex_shrink_0().child(trigger);
        if !accent
            && owner == menu
            && let Some(panel) = self.menu_panel(cx)
        {
            let panel = panel
                .occlude()
                .w(px(208.))
                .p_1()
                .rounded_lg()
                .bg(rgb(theme_color(SIDEBAR)))
                .border_1()
                .border_color(rgb(theme_color(LINE)))
                .when(self.dialogs.menu == Some(Menu::YtdConfirmation), |p| {
                    p.w(px(400.)).p_3()
                })
                .when(self.dialogs.menu == Some(Menu::Resources), |p| {
                    p.w(px(520.))
                });
            host = host.child(
                div().absolute().left_0().top(relative(1.)).child(
                    deferred(anchored().snap_to_window_with_margin(px(8.)).child(panel))
                        .with_priority(2),
                ),
            );
        }
        host
    }

    pub(super) fn show(&mut self, drawer: Drawer) {
        self.dialogs.settings_open = false;
        if matches!(self.visual, Some(crate::visual::Visual::Compare(_))) {
            self.visual = None;
        }
        self.panes.reveal(1);
        if let Some(v) = self.viewer() {
            v.expanded = false;
        }
        self.dialogs.drawer = if self.dialogs.drawer.as_ref() == Some(&drawer) {
            None
        } else {
            Some(drawer)
        };
    }

    pub(super) fn menu_panel(&self, cx: &mut Context<Self>) -> Option<Div> {
        Some(match self.dialogs.menu? {
            Menu::YtdConfirmation => self.ytd_confirmation(cx),
            Menu::File => div()
                .child(Self::action("New project", Self::create, cx))
                .child(Self::action("Open project…", Self::open, cx))
                .child(Self::action(
                    "Import resource…",
                    |this| this.import(false),
                    cx,
                ))
                .child(Self::action(
                    "Import replacement…",
                    |this| this.import(true),
                    cx,
                ))
                .child(Self::action(
                    "Save project",
                    Self::save,
                    cx,
                ))
                .child(control("more-edit", "Edit").on_click(cx.listener(|this, _, _, cx| {
                    this.dialogs.menu = Some(Menu::Edit);
                    cx.notify();
                })))
                .child(control("more-help", "Help").on_click(cx.listener(|this, _, _, cx| {
                    this.dialogs.menu = Some(Menu::Help);
                    cx.notify();
                }))),
            Menu::Edit => div()
                .child(Self::action("Undo", |e| e.undo(false), cx))
                .child(Self::action("Redo", |e| e.undo(true), cx))
                .child(Self::action("Save snapshot…",Self::snapshot_file,cx))
.child(Self::action("Compare with file…",Self::compare_file,cx))
.child(Self::action("Compare with saved", Self::compare, cx))
                .child(Self::action("Restore backup…", Self::restore_backup, cx))
                .child(
                    control("focus-filter", format!("Search project   {SHORTCUT_KEY}+F")).on_click(
                        cx.listener(|this, _, window, cx| {
                            this.dialogs.menu = None;
                            this.search_input(window, cx);
                        }),
                    ),
                )
                .child(
                    control("copy-id", "Copy selected IDs").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.dialogs.menu = None;
                            this.copy_entry_values(false, cx);
                        },
                    )),
                ),
            Menu::Help => div()
                .p_2()
                .text_size(px(12.))
                .child(
                    div()
                        .pb_2()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(concat!("vWeapons Studio ", env!("CARGO_PKG_VERSION"))),
                )
                .child(div().pb_2().text_color(rgb(theme_color(MUTED))).child(
                    "Create a weapon pack, click Add Weapon, and pick a class and base. Enter a game ID, add your model, then export the resource."
                ))
                .child(self.updates.message.clone())
                .child(control("check-updates","Check for updates").on_click(cx.listener(|this,_,_,cx|this.check_updates(cx,true))))
                .child(Self::action("Commands", Self::open_commands, cx)
                    .child(format!("· {SHORTCUT_KEY}+K")))
.child(Self::action("Open diagnostics folder",|e|{
                    let path=diagnostics::startup_log_path();
                    e.status=display_path(&path);
                    Self::open_folder(path.parent().context("Missing diagnostics folder")?)
                },cx))
                .child(format!("{SHORTCUT_KEY}+Z Undo  •  {SHORTCUT_KEY}+Y Redo"))
                .child(format!("{SHORTCUT_KEY}+S   Save project"))
                .child(div().child(format!("{SHORTCUT_KEY}+E   Export menu")))
                .child(div().child(format!("{SHORTCUT_KEY}+F   Filter resources")))
                .child(div().child("F11   Fullscreen"))
                .child(div().child(format!("{SHORTCUT_KEY}+click   Select multiple entries"))),
            Menu::Resources => div().child(heading("RESOURCES FOUND")).child(
                div()
                    .id("found-resources")
                    .max_h(px(320.))
                    .overflow_y_scroll()
                    .children(self.dialogs.resource_candidates.iter().enumerate().map(
                        |(index, folder)| {
                            let folder = folder.clone();
                            control(("resource-candidate", index), display_path(&folder))
                                .text_size(px(11.))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.dialogs.menu = None;
                                    let result = this.import_path(folder.clone(), false);
                                    this.report(result, cx);
                                }))
                        },
                    )),
            ),
            Menu::Import => div()
                .child(Self::action(
                    "FiveM resource folder",
                    |this| this.import(false),
                    cx,
                ))
                .child(Self::action(
                    "Loose replacement .meta",
                    |this| this.import(true),
                    cx,
                )),
            Menu::Preview => div()
                .when(!self.dialogs.settings_open && self.weapon_draft.is_none() && !matches!(self.visual,Some(crate::visual::Visual::Compare(_))), |menu| {
                    let mut menu=menu.child(heading("LAYOUT"));
                    for (side,name) in ["project sidebar","inspector"].into_iter().enumerate() {
                        let verb=if self.panes.width[side]>0. {"Hide"}else{"Show"};
                        menu=menu.child(control(("pane-menu",side),format!("{verb} {name}"))
                            .on_click(cx.listener(move |this,_,_,cx|{
                                this.dialogs.menu=None;
                                if let Some(v)=this.viewer(){v.expanded=false;}
                                this.panes.toggle(side);
                                this.persist_layout(cx);
                                cx.notify();
                            })));
                    }
                    menu.child(control("reset-layout","Reset layout").on_click(cx.listener(|this,_,_,cx|{
                        this.dialogs.menu=None;
                        if let Some(v)=this.viewer(){v.expanded=false;}
                        this.panes=Panes::default();
                        this.open_sections=Section::defaults();
                        this.persist_layout(cx);
                        cx.notify();
                    }))).child(div().my_1().h(px(1.)).bg(rgb(theme_color(LINE))))
                })
                .child(Self::action("Validate project", |this| {
                    this.refresh_pending = true;
                    this.show(Drawer::Validation);
                    Ok(())
                }, cx))
                .child(control("open-ytd-tools", "Optimise pack…").on_click(cx.listener(|this, _, _, cx| {
                    this.dialogs.menu = Some(Menu::YtdConfirmation);
                    cx.notify();
                })))

                .child(Self::action(
                    "View Generated XML",
                    |this| {
                        this.advanced = true;
                        this.show(Drawer::SelectedXml);
                        Ok(())
                    },
                    cx,
                ))
                .child(Self::action(
                    "fxmanifest.lua",
                    |this| {
                        this.show(Drawer::File("fxmanifest.lua".into()));
                        Ok(())
                    },
                    cx,
                )),
            Menu::Export => div()
                .flex().flex_col().gap_4()
                .child(page_title("Export resource"))
                .child(self.preflight(cx))
                .child(surface().flex().flex_col().gap_1().p_3()
                    .child(div().px_3().py_1().child(heading("Include with the pack")))
                    .child(checkbox_row("inventory-output", "Include ox_inventory setup",
                        Some("Adds weapon entries and tells the installer where to paste them."),
                        self.export_options.ox_inventory,
                    ).on_click(cx.listener(|this, _, _, cx| {
                        this.export_options.ox_inventory = !this.export_options.ox_inventory;
                        cx.notify();
                    })))
                    .child(checkbox_row("spawn-output", "Include a weapon ID list", None,
                        self.export_options.spawn_names,
                    ).on_click(cx.listener(|this, _, _, cx| {
                        this.export_options.spawn_names = !this.export_options.spawn_names;
                        cx.notify();
                    }))))
                .when(self.export_options.ox_inventory, |panel| panel.child(self.inventory_export_fields(cx)))
                .child(div().flex().flex_wrap().gap_2().children(
                    [
                        ("Export folder", (|this: &mut Editor| this.build(false)) as Command),
                        ("Export ZIP", (|this: &mut Editor| this.build(true)) as Command),
                        ("Export to FXServer", Self::export_to_fxserver as Command),
                    ].into_iter().map(|(label, export)| {
                        let button = bare_control(label, label).h(px(36.)).px_3();
                        (if label == "Export folder" { primary(button) } else { button.bg(rgb(theme_color(INPUT))).hover(|style| style.bg(rgb(theme_color(HOVER)))) })
                            .when(self.busy, |button| button.opacity(0.5))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.busy {
                                    let result = export(this);
                                    this.report(result, cx);
                                }
                            }))
                    }),
                ))
                .when(self.dialogs.finished_export.is_some(), |panel| panel.child(
                    control("last-export", "View last export").on_click(cx.listener(|this, _, _, cx| {
                        this.dialogs.menu = Some(Menu::ExportFinished);
                        cx.notify();
                    }))
                ))
                .child(div().text_color(rgb(theme_color(MUTED))).child(self.status.clone())),
            Menu::ExportFinished | Menu::ExportGuide => self.export_result_panel(cx)?,

        })
    }

    pub(super) fn has_dirty_fields(&self) -> bool {
        !self.dirty_entries.is_empty()
            || self
                .input
                .as_ref()
                .is_some_and(input::Session::changed_field)
    }
    pub(super) fn toolbar(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let compact = window.viewport_size().width < px(1220.) && self.project.is_some();
        let mut bar = div()
            .h(px(44.))
            .px_2()
            .flex()
            .items_center()
            .gap_1()
            .flex_shrink_0()
            .bg(rgb(theme_color(CHROME)))
            .when(self.project.is_some(), |chrome| {
                chrome.border_b_1().border_color(rgb(theme_color(LINE)))
            })
            .when(cfg!(windows) && !compact, |bar| {
                bar.child(titlebar_drag_area(
                    div()
                        .px_2()
                        .h_full()
                        .flex()
                        .items_center()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("vWeapons Studio"),
                    window,
                ))
            });
        if self.project.is_some() {
            bar = bar
                .child(self.menu_button(Menu::File, "File", "folder", cx))
                .child(self.menu_button(Menu::Preview, "View", "code", cx))
                .child(self.menu_button(Menu::YtdConfirmation, "Optimise pack", "refresh", cx));
            for (redo, label, symbol, key) in [(false, "Undo", "↶", "Z"), (true, "Redo", "↷", "Y")]
            {
                let enabled = !self.transferring
                    && self.weapon_draft.is_none()
                    && self.history.available(redo);
                bar = bar.child(
                    bare_control(label, if compact { symbol } else { label })
                        .tooltip(move |_, cx| {
                            cx.new(|_| {
                                FullValueTooltip(format!(
                                    "{label} project change · {SHORTCUT_KEY}+{key}"
                                ))
                            })
                            .into()
                        })
                        .when(!enabled, |d| d.opacity(0.38).cursor_default())
                        .when(enabled, |d| {
                            d.on_click(cx.listener(move |this, _, _, cx| {
                                let result = this.undo(redo);
                                this.report(result, cx);
                            }))
                        }),
                );
            }
        }
        bar = bar.child(titlebar_drag_area(
            div().flex_1().min_w(px(24.)).h_full(),
            window,
        ));
        if self.project.is_some() {
            let mut modes = div()
                .flex()
                .items_center()
                .border_1()
                .border_color(rgb(theme_color(LINE)));
            for (advanced, label) in [(false, "Simple"), (true, "Advanced")] {
                modes = modes.child(
                    control(label, label)
                        .h(px(33.))
                        .when(!compact, |item| item.px_3())
                        .when(self.advanced == advanced, |item| {
                            item.bg(rgb(theme_color(HOVER)))
                                .text_color(rgb(theme_color(ACCENT)))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.advanced = advanced;
                            this.dialogs.menu = None;
                            if !advanced {
                                this.dialogs.drawer = None;
                            }
                            cx.notify();
                        })),
                );
            }
            bar = bar.child(modes).child(divider());
            bar = bar.child(Self::action(
                if self.has_dirty_fields() {
                    "● Save"
                } else {
                    "Save"
                },
                Self::save,
                cx,
            ));
        }
        bar = bar.child(
            bare_control("settings", "")
                .gap_2()
                .child(icon("settings"))
                .when(!compact, |d| d.child("Settings"))
                .when(compact, |d| {
                    d.tooltip(|_, cx| cx.new(|_| FullValueTooltip("Settings".into())).into())
                })
                .h(px(33.))
                .px_3()
                .hover(|button| button.bg(rgb(theme_color(HOVER))))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.dialogs.settings_open = !this.dialogs.settings_open;
                    this.input = None;
                    this.dialogs.menu = None;
                    cx.notify();
                })),
        );
        if self.project.is_some() {
            bar = bar.child(self.menu_button(
                Menu::Export,
                if compact { "Export" } else { "Export Resource" },
                "build",
                cx,
            ));
        }
        if cfg!(windows) && !window.is_fullscreen() {
            bar = bar.child(divider()).children(
                [
                    ("caption-minimise", "−", WindowControlArea::Min),
                    (
                        "caption-maximise",
                        if window.is_maximized() { "❐" } else { "□" },
                        WindowControlArea::Max,
                    ),
                    ("caption-close", "×", WindowControlArea::Close),
                ]
                .into_iter()
                .map(|(id, symbol, area)| {
                    control(id, symbol)
                        .w(px(36.))
                        .h_full()
                        .px_0()
                        .justify_center()
                        .occlude()
                        .window_control_area(area)
                }),
            );
        }
        bar
    }
}
