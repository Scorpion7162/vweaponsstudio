use super::*;

fn property_visible(component: bool, advanced: bool, section: Section, tag: &str) -> bool {
    if matches!(
        tag,
        "Damage" | "TimeBetweenShots" | "WeaponRange" | "AnimReloadRate"
    ) {
        return false;
    }
    if component {
        return section == Section::General && (advanced || simple_field(true, section, tag));
    }
    if advanced && section != Section::Effects {
        return section == Section::of(tag);
    }
    simple_field(false, section, tag)
}

pub(super) struct Preset {
    class: Archetype,
    base: Option<BaseWeapon>,
    info: Node,
    fields: std::collections::HashMap<String, usize>,
}

impl Preset {
    fn new(class: Archetype, base: Option<BaseWeapon>) -> Option<Self> {
        let mut project = WeaponPackProject::new("preset");
        project
            .add_base_weapon("WEAPON_PRESET", class, base, "preset", vec![])
            .ok()?;
        let info = project.weapons.pop()?.info;
        let mut fields = std::collections::HashMap::new();
        for (i, node) in info.children.iter().enumerate() {
            fields.entry(node.tag.clone()).or_insert(i);
        }
        Some(Self {
            class,
            base,
            info,
            fields,
        })
    }
    fn changed_number(&self, child: &Node, attr: usize) -> Option<String> {
        let (key, current) = child.attributes.get(attr)?;
        if !matches!(key.as_str(), "value" | "x" | "y" | "z") {
            return None;
        }
        let raw = self.info.children[*self.fields.get(&child.tag)?].attr(key)?;
        let value = raw.parse::<f64>().ok()?;
        (value.is_finite() && value != current.parse::<f64>().ok()?).then(|| raw.to_owned())
    }
}

impl Editor {
    // Match by tag and attribute name. Imported XML can use a different order.
    pub(super) fn preset_change(
        &self,
        node: &Node,
        path: &[usize],
        attr: Option<usize>,
    ) -> Option<String> {
        if self.selection.components || self.selection.selected_entries.len() > 1 || path.len() != 1
        {
            return None;
        }
        let attr = attr?;
        let entry = self
            .project
            .as_ref()?
            .1
            .weapons
            .get(self.selection.selected)?;
        let class = weapon_archetype(entry.template, node);
        let base = entry.base_weapon;
        let mut cached = self.render_cache.preset.borrow_mut();
        if cached
            .as_ref()
            .is_none_or(|p| p.class != class || p.base != base)
        {
            *cached = Preset::new(class, base);
        }
        cached
            .as_ref()?
            .changed_number(node.children.get(path[0])?, attr)
    }

    pub(super) fn section_properties(&self, node: &Node, section: Section) -> Properties {
        let key = (
            self.selection.selected,
            self.selection.components,
            self.advanced,
        );
        let mut cache = self.render_cache.inspector.borrow_mut();
        if cache.selection != Some(key) {
            *cache = InspectorCache {
                selection: Some(key),
                ..InspectorCache::default()
            };
        }
        if let Some(properties) = &cache.sections[section as usize] {
            return properties.clone();
        }
        let mut values = Vec::new();
        for (index, child) in node.children.iter().enumerate() {
            let tag = child.tag.as_str();
            if property_visible(self.selection.components, self.advanced, section, tag) {
                fields(child, &mut vec![index], tag, &mut values);
            }
        }
        if !self.selection.components && section == Section::Aim {
            values.sort_by_key(|(path, _, _, _)| aim_group(&node.children[path[0]].tag).0);
        }
        if !self.selection.components && section == Section::Ballistics {
            values.sort_by_key(|(path, _, _, _)| ballistics_group(&node.children[path[0]].tag).0);
        }
        let values = std::sync::Arc::new(values);
        cache.sections[section as usize] = Some(values.clone());
        values
    }

