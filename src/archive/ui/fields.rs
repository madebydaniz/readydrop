use super::*;
impl FieldKey for Field {
    fn secret(self) -> bool {
        matches!(self, Self::Password | Self::Confirm)
    }
}
impl Fields<Field> for Panel {
    fn editor(&self, field: Field) -> &Editor {
        match field {
            Field::Name => &self.name,
            Field::Pattern => &self.pattern,
            Field::Password => &self.form.password,
            Field::Confirm => &self.form.confirm,
        }
    }
    fn editor_mut(&mut self, field: Field) -> &mut Editor {
        match field {
            Field::Name => &mut self.name,
            Field::Pattern => &mut self.pattern,
            Field::Password => &mut self.form.password,
            Field::Confirm => &mut self.form.confirm,
        }
    }

    fn on_edit(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        self.message = None;
        if self.field == Some(Field::Name) && !self.name.composing() {
            self.prepare(cx);
        }
    }
    fn focus_order(&self, cx: &App) -> Vec<Field> {
        let mut fields = Vec::new();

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
