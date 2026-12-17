use super::*;
impl Editor {
    pub(in crate::workbench) fn inspection_panel(
        &self,
        drawer: Option<&Drawer>,
        cx: &mut Context<Self>,
    ) -> Div {
        let preview = if self.visual.is_some() {
            Some("3D")
        } else if self.textures.texture_asset.is_some() {
            Some("Textures")
        } else {
            None
        };
        let selected = match drawer {
            Some(Drawer::Validation) => "Checks",
            Some(Drawer::Changes(_)) => "Changes",
            Some(_) => "XML",
            None => preview.unwrap_or("Assets"),
        };
        let mut tabs = div()
            .flex()
            .flex_wrap()
            .items_center()
            .flex_shrink_0()
            .p_1()
            .gap_1()
            .bg(rgb(theme_color(CHROME)))
            .border_b_1()
            .border_color(rgb(theme_color(LINE)));
        for title in ["Assets", "Checks", "XML"]
            .into_iter()
            .chain(preview)
            .chain((selected == "Changes").then_some("Changes"))
        {
            tabs = tabs.child(
                bare_control(title, title)
                    .text_size(px(12.))
                    .when(selected == title, |d| {
                        d.bg(rgb(theme_color(INPUT)))
                            .text_color(rgb(theme_color(ACCENT)))
                    })
                    .hover(|d| d.bg(rgb(theme_color(HOVER))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.dialogs.drawer = match title {
                            "Assets" => {
                                this.close_assets();
                                None
                            }
                            "Checks" => Some(Drawer::Validation),
                            "XML" => Some(Drawer::SelectedXml),
                            "Changes" => return,
                            _ => None,
                        };
                        cx.notify();
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .w(px(self.panes.width[1]))
            .flex_shrink_0()
            .child(tabs)
            .child(
                div()
                    .flex()
                    .min_h_0()
                    .flex_1()
                    .child(self.inspector_content(drawer, cx)),
            )
    }

    pub(in crate::workbench) fn inspector_content(
        &self,
        drawer: Option<&Drawer>,
        cx: &mut Context<Self>,
    ) -> Div {
        let pane = div()
            .w(px(self.panes.width[1]))
            .flex_shrink_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(rgb(theme_color(SIDEBAR)))
            .border_l_1()
            .border_color(rgb(theme_color(LINE)));
        if let Some(crate::visual::Visual::Model(v)) =
            self.visual.as_ref().filter(|_| drawer.is_none())
        {
            return self.model_panel(v, cx);
        }
        if let Some(asset) = self
            .textures
            .texture_asset
            .as_ref()
            .filter(|_| drawer.is_none())
        {
            let mut list = div()
                .id("texture-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_2()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().font_family(MONO).truncate().child(asset.clone()))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(theme_color(MUTED)))
                        .child(self.status.clone()),
                );
            if !self.textures.texture_entries.is_empty() {
                let name = asset.clone();
                list = list.child(
                    button(
                        "toggle-batch",
                        "refresh",
                        if self.textures.batch_options_open {
                            "Hide batch settings"
                        } else {
                            "Batch optimisation…"
                        },
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.textures.batch_options_open = !this.textures.batch_options_open;
                        cx.notify();
                    })),
                );
                if self.textures.batch_options_open {
                    list = list.child(
                        card().p_2().child(self.texture_options(cx)).child(
                            button(
                                "optimise-all-textures",
                                "refresh",
                                "Optimise all in this file",
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    let result = this.queue_textures(name.clone(), Some(None));
                                    this.report(result, cx);
                                },
                            )),
                        ),
                    );
                }
            }
            if self.textures.texture_entries.is_empty() && self.status == "Textures ready" {
                list = list.child("This asset contains no textures.");
            }
            let asset = asset.clone();
            let count = self.textures.texture_entries.len();
            if count > 0 {
                list = list.child(
                    uniform_list(
                        "texture-cards",
                        count,
                        cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                            range
                                .filter_map(|row| {
                                    let texture = this.textures.texture_entries.get(row)?;
                                    let index = texture.index;
                                    Some(
                                        div().h(px(184.)).pb_2().child(
                                            card()
                                                .p_2()
                                                .child(
                                                    div()
                                                        .truncate()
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
                                                            texture.width,
                                                            texture.height,
                                                            texture.levels
                                                        )),
                                                )
                                                .child({
                                                    let asset = asset.clone();
                                                    button(
                                                        ("compare", index),
                                                        "refresh",
                                                        "Optimise texture…",
                                                    )
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        let result = this.preview_asset(
                                                            asset.clone(),
                                                            Some(index),
                                                        );
                                                        this.report(result, cx);
                                                    }))
                                                })
                                                .when(texture.can_generate_mips, |row| {
                                                    let full_asset = asset.clone();
                                                    let half_asset = asset.clone();
                                                    row.child(
                                                        button(
                                                            ("generate-mips", index),
                                                            "refresh",
                                                            "Generate mipmaps",
                                                        )
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                let result = this
                                                                    .queue_mip_generation(
                                                                        full_asset.clone(),
                                                                        index,
                                                                        false,
                                                                    );
                                                                this.report(result, cx);
                                                            },
                                                        )),
                                                    )
                                                    .when(
                                                        texture.width.min(texture.height) >= 16,
                                                        |row| {
                                                            row.child(
                                                                button(
                                                                    ("generate-half-mips", index),
                                                                    "refresh",
                                                                    format!(
                                                                        "Generate mips at {} × {}",
                                                                        texture.width / 2,
                                                                        texture.height / 2
                                                                    ),
                                                                )
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        let result = this
                                                                            .queue_mip_generation(
                                                                                half_asset.clone(),
                                                                                index,
                                                                                true,
                                                                            );
                                                                        this.report(result, cx);
                                                                    },
                                                                )),
                                                            )
                                                        },
                                                    )
                                                }),
                                        ),
                                    )
                                })
                                .collect::<Vec<_>>()
                        }),
                    )
                    .flex_1()
                    .min_h(px(184.)),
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
    pub(in crate::workbench) fn asset_workspace(
        &self,
        entry: &Node,
        cx: &mut Context<Self>,
    ) -> Div {
        let (_, project) = self.project.as_ref().unwrap();
        let assets = if self.selection.components {
            project
                .components
                .get(self.selection.selected)
                .map(|entry| entry.assets.as_slice())
        } else {
            project
                .weapons
                .get(self.selection.selected)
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
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(MONO)
                                    .text_size(px(12.))
                                    .child(asset.clone()),
                            )
                            .child(if missing {
                                badge("Missing .ytd", 0xd97706)
                            } else {
                                badge("Linked", 0x22a864)
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap_1()
                            .when(asset.to_ascii_lowercase().ends_with(".ydr"), |row| {
                                let asset = asset.clone();
                                row.child(
                                    bare_control(("preview-model", index), "3D")
                                        .hover(|d| d.bg(rgb(theme_color(INPUT))))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let result = this.preview_asset(asset.clone(), None);
                                            this.report(result, cx);
                                        })),
                                )
                            })
                            .child({
                                let asset_name = asset.clone();
                                bare_control(("inspect-textures", index), "Textures…")
                                    .hover(|d| d.bg(rgb(theme_color(INPUT))))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let result = this.queue_textures(asset_name.clone(), None);
                                        this.report(result, cx);
                                    }))
                            })
                            .child(
                                bare_control(("replace-asset", index), "Replace…")
                                    .hover(|d| d.bg(rgb(theme_color(INPUT))))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let result = this.replace_project_asset(name.clone());
                                        this.report(result, cx);
                                    })),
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
        let mut names = std::collections::HashSet::new();
        let mut by_bone = std::collections::HashMap::<String, Vec<&str>>::new();
        for component in &project.components {
            let name = component.info.field("Name");
            names.insert(name.to_ascii_lowercase());
            if !name.is_empty() {
                by_bone
                    .entry(
                        component
                            .info
                            .field("WeaponAttachBone")
                            .to_ascii_lowercase(),
                    )
                    .or_default()
                    .push(name);
            }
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
                let bone = point.field("AttachBone");
                let bone_components = by_bone
                    .get(&bone.to_ascii_lowercase())
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                for (component_index, component) in entries.children.iter().enumerate() {
                    let name = component.field("Name");
                    let attachment_key = (point_index, component_index);
                    let compatible: Vec<_> = bone_components
                        .iter()
                        .copied()
                        .filter(|candidate| !candidate.eq_ignore_ascii_case(name))
                        .collect();
                    let name_index = component
                        .children
                        .iter()
                        .position(|child| child.tag == "Name");
                    let linked = names.contains(&name.to_ascii_lowercase());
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
                                            this.dialogs.attachment_picker =
                                                if this.dialogs.attachment_picker
                                                    == Some(attachment_key)
                                                {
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
                    if let Some(name_index) = name_index
                        .filter(|_| self.dialogs.attachment_picker == Some(attachment_key))
                    {
                        let options = compatible.iter().enumerate().map(|(index, candidate)| {
                            let candidate = candidate.to_string();
                            button(("attachment-choice", index), "mesh", candidate.clone())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.dialogs.attachment_picker = None;
                                    let result = this.apply_field(
                                        &[
                                            point_root,
                                            point_index,
                                            list_index,
                                            component_index,
                                            name_index,
                                        ],
                                        None,
                                        &candidate,
                                    );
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
