use super::*;

enum EntryClick {
    Select,
    Toggle,
    Context,
}

impl SelectionState {
    fn entry_click_target(
        &mut self,
        clicked: (bool, usize),
        click: EntryClick,
        input_pending: bool,
    ) -> Option<(bool, usize)> {
        // GPUI can deliver mouse-up even when a rejected edit stopped mouse-down.
        if input_pending {
            return None;
        }
        let active = (self.components, self.selected);
        let selected = &mut self.selected_entries;
        match click {
            EntryClick::Toggle => {
                if selected.is_empty() {
                    selected.insert(active);
                }
                if selected.len() > 1 && selected.remove(&clicked) {
                    return if selected.contains(&active) {
                        Some(active)
                    } else {
                        selected.first().copied()
                    };
                }
            }
            EntryClick::Context if selected.contains(&clicked) => return Some(clicked),
            EntryClick::Select | EntryClick::Context => selected.clear(),
        }
        selected.insert(clicked);
        Some(clicked)
    }
}

fn entry_row_id(components: bool, index: usize, row: usize) -> ElementId {
    if components {
        // A shared component can appear under several expanded weapons.
        format!("component-{index}-{row}").into()
    } else {
        ("weapon", index).into()
    }
}

fn entry_matches(info: &Node, assets: &[String], query: &str) -> bool {
    query.is_empty()
        || node_matches(info, query)
        || assets
            .iter()
            .any(|name| contains_ascii_ignore_case(name, query))
}

impl Editor {
    fn select_sidebar_entry(&mut self, clicked: (bool, usize), click: EntryClick) -> bool {
        let Some((components, index)) =
            self.selection
                .entry_click_target(clicked, click, self.input.is_some())
        else {
            return false;
        };
        self.select_entry(components, index);
        self.preview = None;
        true
    }

    pub(crate) fn navigate_sidebar(&mut self, key: &str) {
        let Some((_, project)) = &self.project else {
            return;
        };
        let rows = self.sidebar_rows(project, &self.files);
        let mut entries = rows
            .iter()
            .enumerate()
            .filter_map(|(row, item)| match item {
                SidebarRow::Entry(index, false, ..) => Some((row, *index)),
                _ => None,
            });
        let current = entries
            .clone()
            .find(|(_, id)| !self.selection.components && *id == self.selection.selected);
        let next = match (key, current) {
            ("up", Some((r, _))) => entries.rev().find(|(row, _)| *row < r),
            ("down", Some((r, _))) => entries.find(|(row, _)| *row > r),
            ("up", None) => entries.next_back(),
            _ => entries.next(),
        };
        if let Some((row, index)) = next {
            self.selection.selected_entries.clear();
            self.selection.selected_entries.insert((false, index));
            self.select_entry(false, index);
            self.selection
                .weapon_scroll
                .scroll_to_item(row, ScrollStrategy::Center);
        }
    }

    pub(super) fn sidebar_rows(
        &self,
        project: &WeaponPackProject,
        files: &std::collections::BTreeMap<String, String>,
    ) -> std::sync::Arc<Vec<SidebarRow>> {
        let raw_query = self.selection.weapon_filter.trim();
        if let Some((cached, rows)) = self.render_cache.sidebar.borrow().as_ref()
            && cached.advanced == self.advanced
            && cached.collapsed == self.selection.collapsed_weapons
            && cached.branches == self.selection.collapsed_weapon_nodes
            && cached.query.eq_ignore_ascii_case(raw_query)
        {
            return rows.clone();
        }
        let key = SidebarKey {
            query: raw_query.to_ascii_lowercase(),
            advanced: self.advanced,
            collapsed: self.selection.collapsed_weapons,
            branches: self.selection.collapsed_weapon_nodes.clone(),
        };
        let rows = std::sync::Arc::new(key.rows(project, files));
        self.render_cache.sidebar.replace(Some((key, rows.clone())));
        rows
    }
}

