use super::*;
#[derive(Default)]
pub(crate) struct Tools {
    pub tasks: bool,
    pub palette: bool,
    pub query: String,
    pub settings: String,
    pub pinned: Option<std::sync::Arc<RenderImage>>,
    pub tabs: Vec<(PathBuf, String)>,
    tab_identities: std::collections::HashMap<PathBuf, PathBuf>,
}
impl Tools {
    pub fn remember(&mut self, path: &std::path::Path, name: &str) {
        // Resolve once on open. Keep the selected tab's spelling in sync with Editor::project.
        let identity = crate::project_tools::project_path(path);
        if let Some(tab) = self.tabs.iter_mut().find(|(folder, _)| {
            folder == path || self.tab_identities.get(folder) == Some(&identity)
        }) {
            self.tab_identities.remove(&tab.0);
            *tab = (path.into(), name.into());
        } else {
            self.tabs.push((path.into(), name.into()));
        }
        self.tab_identities.insert(path.into(), identity);
    }

    fn close_tab(&mut self, index: usize) {
        if index < self.tabs.len() {
            let (path, _) = self.tabs.remove(index);
            self.tab_identities.remove(&path);
        }
    }
}
impl Editor {
    fn commands(&self) -> Vec<(&'static str, Command)> {
        let mut items: Vec<(&str, Command)> = vec![
            ("Open project…", Self::open),
            ("New project", Self::create),
            ("Share crash report…", Self::crash_report),
            ("Import editor preset…", Self::import_preset),
            ("Export editor preset…", Self::export_preset),
            ("Settings", |e| {
                e.dialogs.settings_open = true;
                Ok(())
            }),
        ];
        if self.project.is_some() {
            items.extend_from_slice(&[
                ("Save project", Self::save as Command),
                ("Undo", |e| e.undo(false)),
                ("Redo", |e| e.undo(true)),
                ("Resource report", Self::resource_report),
                ("Roll back export…", Self::rollback),
                ("Locate missing assets…", Self::locate_assets),
                ("Save snapshot…", Self::snapshot_file),
                ("Restore backup…", Self::restore_backup),
                ("Compare with file…", Self::compare_file),
                ("Export to FXServer", Self::export_to_fxserver),
                ("Open asset folder", Self::open_asset_folder),
                #[cfg(windows)]
                ("Open in CodeWalker", Self::open_codewalker),
            ]);
        }
        let q = self.tools.query.trim().to_lowercase();
        items.retain(|(n, _)| n.to_lowercase().contains(&q));
        items
    }
    pub(crate) fn open_commands(&mut self) -> Result<()> {
        self.commit_input()?;
        self.dialogs.menu = None;
        self.dialogs.entry_menu = None;
        self.tools.palette = true;
        self.tools.query.clear();
        self.begin_input(Target::Commands, String::new());
        Ok(())
    }
    pub(crate) fn run_first(&mut self) -> Result<()> {
        let (_, command) = self
            .commands()
            .first()
            .copied()
            .context("No matching command")?;
        self.execute(command)
    }
    fn execute(&mut self, command: Command) -> Result<()> {
        ensure!(!self.busy, "Wait for the current operation");
        self.commit_input()?;
        self.tools.palette = false;
        self.dialogs.settings_open = false;
        command(self)
    }
    pub(super) fn persist_layout(&mut self, cx: &mut Context<Self>) {
        self.preferences.pane_widths = self.panes.preferred;
        self.preferences.pane_hidden = self.panes.hidden;
        self.preferences_dirty = true;
        self.flush_preferences(cx);
    }
    pub(super) fn tools_view(&self, cx: &mut Context<Self>) -> Option<Div> {
        if self.tools.palette {
            let items = self.commands();
            return Some(
                div()
                    .flex()
                    .flex_col()
                    .p_2()
                    .child(self.text_input(
                        "command-query",
                        Target::Commands,
                        self.tools.query.clone(),
                        "Search commands · Enter to run · Esc to close",
                        cx,
                    ))
                    .child(
                        div()
                            .id("command-results")
                            .flex()
                            .flex_col()
                            .max_h(px(180.))
                            .overflow_y_scroll()
                            .when(items.is_empty(), |r| r.child("No matching commands"))
                            .children(items.into_iter().map(|(label, f)| {
                                control(label, label).flex_shrink_0().on_click(cx.listener(
                                    move |e, _, _, cx| {
                                        let r = e.execute(f);
                                        e.report(r, cx)
                                    },
                                ))
                            }))
                            .child(control("close-commands", "Close").on_click(cx.listener(
                                |e, _, _, cx| {
                                    e.tools.palette = false;
                                    cx.notify()
                                },
                            ))),
                    ),
            );
        }
        let (current, _) = self.project.as_ref()?;
        if self.tools.tabs.len() < 2 || self.dialogs.settings_open {
            return None;
        }
        let row = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .px_2()
            .py_1()
            .bg(rgb(theme_color(SIDEBAR)));
        Some(
            row.children(self.tools.tabs.iter().enumerate().map(|(i, (path, name))| {
                let selected = path == current;
                let path = path.clone();
                div()
                    .flex()
                    .items_center()
                    .when(selected, |d| d.bg(rgb(theme_color(INPUT))))
                    .child(
                        div()
                            .id(("project-tab", i))
                            .px_2()
                            .max_w(px(210.))
                            .truncate()
                            .cursor_pointer()
                            .child(name.clone())
                            .on_click(cx.listener(move |e, _, _, cx| {
                                if !selected {
                                    let result =
                                        e.before_switch().map(|()| e.queue_open(path.clone()));
                                    e.report(result, cx);
                                }
                            })),
                    )
                    .when(!selected, |d| {
                        d.child(
                            div()
                                .id(("close-tab", i))
                                .px_1()
                                .cursor_pointer()
                                .child("×")
                                .on_click(cx.listener(move |e, _, _, cx| {
                                    e.tools.close_tab(i);
                                    cx.notify();
                                })),
                        )
                    })
            })),
        )
    }
}