    pub(super) fn section_form(
        &self,
        node: &Node,
        section: Section,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut form = div().w_full().max_w(px(640.)).px_2();
        let values = self.section_properties(node, section);
        let mut last_group = String::new();
        let start_index = section as usize * 10_000;
        let mut index = start_index;
        for values in values.chunk_by(|left, right| left.0 == right.0) {
            let (path, _, label, _) = &values[0];
            let tag = &node.children[path[0]].tag;
            let label = label
                .split_once(" · ")
                .map_or(label.as_str(), |(field, _)| field);
            let (parent, field) = label.rsplit_once(" / ").unwrap_or(("", label));
            let group = if !parent.is_empty() {
                parent
            } else if !self.selection.components && section == Section::Aim {
                aim_group(tag).1
            } else if !self.selection.components && section == Section::Ballistics {
                ballistics_group(tag).1
            } else {
                ""
            };
            if last_group != group && !group.is_empty() {
                form = form.child(
                    div()
                        .mt(px(16.))
                        .mb_1()
                        .text_size(px(14.))
                        .font_family(MONO)
                        .text_color(rgb(theme_color(ACCENT)))
                        .child(group.to_owned()),
                );
            }
            last_group = group.to_owned();
            let axis_label = |label: &str| match label.rsplit_once(" · ")?.1 {
                "x" => Some("X"),
                "y" => Some("Y"),
                "z" => Some("Z"),
                _ => None,
            };
            let vector = values
                .iter()
                .any(|(_, _, label, _)| axis_label(label).is_some());
            let mut inputs = div()
                .flex()
                .gap_1()
                .items_center()
                .when(vector, |row| row.w_full().flex_wrap())
                .when(!vector, |row| row.flex_shrink_0().max_w(relative(0.65)));
            for (path, attr, label, value) in values {
                let axis = axis_label(label);
                let active=self.input.as_ref().filter(|s|matches!(&s.target,Target::Property(current,key)|Target::Choice(current,key) if current==path && key==attr));
                let choosing = active.is_some_and(|s| matches!(s.target, Target::Choice(..)));
                let choices = field_choices(tag, value);
                let audio = tag == "Audio";
                let popup = (choosing && !choices.is_empty()).then(|| {
                    let mut menu = div()
                        .id("field-choice-menu")
                        .occlude()
                        .flex()
                        .flex_col()
                        .w(px(210.))
                        .max_h(px(310.))
                        .overflow_y_scroll()
                        .p_1()
                        .bg(rgb(theme_color(SIDEBAR)))
                        .border_1()
                        .border_color(rgb(theme_color(LINE)))
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            if this
                                .input
                                .as_ref()
                                .is_some_and(|s| matches!(s.target, Target::Choice(..)))
                            {
                                this.input = None;
                            }
                            cx.notify();
                        }));
                    for (option, choice) in choices.iter().enumerate() {
                        let selected = choice.eq_ignore_ascii_case(value);
                        let choice = choice.to_string();
                        let label = if audio {
                            sound_label(&choice).to_owned()
                        } else {
                            choice.clone()
                        };
                        let item = control(("choice", option), label)
                            .justify_between()
                            .when(selected, |item| {
                                item.bg(rgb(theme_color(HOVER)))
                                    .text_color(rgb(theme_color(ACCENT)))
                                    .child("✓")
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(s) = &mut this.input
                                    && matches!(s.target, Target::Choice(..))
                                {
                                    s.set_value(choice.clone());
                                }
                                let result = this.commit_input();
                                this.report(result, cx);
                            }));
                        menu = menu.child(item);
                    }
                    if audio {
                        menu = menu.child(
                            control("custom-sound", "Enter a custom sound set").on_click(
                                cx.listener(|this, _, window, cx| {
                                    if let Some(s) = &mut this.input
                                        && let Target::Choice(path, attr) = &s.target
                                    {
                                        s.target = Target::Property(path.clone(), *attr);
                                    }
                                    window.focus(&this.focus, cx);
                                    cx.notify();
                                }),
                            ),
                        );
                    }
                    div().absolute().left_0().top(relative(1.)).child(
                        deferred(anchored().snap_to_window_with_margin(px(8.)).child(menu))
                            .with_priority(1),
                    )
                });
                let reset = self.preset_change(node, path, *attr).map(|raw| {
                    let path = path.clone();
                    let attr = *attr;
                    let hint = format!("Reset {field} to {raw}");
                    bare_control(("reset-property", index), "↺")
                        .px_1()
                        .text_color(rgb(theme_color(ACCENT)))
                        .tooltip(move |_, cx| cx.new(|_| FullValueTooltip(hint.clone())).into())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let result = this.apply_field(&path, attr, &raw);
                            this.report(result, cx);
                        }))
                });
                let has_choices = !choices.is_empty();
                let (path, attr, value) = (path.clone(), *attr, value.clone());
                let numeric = (attr.is_some() && axis.is_none())
                    .then(|| value.parse::<f64>().ok())
                    .flatten()
                    .filter(|value| value.is_finite());
                let scrub_handle = numeric.map(|number| {
                    let path = path.clone();
                    let raw = value.clone();
                    let decimals = if value.contains('.') { 2 } else { 0 };
                    div()
                        .id(("scrub", index))
                        .absolute()
                        .right_1()
                        .top_0()
                        .bottom_0()
                        .w(px(15.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(rgb(theme_color(MUTED)))
                        .text_size(px(14.))
                        .cursor_col_resize()
                        .hover(|handle| handle.text_color(rgb(theme_color(ACCENT))))
                        .child("↔")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                if this.transferring || this.input.is_some() {
                                    return;
                                }
                                this.begin_input(Target::Property(path.clone(), attr), raw.clone());
                                this.scrub = Some(Scrub {
                                    origin: event.position.x,
                                    initial: number,
                                    step: 10_f64.powi(-(decimals as i32)),
                                    decimals,
                                    moved: false,
                                });
                                window.focus(&this.focus, cx);
                                cx.stop_propagation();
                                cx.notify();
                            }),
                        )
                });
                inputs = inputs.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .when_some(axis, |input, axis| {
                            input.child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(theme_color(MUTED)))
                                    .child(axis),
                            )
                        })
                        .child(
                            div()
                                .relative()
                                .child(
                                    value_field(
                                        index,
                                        if let Some(s) =
                                            active.filter(|_| !choosing && self.scrub.is_some())
                                        {
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(theme_color(ACCENT)))
                                                .child(s.text().to_owned())
                                                .into_any_element()
                                        } else if has_choices && (active.is_none() || choosing) {
                                            let label =
                                                if audio { sound_label(&value) } else { &value };
                                            div()
                                                .flex_1()
                                                .truncate()
                                                .child(format!("{label} ▾"))
                                                .into_any_element()
                                        } else {
                                            self.text_input(
                                                ("property-text", index),
                                                Target::Property(path.clone(), attr),
                                                value.clone(),
                                                "—",
                                                cx,
                                            )
                                            .into_any_element()
                                        },
                                        if axis.is_some() { 88. } else { 180. },
                                        axis.is_none().then(|| field_unit(field)).flatten(),
                                    )
                                    .when(numeric.is_some(), |field| field.pr(px(19.)))
                                    .overflow_hidden()
                                    .border_color(rgb(theme_color(if active.is_some() {
                                        FOCUS
                                    } else {
                                        LINE
                                    })))
                                    .font_family(MONO)
                                    .text_size(px(15.))
                                    .when(!value.is_empty() && active.is_none(), |field| {
                                        let full_value = value.clone();
                                        field.tooltip(move |_, cx| {
                                            cx.new(|_| FullValueTooltip(full_value.clone())).into()
                                        })
                                    })
                                    .when(
                                        has_choices && (active.is_none() || choosing),
                                        |d| {
                                            d.cursor_pointer().on_click(cx.listener(
                                                move |this, _, window, cx| {
                                                    this.begin_input(
                                                        Target::Choice(path.clone(), attr),
                                                        value.clone(),
                                                    );
                                                    window.focus(&this.focus, cx);
                                                    cx.notify();
                                                },
                                            ))
                                        },
                                    ),
                                )
                                .children(scrub_handle)
                                .children(popup),
                        )
                        .children(reset),
                );
                index += 1;
            }
            form = form.child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .when(vector, |row| row.flex_col().items_start().gap_1().py_2())
                    .min_h(px(if self.preferences.compact { 40. } else { 46. }))
                    .border_b_1()
                    .border_color(rgb(theme_color(HAIRLINE)))
                    .child(
                        div()
                            .id(("property-label", index))
                            .when(vector, |label| label.w_full())
                            .when(!vector, |label| label.flex_1().min_w_0().truncate())
                            .py_1()
                            .text_size(px(14.))
                            .child(field_label(field))
                            .tooltip({
 let help=match field {
 "Name"=>"Unique game identifier. Other resources use it to reference this entry.",
 "HumanNameHash"=>"Localization key used to look up the display name.",
 "Model"=>"Model basename without the .ydr extension.",
 "Audio"=>"Item audio preset. Leave it unset for stock bat and crowbar audio. Use Effect Group for melee impact effects.",
 "EffectGroup"=>"Impact effects profile. Melee presets use the melee metal group by default.",
 _=>"Click the value to edit. Tab moves between fields. Escape cancels.",
 };
 let tag=format!("{help}  <{field}>");
 move|_,cx|cx.new(|_|FullValueTooltip(tag.clone())).into()
 }),
                    )
                    .child(inputs),
            );
        }
        if index == start_index {
            form = form.child(
                div()
                    .py_2()
                    .text_color(rgb(theme_color(MUTED)))
                    .child("This entry has no fields in this section."),
            );
        }
        form
    }
}

