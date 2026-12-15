use super::*;
impl Editor {
    pub(super) fn preflight(&self, cx: &mut Context<Self>) -> Div {
        let bytes = self.summary.bytes + self.files.values().map(|s| s.len() as u64).sum::<u64>();
        let files = self.files.len() + self.summary.files;
        let mut panel = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(heading("Pre-export checks"))
            .child(format!(
                "{files} core files including {} assets · {} before optional files and compression",
                self.summary.files,
                display_size(bytes)
            ))
            .child(if self.files.is_empty() {
                "Check metadata before exporting"
            } else {
                "✓ Metadata compiled"
            })
            .child(if self.summary.issues.is_empty() {
                "✓ No missing or duplicate project assets detected"
            } else {
                "Review asset checks below"
            });
        if !self.diagnostics.is_empty() {
            panel = panel.child(
                control(
                    "preflight",
                    format!("Review {} validation issues", self.diagnostics.len()),
                )
                .on_click(cx.listener(|e, _, _, cx| {
                    e.dialogs.menu = None;
                    e.dialogs.drawer = None;
                    e.show(Drawer::Validation);
                    cx.notify();
                })),
            );
        }
        if let Some(progress) = self.progress.clone() {
            let (done, total) = progress.counts();
            return panel.child(
                control(
                    "cancel-export",
                    format!("Cancel export   {done} / {total} files"),
                )
                .on_click(move |_, _, _| progress.cancel()),
            );
        }
        if !self.preferences.profiles.is_empty() {
            panel = panel.child(heading("Recent export profiles"));
        }
        for (id, profile) in self.preferences.profiles.iter().cloned().enumerate() {
            let path = profile.path.clone();
            let zip = profile.zip;
            let mut row = div().flex().gap_1().child(
                control(("profile", id), format!("Use {}", display_path(&path)))
                    .truncate()
                    .flex_1()
                    .on_click(cx.listener(move |e, _, _, cx| {
                        if e.busy {
                            return;
                        }
                        e.export_options.spawn_names = profile.names;
                        e.export_options.ox_inventory = profile.inventory;
                        let path = profile.path.clone();
                        let result = e.pick(
                            move || {
                                let mut dialog = rfd::FileDialog::new().set_file_name(
                                    path.file_name().unwrap_or_default().to_string_lossy(),
                                );
                                if let Some(dir) = path.parent() {
                                    dialog = dialog.set_directory(dir);
                                }
                                dialog.save_file()
                            },
                            move |e, p| e.queue_export(p, zip),
                        );
                        e.report(result, cx);
                    })),
            );
            if !zip {
                row = row.child(control(("update", id), "Update…").on_click(cx.listener(
                    move |e, _, _, cx| {
                        if e.busy {
                            return;
                        }
                        let result = e.confirm_update(path.clone());
                        e.report(result, cx);
                    },
                )));
            }
            panel = panel.child(row);
        }
        panel
    }