impl Editor {
    pub(super) fn task_panel(&self, cx: &mut Context<Self>) -> Div {
        let mut tasks = Vec::new();
        if self.busy {
            tasks.push(if self.transferring {
                "Project operation"
            } else {
                "Save and validation"
            });
        }
        if self.save_pending {
            tasks.push("Save queued");
        }
        if self.job.is_some() {
            tasks.push("Operation queued");
        }
        if self.updates.running {
            tasks.push(self.updates.message.as_str());
        }
        match &self.visual {
            Some(crate::visual::Visual::Model(v)) if v.pending => tasks.push("Rendering model"),
            Some(crate::visual::Visual::Compare(v)) if v.pending => {
                tasks.push("Building texture comparison")
            }
            _ => {}
        }
        if tasks.is_empty() {
            tasks.push("No active tasks");
        }
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .p_2()
            .bg(rgb(theme_color(SIDEBAR)))
            .child(heading("TASKS"))
            .child(tasks.join("  ·  "))
            .when_some(self.progress.clone(), |d, p| {
                let (i, n) = p.counts();
                d.child(
                    control(
                        "stop-task",
                        if n == 0 {
                            "Cancel transfer".into()
                        } else {
                            format!("Cancel transfer {i}/{n}")
                        },
                    )
                    .on_click(move |_, _, _| p.cancel()),
                )
            })
            .child(
                control("close-tasks", "Close").on_click(cx.listener(|e, _, _, cx| {
                    e.tools.tasks = false;
                    cx.notify();
                })),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::Tools;
    #[test]
    fn tabs_keep_one_entry_per_folder() {
        let mut state = Tools::default();
        let [one, two] = ["one", "two"].map(std::path::PathBuf::from);
        state.remember(&one, "First");
        state.remember(&two, "Second");
        state.remember(&one, "Renamed");
        assert_eq!(
            state.tabs,
            [(one, "Renamed".into()), (two, "Second".into())]
        );
    }

    #[test]
    fn aliases_reuse_the_tab_and_select_the_latest_open_path() -> std::io::Result<()> {
        let root = tempfile::tempdir()?;
        let project = root.path().join("project");
        let other = root.path().join("other");
        std::fs::create_dir(&project)?;
        std::fs::create_dir(&other)?;
        let alias = other.join("..").join("project");
        let mut state = Tools::default();
        state.remember(&project, "First");
        state.remember(&other, "Other");
        state.remember(&alias, "Renamed");
        assert_eq!(
            state.tabs,
            [(alias, "Renamed".into()), (other.clone(), "Other".into())]
        );
        state.remember(&project, "First");
        assert_eq!(state.tabs.len(), 2);
        assert_eq!(state.tabs[0].0, project);
        state.close_tab(0);
        assert_eq!(state.tabs, [(other, "Other".into())]);
        assert_eq!(state.tab_identities.len(), 1);
        Ok(())
    }
}
