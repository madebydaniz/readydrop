use super::*;
impl FieldKey for Field {
    fn left_aligned(self) -> bool {
        matches!(self, Field::Rename(_))
    }
    fn tokens(self, text: &str) -> Vec<std::ops::Range<usize>> {
        if self == Field::Rename(rename::Input::Format) {
            crate::transfer::batch_rename::variables(text)
                .map(|(range, _)| range)
                .collect()
        } else {
            Vec::new()
        }
    }
    fn secret(self) -> bool {
        matches!(self, Self::Password | Self::Confirm)
    }
}
impl Fields<Field> for Panel {
    fn editor(&self, field: Field) -> &Editor {
        match field {
            Field::Rename(input) => &self.rename.as_ref().unwrap().fields[input as usize],
            Field::Name => &self.name,
            Field::Pattern => &self.pattern,
            Field::Password => &self.form.password,
            Field::Confirm => &self.form.confirm,
        }
    }
    fn editor_mut(&mut self, field: Field) -> &mut Editor {
        match field {
            Field::Rename(input) => &mut self.rename.as_mut().unwrap().fields[input as usize],
            Field::Name => &mut self.name,
            Field::Pattern => &mut self.pattern,
            Field::Password => &mut self.form.password,
            Field::Confirm => &mut self.form.confirm,
        }
    }

    fn on_edit(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        self.message = None;
        if let Some(rename) = &mut self.model.rename {
            rename.refresh(&self.model.sources);
        }
        if self.field == Some(Field::Name) && !self.name.composing() {
            self.prepare(cx);
        }
    }
    fn focus_order(&self, cx: &App) -> Vec<Field> {
        let mut fields = Vec::new();
        if let Some(rename) = &self.rename {
            fields.extend(rename.inputs().map(Field::Rename));
        } else {
            if self.mode == Mode::Create {
                fields.push(Field::Name);
            }
            if self.form.editing
                || (self.mode == Mode::Create && self.options(cx).protection == Protection::Ask)
            {
                fields.extend([Field::Password, Field::Confirm]);
            }
            if self.mode != Mode::Create || self.expanded {
                fields.push(Field::Pattern);
            }
        }

        fields
    }
    fn escape(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.embedded() {
            self.close(w, cx);
        }
    }
    fn submit(&mut self, field: Field, w: &mut Window, cx: &mut Context<Self>) {
        if field == Field::Pattern && !self.pattern.is_empty() {
            self.apply_rule(cx);
        } else if field == Field::Password {
            self.focus_field(Field::Confirm, w, cx);
        } else {
            self.field = None;
            cx.notify();
        }
    }
    fn editing_disabled(&self) -> bool {
        self.busy()
    }
    fn show_secrets(&self) -> bool {
        self.form.visible
    }
}
