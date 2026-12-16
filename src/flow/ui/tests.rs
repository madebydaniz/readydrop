use super::*;
use crate::ShelfAction;
use std::fs;

#[gpui::test]
fn explicit_selection_and_replacement_keep_original_and_skip_late_files(
    cx: &mut gpui::TestAppContext,
) {
    let d = tempfile::tempdir().unwrap();
    let paths: Vec<_> = super::super::tests::setup(d.path())
        .files
        .into_iter()
        .map(|f| f.path)
        .collect();
    let original = fs::read(&paths[0]).unwrap();
    cx.update(|cx| install(cx, d.path().join("flows.json")));
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&paths);
            v.shelf.items[0].selected = true;
            v.shelf.items[2].selected = true;
            v.perform(ShelfAction::Flow(Some(Resize)), w, cx);
        })
    });
    w.run_until_parked();
    let extra = d.path().join("extra.png");
    fs::write(&extra, &original).unwrap();
    w.update(|w, cx| {
        let panel = owner.read(cx).panel::<Panel>();
        owner.update(cx, |v, _| {
            v.shelf.add(std::slice::from_ref(&extra));
        });
        panel.update(cx, |v, cx| {
            assert_eq!(v.plan.files.len(), 2);
            assert_eq!(v.step().inputs.len(), 1);
            v.dir = d.path().to_owned();
            v.replace = true;
            v.start(false, w, cx)
        });
    });
    w.run_until_parked();
    w.update(|_, cx| {
        let shelf = &owner.read(cx).shelf;
        assert_eq!(shelf.items.len(), 5);
        assert!(shelf.items.iter().any(|i| i.path == extra));
        let output = shelf.items.iter().find(|i| i.selected).unwrap();
        assert_eq!(output.path, d.path().join("Resized.png"));
        assert!(!shelf.items.iter().any(|i| i.path == paths[0]));
        assert_eq!(fs::read(&paths[0]).unwrap(), original);
    });
}

#[gpui::test]
fn add_steps_before_running_and_reload_a_recipe_without_shelf_paths(cx: &mut gpui::TestAppContext) {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("flows.json");
    cx.update(|cx| install(cx, path.clone()));
    let initial = super::super::tests::setup(d.path());
    let paths: Vec<_> = initial.files.iter().map(|f| f.path.clone()).collect();
    let (owner, w) = cx.add_window_view(ShelfWindow::new);
    w.update(|w, cx| {
        owner.update(cx, |v, cx| {
            v.shelf.add(&paths);
            v.perform(ShelfAction::Flow(Some(Images)), w, cx);
        })
    });
    w.run_until_parked();
    let panel = w.update(|_, cx| owner.read(cx).panel::<Panel>());
    w.update(|w, cx| {
        panel.update(cx, |v, cx| {
            v.dir = d.path().to_owned();
            v.add(Merge, cx);
            assert_eq!(v.step().inputs.len(), 1);
            let pdf = v.plan.files[2].key;
            v.step_mut().inputs.push(pdf);
            v.fields[4] = "Book".to_string().into();
            v.save(cx);
            assert!(!d.path().join("Images.pdf").exists());
            v.start(false, w, cx)
        })
    });
    w.run_until_parked();
    let recipe = Store::open(path.clone());
    assert!(!fs::read_to_string(path).unwrap().contains("Three.pdf"));
    assert!(recipe.library.recipes.contains_key("Book"));
    w.update(|_, cx| {
        let shelf = &owner.read(cx).shelf;
        assert_eq!(shelf.items.len(), 5);
        let output = shelf.items.iter().find(|i| i.selected).unwrap();
        assert_eq!(inspect(&fs::read(&output.path).unwrap()), Ok(Kind::Pdf(5)));
    });
}