impl SidebarKey {
    fn rows(
        &self,
        project: &WeaponPackProject,
        files: &std::collections::BTreeMap<String, String>,
    ) -> Vec<SidebarRow> {
        let mut items = Vec::new();
        let query = self.query.as_str();
        let mut matching_weapons = 0;
        for (patch, heading) in [(false, "ADD-ON WEAPONS"), (true, "BASE OVERRIDES")] {
            let weapons: Vec<_> = project
                .weapons
                .iter()
                .enumerate()
                .filter(|(_, entry)| {
                    entry.patch == patch && entry_matches(&entry.info, &entry.assets, query)
                })
                .collect();
            matching_weapons += weapons.len();
            items.push(SidebarRow::WeaponGroup(patch, heading));
            if self.collapsed[usize::from(patch)] && query.is_empty() {
                continue;
            }
            let mut by_folder = std::collections::BTreeMap::<_, Vec<_>>::new();
            let mut by_class = std::collections::BTreeMap::<_, Vec<_>>::new();
            for (index, entry) in weapons {
                let folder = entry.sidebar_folder.filter(|&id| {
                    project
                        .weapon_folders
                        .get(id)
                        .is_some_and(|folder| folder.patch == patch)
                });
                if let Some(folder) = folder {
                    by_folder.entry(folder).or_default().push((index, entry));
                } else {
                    by_class
                        .entry(sidebar_class(entry))
                        .or_default()
                        .push((index, entry));
                }
            }
            let mut folders_by_class = std::collections::BTreeMap::<_, Vec<_>>::new();
            for (id, folder) in project.weapon_folders.iter().enumerate() {
                if folder.patch == patch && (query.is_empty() || by_folder.contains_key(&id)) {
                    folders_by_class
                        .entry(folder.class)
                        .or_default()
                        .push((id, folder));
                }
            }
            for class in std::iter::once(None).chain(Archetype::ALL.into_iter().map(Some)) {
                let folders = folders_by_class.remove(&class).unwrap_or_default();
                let unfiled = class
                    .and_then(|class| by_class.remove(&class))
                    .unwrap_or_default();
                if let Some(class) = class {
                    if unfiled.is_empty() && folders.is_empty() {
                        continue;
                    }
                    let branch = WeaponBranch::Class(patch, class);
                    items.push(SidebarRow::Branch(branch, class.label().into(), 16.));
                    if query.is_empty() && self.branches.contains(&branch) {
                        continue;
                    }
                }
                for (id, folder) in folders {
                    let branch = WeaponBranch::Folder(id);
                    let indent = if class.is_some() { 28. } else { 16. };
                    items.push(SidebarRow::Branch(branch, folder.name.clone(), indent));
                    if query.is_empty() && self.branches.contains(&branch) {
                        continue;
                    }
                    items.extend(by_folder.remove(&id).into_iter().flatten().map(
                        |(index, entry)| {
                            SidebarRow::Entry(
                                index,
                                false,
                                entry.info.field("Name").into(),
                                indent + 12.,
                            )
                        },
                    ));
                }
                items.extend(unfiled.into_iter().map(|(index, entry)| {
                    SidebarRow::Entry(index, false, entry.info.field("Name").into(), 28.)
                }));
            }
        }
        if !query.is_empty() && matching_weapons == 0 {
            items.push(SidebarRow::Header("NO MATCHING WEAPONS"));
        }
        if !project.components.is_empty() {
            items.push(SidebarRow::Header("COMPONENTS"));
            let mut by_name = std::collections::HashMap::<_, Vec<_>>::new();
            for (index, entry) in project.components.iter().enumerate() {
                by_name
                    .entry(entry.info.field("Name").to_ascii_uppercase())
                    .or_default()
                    .push(index);
            }
            let mut grouped = std::collections::BTreeMap::<_, Vec<_>>::new();
            let mut linked = std::collections::BTreeSet::new();
            for (index, weapon) in project.weapons.iter().enumerate() {
                let mut components = std::collections::BTreeSet::new();
                if let Some(points) = weapon.info.child("AttachPoints") {
                    for point in &points.children {
                        if let Some(entries) = point.child("Components") {
                            for entry in &entries.children {
                                let name = entry.field("Name");
                                if !name.is_empty()
                                    && let Some(indices) = by_name.get(&name.to_ascii_uppercase())
                                {
                                    components.extend(indices.iter().copied());
                                }
                            }
                        }
                    }
                }
                linked.extend(components.iter().copied());
                if !components.is_empty()
                    && (query.is_empty()
                        || node_matches(&weapon.info, query)
                        || components.iter().any(|&id| {
                            let entry = &project.components[id];
                            entry_matches(&entry.info, &entry.assets, query)
                        }))
                {
                    grouped
                        .entry(sidebar_class(weapon))
                        .or_default()
                        .push((index, components));
                }
            }
            for (class, weapons) in grouped {
                let branch = WeaponBranch::ComponentClass(class);
                items.push(SidebarRow::Branch(branch, class.label().into(), 10.));
                if query.is_empty() && self.branches.contains(&branch) {
                    continue;
                }
                for (index, components) in weapons {
                    let branch = WeaponBranch::ComponentWeapon(index);
                    items.push(SidebarRow::Branch(
                        branch,
                        project.weapons[index].info.field("Name").into(),
                        20.,
                    ));
                    if query.is_empty() && self.branches.contains(&branch) {
                        continue;
                    }
                    items.extend(components.into_iter().map(|id| {
                        SidebarRow::Entry(
                            id,
                            true,
                            project.components[id].info.field("Name").into(),
                            30.,
                        )
                    }));
                }
            }
            let unlinked: Vec<_> = project
                .components
                .iter()
                .enumerate()
                .filter(|(id, entry)| {
                    !linked.contains(id) && entry_matches(&entry.info, &entry.assets, query)
                })
                .collect();
            if !unlinked.is_empty() {
                let branch = WeaponBranch::UnlinkedComponents;
                items.push(SidebarRow::Branch(
                    branch,
                    "Unlinked components".into(),
                    10.,
                ));
                if !query.is_empty() || !self.branches.contains(&branch) {
                    items.extend(unlinked.into_iter().map(|(id, entry)| {
                        SidebarRow::Entry(id, true, entry.info.field("Name").into(), 20.)
                    }));
                }
            }
        }
        if self.advanced || !query.is_empty() {
            items.push(SidebarRow::Header("RESOURCE FILES"));
            let search = (!query.is_empty())
                .then(|| {
                    regex::bytes::RegexBuilder::new(&regex::escape(query))
                        .unicode(false)
                        .case_insensitive(true)
                        .build()
                        .ok()
                })
                .flatten();
            items.extend(
                files
                    .iter()
                    .filter(|(k, v)| {
                        query.is_empty()
                            || contains_ascii_ignore_case(k, query)
                            || search.as_ref().map_or_else(
                                || contains_ascii_ignore_case(v, query),
                                |pattern| pattern.is_match(v.as_bytes()),
                            )
                    })
                    .map(|(k, _)| SidebarRow::File(k.clone())),
            );
            if !project.assets.is_empty() {
                items.push(SidebarRow::Header("STREAM"));
                items.extend(
                    project
                        .assets
                        .iter()
                        .filter(|n| query.is_empty() || contains_ascii_ignore_case(n, query))
                        .cloned()
                        .map(SidebarRow::Asset),
                );
            }
        }
        items
    }
}

