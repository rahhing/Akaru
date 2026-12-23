use slint::{ModelRc, SharedString, VecModel};

use crate::{SettingControl, SettingRow};

enum Control<S: 'static> {
    Switch {
        read: fn(&S) -> bool,
        write: fn(&mut S, bool),
    },
    Options {
        kind: SettingControl,
        read: fn(&S) -> String,
        options: fn(&S) -> Vec<String>,
        write: fn(&mut S, &str) -> bool,
    },
}

pub(super) struct Setting<S: 'static> {
    id: &'static str,
    label: &'static str,
    detail: &'static str,
    section: &'static str,
    words: &'static str,
    belongs_to: &'static str,
    width: f32,
    control: Control<S>,
}

impl<S> Setting<S> {
    const fn new(id: &'static str, label: &'static str, control: Control<S>) -> Self {
        Self {
            id,
            label,
            detail: "",
            section: "",
            words: "",
            belongs_to: "",
            width: 0.0,
            control,
        }
    }

    pub(super) const fn switch(
        id: &'static str,
        label: &'static str,
        read: fn(&S) -> bool,
        write: fn(&mut S, bool),
    ) -> Self {
        Self::new(id, label, Control::Switch { read, write })
    }

    pub(super) const fn choice(
        id: &'static str,
        label: &'static str,
        read: fn(&S) -> String,
        options: fn(&S) -> Vec<String>,
        write: fn(&mut S, &str) -> bool,
    ) -> Self {
        let kind = SettingControl::Choice;

        Self::new(
            id,
            label,
            Control::Options {
                kind,
                read,
                options,
                write,
            },
        )
    }

    pub(super) const fn amount(
        id: &'static str,
        label: &'static str,
        read: fn(&S) -> String,
        options: fn(&S) -> Vec<String>,
        write: fn(&mut S, &str) -> bool,
    ) -> Self {
        let kind = SettingControl::Amount;

        Self::new(
            id,
            label,
            Control::Options {
                kind,
                read,
                options,
                write,
            },
        )
    }

    pub(super) const fn drawn_as(mut self, control: SettingControl) -> Self {
        if let Control::Options { kind, .. } = &mut self.control {
            *kind = control;
        }
        self
    }

    pub(super) const fn detail(mut self, detail: &'static str) -> Self {
        self.detail = detail;
        self
    }

    pub(super) const fn section(mut self, section: &'static str) -> Self {
        self.section = section;
        self
    }

    pub(super) const fn words(mut self, words: &'static str) -> Self {
        self.words = words;
        self
    }

    pub(super) const fn belongs_to(mut self, group: &'static str) -> Self {
        self.belongs_to = group;
        self
    }

    pub(super) const fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    pub(super) fn row(&self, settings: &S) -> SettingRow {
        let row = SettingRow {
            id: self.id.into(),
            section: self.section.into(),
            label: self.label.into(),
            detail: self.detail.into(),
            words: self.words.into(),
            belongs_to: self.belongs_to.into(),
            width: self.width,
            ..Default::default()
        };

        match self.control {
            Control::Switch { read, .. } => SettingRow {
                kind: SettingControl::Toggle,
                checked: read(settings),
                ..row
            },
            Control::Options {
                kind,
                read,
                options,
                ..
            } => {
                let value = SharedString::from(read(settings));
                let options: Vec<SharedString> =
                    options(settings).into_iter().map(Into::into).collect();

                let selected = options
                    .iter()
                    .position(|option| *option == value)
                    .unwrap_or_default();

                SettingRow {
                    kind,
                    value,
                    selected: selected as i32,
                    options: ModelRc::new(VecModel::from(options)),
                    ..row
                }
            }
        }
    }

    pub(super) fn write(&self, settings: &mut S, value: &str) -> bool {
        match self.control {
            Control::Switch { write, .. } => {
                write(settings, value == "true");
                true
            }
            Control::Options { write, .. } => write(settings, value),
        }
    }
}

pub(super) trait Described {
    fn words(self, words: &str) -> Self;
    fn belongs_to(self, group: &str) -> Self;
    fn width(self, width: f32) -> Self;
}

impl Described for SettingRow {
    fn words(self, words: &str) -> Self {
        Self {
            words: words.into(),
            ..self
        }
    }

    fn belongs_to(self, group: &str) -> Self {
        Self {
            belongs_to: group.into(),
            ..self
        }
    }

    fn width(self, width: f32) -> Self {
        Self { width, ..self }
    }
}

pub(super) fn named_width(options: usize) -> f32 {
    (162.0 * options as f32).min(480.0)
}

pub(super) fn find<S>(table: &'static [Setting<S>], id: &str) -> Option<&'static Setting<S>> {
    table.iter().find(|setting| setting.id == id)
}

pub(super) fn rows<S>(table: &[Setting<S>], settings: &S) -> Vec<SettingRow> {
    table.iter().map(|setting| setting.row(settings)).collect()
}

pub(super) fn store<T>(place: &mut T, value: Option<T>) -> bool {
    let accepted = value.is_some();

    if let Some(value) = value {
        *place = value;
    }
    accepted
}

pub(super) fn label<T: PartialEq>(names: &[(&'static str, T)], value: &T) -> String {
    names
        .iter()
        .find(|(_, named)| named == value)
        .map_or(names[0].0, |(label, _)| label)
        .to_owned()
}

pub(super) fn labels<T>(names: &[(&'static str, T)]) -> Vec<String> {
    names.iter().map(|(label, _)| (*label).to_owned()).collect()
}

pub(super) fn named<T: Copy>(names: &[(&'static str, T)], label: &str) -> Option<T> {
    names
        .iter()
        .find(|(name, _)| *name == label)
        .map(|(_, value)| *value)
}