    pub(super) fn inventory_export_fields(&self, cx: &mut Context<Self>) -> Div {
        let panel = div()
            .p_4()
            .rounded_lg()
            .bg(rgb(theme_color(SIDEBAR)))
            .flex()
            .flex_col()
            .gap_2()
            .child(heading("OX_INVENTORY ITEMS"))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(theme_color(MUTED)))
                    .child("Click a label or weight to edit it. Weight is in grams."),
            );
        let Some((_, project)) = &self.project else {
            return panel;
        };
        panel.children(
            project
                .weapons
                .iter()
                .filter(|weapon| !weapon.patch)
                .enumerate()
                .map(|(index, weapon)| {
                    let id = weapon.info.field("Name");
                    let item = self
                        .export_options
                        .inventory_items
                        .get(id)
                        .cloned()
                        .unwrap_or_else(|| weapon.inventory_item());
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_color(rgb(theme_color(MUTED)))
                                .font_family(MONO)
                                .child(id.to_owned())
                                .when_some(weapon.inventory_ammo(), |label, ammo| {
                                    label.child(format!("  -  {ammo}"))
                                }),
                        )
                        .child(div().flex().gap_2().children(
                            [(false, item.label), (true, item.weight.to_string())].map(
                                |(weight, original)| {
                                    div()
                                        .flex()
                                        .items_center()
                                        .px_2()
                                        .gap_1()
                                        .h(px(34.))
                                        .bg(rgb(theme_color(INPUT)))
                                        .when(weight, |d| d.w(px(110.)))
                                        .when(!weight, |d| d.flex_1().min_w_0())
                                        .child(self.text_input(
                                            (
                                                if weight {
                                                    "inventory-weight"
                                                } else {
                                                    "inventory-label"
                                                },
                                                index,
                                            ),
                                            Target::Inventory(id.to_owned(), weight),
                                            original,
                                            "",
                                            cx,
                                        ))
                                        .when(weight, |d| d.child("g"))
                                },
                            ),
                        ))
                }),
        )
    }

    pub(super) fn export_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id("export-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x00000085))
            .flex()
            .items_center()
            .justify_center()
            .p_4()
            .child(
                div()
                    .w_full()
                    .max_w(px(680.))
                    .max_h((window.viewport_size().height - px(32.)).max(px(120.)))
                    .flex()
                    .flex_col()
                    .rounded_lg()
                    .bg(rgb(theme_color(CANVAS)))
                    .child(
                        div().flex().justify_end().px_4().pt_3().child(
                            control("close-export-dialog", "")
                                .size(px(30.))
                                .px_0()
                                .justify_center()
                                .child(icon("close").text_color(rgb(theme_color(FG))))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.dialogs.menu = None;
                                    cx.notify();
                                })),
                        ),
                    )
                    .child(
                        div()
                            .id("export-dialog-scroll")
                            .track_scroll(&self.navigation.scroll[2])
                            .min_h_0()
                            .overflow_y_scroll()
                            .px_6()
                            .pb_6()
                            .children(self.menu_panel(cx)),
                    ),
            )
    }

    pub(super) fn export_result_panel(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (path, guide) = self.dialogs.finished_export.as_ref()?;
        let guide_open = self.dialogs.menu == Some(Menu::ExportGuide);
        let folder = if path.is_dir() {
            path.clone()
        } else {
            path.parent()
                .filter(|path| !path.as_os_str().is_empty())
                .unwrap_or(std::path::Path::new("."))
                .to_owned()
        };
        let panel = div()
            .p_2()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if guide_open {
                        "Install guide"
                    } else {
                        "Export complete"
                    }),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(theme_color(MUTED)))
                    .child(display_path(path)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(
                        control("open-export-folder", "Open folder").on_click(cx.listener(
                            move |this, _, _, cx| {
                                let result = Self::open_folder(&folder);
                                this.report(result, cx);
                            },
                        )),
                    )
                    .child(
                        control(
                            "view-export-guide",
                            if guide_open {
                                "Back"
                            } else {
                                "View install guide"
                            },
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.dialogs.menu = Some(if guide_open {
                                Menu::ExportFinished
                            } else {
                                Menu::ExportGuide
                            });
                            cx.notify();
                        })),
                    )
                    .when(guide.inventory_entries.is_some(), |row| {
                        row.child(
                            control("copy-export-inventory", "Copy ox_inventory entries").on_click(
                                cx.listener(|this, _, _, cx| {
                                    if let Some(entries) = this
                                        .dialogs
                                        .finished_export
                                        .as_ref()
                                        .and_then(|(_, guide)| guide.inventory_entries.as_ref())
                                    {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            entries.clone(),
                                        ));
                                        this.status = "Copied ox_inventory entries".into();
                                        cx.notify();
                                    }
                                }),
                            ),
                        )
                    }),
            );
        Some(panel.when(guide_open, |panel| {
            panel.child(
                div()
                    .id("export-install-guide")
                    .max_h(px(360.))
                    .overflow_y_scroll()
                    .bg(rgb(theme_color(INPUT)))
                    .rounded_md()
                    .p_2()
                    .children(
                        guide
                            .instructions
                            .lines()
                            .filter(|line| !line.starts_with("```"))
                            .map(|line| {
                                div()
                                    .min_h(px(10.))
                                    .child(line.trim_start_matches('#').trim_start().to_owned())
                            }),
                    ),
            )
        }))
    }
}