impl Editor {
    pub(super) fn sidebar(
        &self,
        project: &WeaponPackProject,
        files: &std::collections::BTreeMap<String, String>,
        cx: &mut Context<Self>,
    ) -> Div {
        let items = self.sidebar_rows(project, files);
        let row_count = items.len();
        let rows = uniform_list(
            "tree",
            items.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|index| {
                        let row = match &items[index] {
                            SidebarRow::Header(label) => {
                                div().px_2().child(heading(label)).into_any_element()
                            }
                            SidebarRow::WeaponGroup(patch, title) => {
                                let slot = usize::from(*patch);
                                let collapsed = this.selection.collapsed_weapons[slot]
                                    && this.selection.weapon_filter.trim().is_empty();
                                div()
                                    .flex()
                                    .items_center()
                                    .w_full()
                                    .child(
                                        control(
                                            ("weapon-group", slot),
                                            format!(
                                                "{} {title}",
                                                if collapsed { "▸" } else { "▾" }
                                            ),
                                        )
                                        .text_size(px(11.))
                                        .text_color(rgb(theme_color(MUTED)))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.selection.collapsed_weapons[slot] =
                                                !this.selection.collapsed_weapons[slot];
                                            cx.notify();
                                        }))
                                        .on_mouse_up(
                                            MouseButton::Right,
                                            cx.listener(
                                                move |this, event: &MouseUpEvent, window, cx| {
                                                    this.begin_sidebar_folder(
                                                        slot != 0,
                                                        None,
                                                        event.position,
                                                        window,
                                                        cx,
                                                    );
                                                },
                                            ),
                                        )
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden(),
                                    )
                                    .child(
                                        bare_control(("add-folder", slot), "+ Folder")
                                            .text_size(px(11.))
                                            .hover(|b| b.bg(rgb(theme_color(HOVER))))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.begin_sidebar_folder(
                                                    slot != 0,
                                                    None,
                                                    window.mouse_position(),
                                                    window,
                                                    cx,
                                                );
                                            })),
                                    )
                                    .into_any_element()
                            }
                            SidebarRow::Branch(branch, title, indent) => {
                                let branch = *branch;
                                let collapsed =
                                    this.selection.collapsed_weapon_nodes.contains(&branch)
                                        && this.selection.weapon_filter.trim().is_empty();
                                let row = bare_control(("weapon-branch", index), "")
                                    .w_full()
                                    .h(px(28.))
                                    .pl(px(*indent))
                                    .gap_1()
                                    .child(if collapsed { "▸" } else { "▾" })
                                    .child(icon(match branch {
                                        WeaponBranch::Class(_, class)
                                        | WeaponBranch::ComponentClass(class) => {
                                            archetype_icon(class)
                                        }
                                        WeaponBranch::ComponentWeapon(_) => "weapon",
                                        WeaponBranch::UnlinkedComponents => "mesh",
                                        WeaponBranch::Folder(_) => "folder",
                                    }))
                                    .child(div().truncate().child(title.clone()))
                                    .hover(|row| row.bg(rgb(theme_color(HOVER))))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if !this.selection.collapsed_weapon_nodes.remove(&branch) {
                                            this.selection.collapsed_weapon_nodes.insert(branch);
                                        }
                                        cx.notify();
                                    }));
                                match branch {
                                    WeaponBranch::Class(patch, class) => row.on_mouse_up(
                                        MouseButton::Right,
                                        cx.listener(
                                            move |this, event: &MouseUpEvent, window, cx| {
                                                this.begin_sidebar_folder(
                                                    patch,
                                                    Some(class),
                                                    event.position,
                                                    window,
                                                    cx,
                                                );
                                            },
                                        ),
                                    ),
                                    WeaponBranch::Folder(folder) => row
                                        .drag_over::<WeaponDrag>(|row, _, _, _| {
                                            row.bg(rgb(theme_color(INPUT)))
                                                .text_color(rgb(theme_color(ACCENT)))
                                        })
                                        .on_drop(cx.listener(
                                            move |this, drag: &WeaponDrag, _, cx| {
                                                let result = this.organise_weapon_from(
                                                    drag.index,
                                                    None,
                                                    Some(folder),
                                                );
                                                this.report(result, cx);
                                            },
                                        )),
                                    _ => row,
                                }
                                .into_any_element()
                            }
                            SidebarRow::Entry(entry, components, name, indent) => this
                                .entry_row(*entry, *components, index, name, cx)
                                .pl(px(*indent))
                                .into_any_element(),
                            SidebarRow::File(name) => {
                                let file = name.clone();
                                bare_control(("file", index), "")
                                    .gap_2()
                                    .child(icon("file"))
                                    .child(name.clone())
                                    .hover(|row| row.bg(rgb(theme_color(HOVER))))
                                    .font_family(MONO)
                                    .text_size(px(11.))
                                    .when(
                                        this.dialogs.drawer.as_ref()
                                            == Some(&Drawer::File(name.clone())),
                                        |row| row.bg(rgb(theme_color(HOVER))),
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.show(Drawer::File(file.clone()));
                                        cx.notify();
                                    }))
                                    .into_any_element()
                            }
                            SidebarRow::Asset(name) => div()
                                .px_2()
                                .truncate()
                                .font_family(MONO)
                                .text_size(px(11.))
                                .text_color(rgb(theme_color(MUTED)))
                                .child(div().flex().gap_2().child(icon("mesh")).child(name.clone()))
                                .into_any_element(),
                        };
                        div()
                            .w_full()
                            .h(px(34.))
                            .px_1()
                            .flex()
                            .flex_col()
                            .justify_center()
                            .child(row)
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.selection.weapon_scroll)
        .flex_1()
        .min_h_0();
        let mut asset_tools = div().flex().flex_wrap().gap_1();
        let models = project
            .assets
            .iter()
            .filter(|name| {
                std::path::Path::new(name)
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("ydr"))
            })
            .count();
        let textures = project.assets.len() - models;
        if !project.assets.is_empty() {
            asset_tools =
                asset_tools.child(Self::action("↗ Asset folder", Self::open_asset_folder, cx));
        }
        div()
            .w(px(self.panes.width[0]))
            .flex_shrink_0()
            .bg(rgb(theme_color(SIDEBAR)))
            .border_r_1()
            .border_color(rgb(theme_color(LINE)))
            .flex()
            .flex_col()
            .min_h_0()
            .child(
                div()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(rgb(theme_color(LINE)))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .child(heading("PROJECT"))
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(rgb(theme_color(MUTED)))
                                    .child(format!("{models} .ydr / {textures} .ytd")),
                            ),
                    )
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(project.name.clone()),
                    )
                    .child(
                        div()
                            .mt_2()
                            .flex()
                            .gap_1()
                            .flex_wrap()
                            .when(self.weapon_draft.is_none(), |d| {
                                d.child(
                                    Self::action("Add Weapon", Self::start_weapon_draft, cx)
                                        .w_full()
                                        .justify_center(),
                                )
                            })
                            .when(self.weapon_draft.is_some(), |d| {
                                d.child(
                                    div()
                                        .w_full()
                                        .py_2()
                                        .text_color(rgb(theme_color(ACCENT)))
                                        .child("Draft in progress"),
                                )
                            })
                            .child(Self::action("＋ Metadata", Self::add_metadata, cx))
                            .child(Self::action("＋ Assets", Self::add_assets, cx)),
                    ),
            )
            .when(!project.assets.is_empty(), |sidebar| {
                sidebar.child(
                    asset_tools
                        .px_3()
                        .border_b_1()
                        .border_color(rgb(theme_color(LINE))),
                )
            })
            .child(
                div().px_3().py_2().child(
                    div()
                        .id("weapon-filter")
                        .px_2()
                        .h(px(32.))
                        .flex()
                        .items_center()
                        .border_1()
                        .border_color(rgb(theme_color(LINE)))
                        .gap_2()
                        .child(icon("search"))
                        .child(self.text_input(
                            "search-text",
                            Target::Filter,
                            self.selection.weapon_filter.clone(),
                            "Search project…",
                            cx,
                        ))
                        .when(self.selection.weapon_filter.is_empty(), |field| {
                            field.child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(rgb(theme_color(MUTED)))
                                    .child(format!("{SHORTCUT_KEY}+F")),
                            )
                        })
                        .when(!self.selection.weapon_filter.is_empty(), |field| {
                            field.child(control("clear-filter", "×").on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.selection.weapon_filter.clear();
                                    this.selection
                                        .weapon_scroll
                                        .scroll_to_item(0, ScrollStrategy::Top);
                                    this.search_input(window, cx);
                                },
                            )))
                        }),
                ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .pb_2()
                    .child(rows)
                    .child(sidebar_scrollbar(
                        row_count,
                        self.selection.weapon_scroll.clone(),
                    )),
            )
    }

    pub(super) fn copy_entry_values(&mut self, hashes: bool, cx: &mut Context<Self>) {
        let Some((_, project)) = &self.project else {
            return;
        };
        let mut selected = self.selection.selected_entries.clone();
        if selected.is_empty() {
            selected.insert((self.selection.components, self.selection.selected));
        }
        let values: Vec<_> = selected
            .into_iter()
            .filter_map(|(component, index)| {
                let node = if component {
                    &project.components.get(index)?.info
                } else {
                    &project.weapons.get(index)?.info
                };
                let name = node.field("Name");
                Some(if hashes {
                    format!("0x{:08X}", vweapons_core::hash_name(name))
                } else {
                    name.to_owned()
                })
            })
            .collect();
        if !values.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(values.join("\n")));
            self.status = format!(
                "Copied {} {}",
                values.len(),
                if hashes { "game hashes" } else { "game IDs" }
            );
        }
        self.dialogs.entry_menu = None;
        cx.notify();
    }

    pub(super) fn begin_sidebar_folder(
        &mut self,
        patch: bool,
        class: Option<Archetype>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.input.is_some() {
            return;
        }
        self.dialogs.menu = None;
        self.dialogs.entry_menu = Some(position);
        self.dialogs.organise_menu = Some(OrganiseMenu::NewFolder {
            patch,
            class,
            name: String::new(),
        });
        self.begin_input(Target::Folder, String::new());
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn create_sidebar_folder(&mut self) -> Result<()> {
        ensure!(
            !self.busy && !self.transferring,
            "Wait for the current project operation"
        );
        let Some(OrganiseMenu::NewFolder {
            patch, class, name, ..
        }) = &self.dialogs.organise_menu
        else {
            return Ok(());
        };
        let name = name.trim();
        ensure!(
            !name.is_empty() && name.chars().count() <= 60,
            "Enter a folder name of 1 to 60 characters"
        );
        let (_, project) = self.project.as_mut().context("Open a project first")?;
        ensure!(
            !project
                .weapon_folders
                .iter()
                .any(|folder| folder.patch == *patch
                    && folder.class == *class
                    && folder.name.eq_ignore_ascii_case(name)),
            "A folder with that name already exists here"
        );
        project.weapon_folders.push(vweapons_core::WeaponFolder {
            name: name.into(),
            patch: *patch,
            class: *class,
        });
        self.selection.collapsed_weapons[usize::from(*patch)] = false;
        if let Some(class) = class {
            self.selection
                .collapsed_weapon_nodes
                .remove(&WeaponBranch::Class(*patch, *class));
        }
        self.dialogs.entry_menu = None;
        self.dialogs.organise_menu = None;
        self.render_cache.clear();
        self.save()
    }

    pub(super) fn organise_weapon(
        &mut self,
        change_class: Option<Option<Archetype>>,
        folder: Option<usize>,
    ) -> Result<()> {
        self.organise_weapon_from(self.selection.selected, change_class, folder)
    }

    pub(super) fn organise_weapon_from(
        &mut self,
        source: usize,
        change_class: Option<Option<Archetype>>,
        folder: Option<usize>,
    ) -> Result<()> {
        ensure!(
            !self.busy && !self.transferring,
            "Wait for the current project operation"
        );
        let (_, project) = self.project.as_mut().context("Open a project first")?;
        let patch = project
            .weapons
            .get(source)
            .context("Select a weapon first")?
            .patch;
        if let Some(folder) = folder {
            let target = project
                .weapon_folders
                .get(folder)
                .context("Folder no longer exists")?;
            ensure!(
                target.patch == patch,
                "Drop weapons into a folder in the same top-level group"
            );
        }
        let move_selection = self.selection.selected_entries.contains(&(false, source));
        let project: &mut WeaponPackProject = project;
        for (index, weapon) in project.weapons.iter_mut().enumerate() {
            if weapon.patch != patch
                || (index != source
                    && !(move_selection
                        && self.selection.selected_entries.contains(&(false, index))))
            {
                continue;
            }
            if let Some(class) = change_class {
                weapon.sidebar_class = class;
                if weapon
                    .sidebar_folder
                    .and_then(|id| project.weapon_folders.get(id))
                    .and_then(|folder| folder.class)
                    .is_some_and(|class| class != sidebar_class(weapon))
                {
                    weapon.sidebar_folder = None;
                }
            } else {
                weapon.sidebar_folder = folder;
                if let Some(class) = folder
                    .and_then(|id| project.weapon_folders.get(id))
                    .and_then(|folder| folder.class)
                {
                    weapon.sidebar_class = Some(class);
                }
            }
            self.selection.collapsed_weapons[usize::from(patch)] = false;
            self.selection
                .collapsed_weapon_nodes
                .remove(&WeaponBranch::Class(patch, sidebar_class(weapon)));
            if let Some(id) = weapon.sidebar_folder {
                self.selection
                    .collapsed_weapon_nodes
                    .remove(&WeaponBranch::Folder(id));
            }
        }
        self.dialogs.entry_menu = None;
        self.dialogs.organise_menu = None;
        self.render_cache.clear();
        self.save()
    }

    pub(super) fn organisation_panel(&self, menu: &OrganiseMenu, cx: &mut Context<Self>) -> Div {
        let panel = div()
            .w(px(250.))
            .p_2()
            .bg(rgb(theme_color(SIDEBAR)))
            .border_1()
            .border_color(rgb(theme_color(LINE)))
            .rounded_lg();
        let Some((_, project)) = &self.project else {
            return panel;
        };
        match menu {
            OrganiseMenu::Class => {
                let current = project
                    .weapons
                    .get(self.selection.selected)
                    .and_then(|entry| entry.sidebar_class);
                panel.child(heading("SIDEBAR CLASS")).children(
                    std::iter::once(None)
                        .chain(Archetype::ALL.into_iter().map(Some))
                        .enumerate()
                        .map(|(id, class)| {
                            control(
                                ("choose-class", id),
                                format!(
                                    "{}{}",
                                    if class == current { "✓ " } else { "" },
                                    class.map_or("Automatic", Archetype::label)
                                ),
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    let result = this.organise_weapon(Some(class), None);
                                    this.report(result, cx);
                                },
                            ))
                        }),
                )
            }
            OrganiseMenu::Move => {
                let Some(entry) = project.weapons.get(self.selection.selected) else {
                    return panel;
                };
                let patch = entry.patch;
                panel
                    .child(heading("MOVE TO FOLDER"))
                    .child(
                        control("remove-folder", "No folder (show in class)").on_click(
                            cx.listener(|this, _, _, cx| {
                                let result = this.organise_weapon(None, None);
                                this.report(result, cx);
                            }),
                        ),
                    )
                    .child(
                        div()
                            .id("weapon-folder-list")
                            .max_h(px(260.))
                            .overflow_y_scroll()
                            .children(
                                project
                                    .weapon_folders
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, folder)| folder.patch == patch)
                                    .map(|(id, folder)| {
                                        control(
                                            ("choose-folder", id),
                                            folder.class.map_or_else(
                                                || folder.name.clone(),
                                                |class| {
                                                    format!("{} / {}", class.label(), folder.name)
                                                },
                                            ),
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                let result = this.organise_weapon(None, Some(id));
                                                this.report(result, cx);
                                            }),
                                        )
                                    }),
                            ),
                    )
            }
            OrganiseMenu::NewFolder { name, class, .. } => panel
                .child(heading("NEW FOLDER"))
                .child(
                    div()
                        .pt_2()
                        .child(class.map_or("Folder at group level", Archetype::label)),
                )
                .child(
                    div()
                        .my_2()
                        .px_2()
                        .flex()
                        .rounded_md()
                        .bg(rgb(theme_color(INPUT)))
                        .child(self.text_input(
                            "weapon-folder-name",
                            Target::Folder,
                            name.clone(),
                            "Type a folder name",
                            cx,
                        )),
                )
                .child(
                    control("create-weapon-folder", "Create folder").on_click(cx.listener(
                        |this, _, _, cx| {
                            let result = this.create_sidebar_folder();
                            this.report(result, cx);
                        },
                    )),
                ),
        }
    }

    pub(super) fn entry_context_menu(
        &self,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let popup = |menu: Stateful<Div>| {
            deferred(
                anchored()
                    .position(position)
                    .snap_to_window_with_margin(px(8.))
                    .child(menu),
            )
            .with_priority(2)
        };
        if let Some(state) = &self.dialogs.organise_menu {
            let panel = div()
                .id("weapon-organisation")
                .occlude()
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.dialogs.entry_menu = None;
                    this.dialogs.organise_menu = None;
                    cx.notify();
                }))
                .child(self.organisation_panel(state, cx));
            return popup(panel);
        }
        let menu = div()
            .id("entry-context")
            .occlude()
            .w(px(208.))
            .p_1()
            .bg(rgb(theme_color(CHROME)))
            .border_1()
            .border_color(rgb(theme_color(LINE)))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.dialogs.entry_menu = None;
                cx.notify();
            }))
            .child(
                control("copy-entry-id", "Copy game ID")
                    .on_click(cx.listener(|this, _, _, cx| this.copy_entry_values(false, cx))),
            )
            .child(
                control("copy-entry-hash", "Copy hash")
                    .on_click(cx.listener(|this, _, _, cx| this.copy_entry_values(true, cx))),
            )
            .child(
                control("edit-entry-id", "Rename game ID").on_click(cx.listener(
                    |this, _, window, cx| {
                        this.dialogs.entry_menu = None;
                        if let Some((index, node)) = this.entry().and_then(|entry| {
                            entry
                                .children
                                .iter()
                                .enumerate()
                                .find(|(_, node)| node.tag == "Name")
                        }) {
                            this.begin_input(
                                Target::Property(vec![index], None),
                                node.text.clone(),
                            );
                            this.open_sections.insert(Section::General);

                            window.focus(&this.focus, cx);
                        }
                        cx.notify();
                    },
                )),
            )
            .when(!self.selection.components, |menu| {
                menu.child(control("change-sidebar-class", "Change class...").on_click(
                    cx.listener(|this, _, window, cx| {
                        this.dialogs.organise_menu = Some(OrganiseMenu::Class);
                        window.focus(&this.focus, cx);
                        cx.notify();
                    }),
                ))
                .child(
                    control("move-sidebar-folder", "Move to folder...").on_click(cx.listener(
                        |this, _, window, cx| {
                            this.dialogs.organise_menu = Some(OrganiseMenu::Move);
                            window.focus(&this.focus, cx);
                            cx.notify();
                        },
                    )),
                )
                .child(
                    control("duplicate-entry", "Duplicate").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.dialogs.entry_menu = None;
                            let result = this.duplicate_selected_weapon();
                            this.report(result, cx);
                        },
                    )),
                )
                .child(control("delete-entry", "Delete…").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.dialogs.entry_menu = None;
                        let result = this.delete_selected_weapon();
                        this.report(result, cx);
                    },
                )))
            })
            .child(
                control(
                    "reveal-entry",
                    if cfg!(target_os = "macos") {
                        "Reveal assets in Finder"
                    } else {
                        "Reveal assets in Explorer"
                    },
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.dialogs.entry_menu = None;
                    let result = this.reveal_entry_asset();
                    this.report(result, cx);
                })),
            );
        popup(menu)
    }
    pub(super) fn entry_row(
        &self,
        index: usize,
        components: bool,
        row: usize,
        name: &str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let label = if name.is_empty() { "(unnamed)" } else { name };
        let selected = self
            .selection
            .selected_entries
            .contains(&(components, index))
            || (self.selection.selected == index && self.selection.components == components);
        let dirty = self.dirty_entries.contains(&(components, index))
            || (self.selection.components == components
                && self.selection.selected == index
                && self
                    .input
                    .as_ref()
                    .is_some_and(input::Session::changed_field));
        bare_control(entry_row_id(components, index, row), "")
            .w_full()
            .relative()
            .h(px(34.))
            .px_3()
            .group("weapon-row")
            .gap_2()
            .text_size(px(if components { 13. } else { 14. }))
            .child(
                icon(if components {
                    "mesh"
                } else {
                    self.project
                        .as_ref()
                        .and_then(|(_, project)| project.weapons.get(index))
                        .map_or("weapon", |entry| archetype_icon(sidebar_class(entry)))
                })
                .size(px(if components { 14. } else { 16. })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(!components, |label| {
                        label.group_hover("weapon-row", |style| style.pr(px(61.)))
                    })
                    .child(label.to_owned()),
            )
            .when(!components, |row| {
                row.on_drag(
                    WeaponDrag {
                        index,
                        name: label.to_owned(),
                    },
                    |drag, _, _, cx| cx.new(|_| drag.clone()),
                )
            })
            .when(dirty, |row| {
                row.child(div().text_color(rgb(theme_color(ACCENT))).child("●"))
            })
            .when(selected, |row| {
                row.bg(rgb(theme_color(HOVER)))
                    .text_color(rgb(theme_color(ACCENT)))
            })
            .hover(|row| row.bg(rgb(theme_color(HOVER))))
            .when(!components, |row| {
                row.child(
                    div()
                        .absolute()
                        .right(px(6.))
                        .flex()
                        .gap_1()
                        .invisible()
                        .group_hover("weapon-row", |style| style.visible())
                        .children(
                            [(false, "copy", "Duplicate"), (true, "delete", "Delete")].map(
                                |(remove, glyph, title)| {
                                    bare_control((title, index), "")
                                        .size(px(28.))
                                        .px_0()
                                        .justify_center()
                                        .child(icon(glyph))
                                        .hover(|button| button.bg(rgb(theme_color(INPUT))))
                                        .tooltip(move |_, cx| {
                                            cx.new(|_| FullValueTooltip(title.into())).into()
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            if !this.select_sidebar_entry(
                                                (false, index),
                                                EntryClick::Select,
                                            ) {
                                                return;
                                            }
                                            let result = if remove {
                                                this.delete_selected_weapon()
                                            } else {
                                                this.duplicate_selected_weapon()
                                            };
                                            this.report(result, cx);
                                        }))
                                },
                            ),
                        ),
                )
            })
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseUpEvent, _, cx| {
                    if !this.select_sidebar_entry((components, index), EntryClick::Context) {
                        return;
                    }
                    this.dialogs.menu = None;
                    this.dialogs.organise_menu = None;
                    this.dialogs.entry_menu = Some(event.position);
                    cx.notify();
                }),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if let Err(err) = this.commit_input() {
                    this.report(Err(err), cx);
                    return;
                }
                let click = if shortcut_modifier(&event.modifiers()) {
                    EntryClick::Toggle
                } else {
                    EntryClick::Select
                };
                this.select_sidebar_entry((components, index), click);
                this.start_job(cx);
                cx.notify();
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::{EntryClick, SelectionState, SidebarKey, SidebarRow, WeaponBranch, entry_row_id};
    use anyhow::Result;
    use gpui::UniformListScrollHandle;
    use std::collections::BTreeSet;
    use vweapons_core::{Archetype, ComponentKind, WeaponPackProject};

    fn selection() -> SelectionState {
        SelectionState {
            selected: 0,
            components: false,
            selected_entries: BTreeSet::new(),
            weapon_filter: String::new(),
            weapon_scroll: UniformListScrollHandle::new(),
            collapsed_weapons: [false; 2],
            collapsed_weapon_nodes: BTreeSet::new(),
        }
    }

    #[test]
    fn ctrl_deselect_returns_the_edit_target_to_the_remaining_entry() {
        let mut state = selection();
        let a = (false, 0);
        let b = (false, 1);
        for (clicked, click, expected) in [
            (a, EntryClick::Select, a),
            (b, EntryClick::Toggle, b),
            (b, EntryClick::Toggle, a),
            (a, EntryClick::Toggle, a),
        ] {
            let target = state.entry_click_target(clicked, click, false).unwrap();
            assert_eq!(target, expected);
            assert!(state.selected_entries.contains(&target));
            (state.components, state.selected) = target;
        }
        assert_eq!(state.selected_entries, BTreeSet::from([a]));
    }

    #[test]
    fn removing_an_inactive_weapon_preserves_the_active_component() {
        let mut state = selection();
        let component = (true, 0);
        assert_eq!(
            state.entry_click_target(component, EntryClick::Toggle, false),
            Some(component)
        );
        state.components = true;
        state.selected_entries.insert((false, 1));
        assert_eq!(
            state.entry_click_target((false, 0), EntryClick::Toggle, false),
            Some(component)
        );
        assert_eq!(
            state.selected_entries,
            BTreeSet::from([(false, 1), component])
        );
    }

    #[test]
    fn right_release_cannot_retarget_a_pending_edit() {
        let mut state = selection();
        let a = (false, 0);
        let b = (false, 1);
        state.selected_entries.insert(a);
        assert_eq!(state.entry_click_target(b, EntryClick::Context, true), None);
        assert_eq!(state.selected_entries, BTreeSet::from([a]));
        assert_eq!(
            state.entry_click_target(b, EntryClick::Context, false),
            Some(b)
        );
        assert_eq!(state.selected_entries, BTreeSet::from([b]));

        state.selected_entries.insert(a);
        assert_eq!(state.entry_click_target(b, EntryClick::Context, true), None);
        assert_eq!(
            state.entry_click_target(b, EntryClick::Context, false),
            Some(b)
        );
        assert_eq!(state.selected_entries, BTreeSet::from([a, b]));
    }

    fn shared_component_rows(query: &str) -> Result<Vec<SidebarRow>> {
        let mut project = WeaponPackProject::new("shared");
        project.add_base_weapon("WEAPON_ONE", Archetype::Pistol, None, "demo", vec![])?;
        project
            .assets
            .extend(["Optic.ydr".into(), "Optic_HI.YTD".into()]);
        project.link_component(0, ComponentKind::Scope, "Optic.ydr")?;
        project.duplicate_weapon(0)?;
        let key = SidebarKey {
            query: query.into(),
            advanced: false,
            collapsed: [false; 2],
            branches: BTreeSet::new(),
        };
        Ok(key.rows(&project, &Default::default()))
    }

    #[test]
    fn shared_component_rows_have_distinct_ids_and_one_selection_target() -> Result<()> {
        let rows = shared_component_rows("")?;
        let occurrences: Vec<_> = rows
            .iter()
            .enumerate()
            .filter_map(|(row, item)| {
                if let SidebarRow::Entry(index, true, ..) = item {
                    Some((*index, entry_row_id(true, *index, row)))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(occurrences.len(), 2);
        assert_eq!(occurrences[0].0, occurrences[1].0);
        assert_ne!(occurrences[0].1, occurrences[1].1);
        Ok(())
    }

    #[test]
    fn linked_component_filename_finds_each_parent_and_its_component() -> Result<()> {
        let rows = shared_component_rows("optic_hi.ytd")?;
        let parents: Vec<_> = rows
            .windows(2)
            .filter_map(|pair| match pair {
                [
                    SidebarRow::Branch(WeaponBranch::ComponentWeapon(weapon), ..),
                    SidebarRow::Entry(0, true, ..),
                ] => Some(*weapon),
                _ => None,
            })
            .collect();
        assert_eq!(parents, [0, 1]);
        assert!(!rows.iter().any(|row| matches!(
            row,
            SidebarRow::Branch(WeaponBranch::UnlinkedComponents, ..)
        )));
        assert!(
            !shared_component_rows("missing.ytd")?
                .iter()
                .any(|row| matches!(row, SidebarRow::Entry(_, true, ..)))
        );
        Ok(())
    }
}