#[cfg(test)]
mod tests {
    use super::{Archetype, Preset, Section, property_visible};

    #[test]
    fn each_weapon_property_has_one_keyboard_target() {
        let sections = [
            Section::General,
            Section::Ballistics,
            Section::Ammo,
            Section::Recoil,
            Section::Effects,
            Section::Aim,
        ];
        for advanced in [false, true] {
            for (tag, expected) in [
                ("Audio", Section::Effects),
                ("BatchSpread", Section::Ammo),
                ("BulletsInBatch", Section::Ammo),
                ("ClipSize", Section::Ammo),
                ("ReloadTimeMP", Section::Ammo),
                ("RecoilShakeHash", Section::Effects),
                ("RecoilShakeHashFirstPerson", Section::Effects),
                ("RecoilShakeAmplitude", Section::Recoil),
            ] {
                for section in sections {
                    assert_eq!(
                        property_visible(false, advanced, section, tag),
                        section == expected,
                        "{tag}, advanced={advanced}"
                    );
                }
            }
            assert!(sections.into_iter().all(|section| !property_visible(
                false,
                advanced,
                section,
                "AnimReloadRate"
            )));
            assert!(property_visible(
                true,
                advanced,
                Section::General,
                "ClipSize"
            ));
        }
    }

    #[test]
    fn reset_uses_exact_preset_and_ignores_identity() {
        let mut preset = Preset::new(Archetype::Pistol, None).unwrap();
        let mut child = preset.info.child("TimeBetweenShots").unwrap().clone();
        assert_eq!(preset.changed_number(&child, 0), None);
        let raw = std::mem::replace(&mut child.attributes[0].1, "0.987654".into());
        assert_eq!(preset.changed_number(&child, 0), Some(raw));
        let index = preset.fields["Name"];
        let name = &mut preset.info.children[index];
        let mut fields = Vec::new();
        crate::fields(name, &mut vec![index], "Name", &mut fields);
        assert!(matches!(fields.as_slice(), [(_, None, _, _)]));

        name.attributes.push(("hash".into(), "123".into()));
        let mut renamed = name.clone();
        renamed.attributes[0].1 = "456".into();
        assert_eq!(preset.changed_number(&renamed, 0), None);
    }
}
