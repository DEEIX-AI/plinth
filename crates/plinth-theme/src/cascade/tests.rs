use super::*;

fn layer(source: &str) -> StyleLayer {
    toml::from_str(source).unwrap()
}

#[test]
fn omitted_values_belong_to_the_host_and_zero_reaches_all_thirteen_targets() {
    let paper = StyleLayer::default();
    let defaults = Layers::new(&paper).resolve().unwrap().radii;
    assert_eq!(defaults, ResolvedRadii::default());

    let classic = layer("shape.radius = 0");
    let r = Layers::new(&classic).resolve().unwrap().radii;
    let square = Some(Resolved {
        value: 0,
        source: Source::Global(Layer::Theme),
    });
    for value in [
        r.editor,
        r.sidebar,
        r.control,
        r.tab,
        r.popup,
        r.selection,
        r.file_tree_selected,
        r.scrollbar,
    ] {
        assert_eq!(value, square);
    }
    for value in [r.inline_code, r.code_block, r.table, r.checkbox, r.mark] {
        assert_eq!(
            value,
            Some(Resolved {
                value: 0.0,
                source: Source::Global(Layer::Theme)
            })
        );
    }
}

#[test]
fn local_wins_over_a_later_global_and_clearing_reveals_the_previous_path() {
    let base = layer("shape.radius = 0\ncomponents.scrollbar.radius = 2");
    let variant = layer("components.scrollbar.radius = 3");
    let preset = layer("components.scrollbar.radius = 4");
    let overlays = [
        layer("components.scrollbar.radius = 5"),
        layer("components.scrollbar.radius = 6"),
    ];
    let mut user = layer("shape.radius = 8\ncomponents.scrollbar.radius = 0");
    let mut layers = Layers::new(&base);
    let check = |layers: &Layers<'_, StyleLayer>, value, layer| {
        assert_eq!(
            layers.resolve().unwrap().radii.scrollbar,
            Some(Resolved {
                value,
                source: Source::Component(layer)
            })
        );
    };
    check(&layers, 2, Layer::Theme);
    layers.variant = Some(&variant);
    check(&layers, 3, Layer::Variant);
    layers.preset = Some(&preset);
    check(&layers, 4, Layer::Preset);
    layers.overlays = &overlays;
    check(&layers, 6, Layer::Overlay(1));

    check(
        &Layers {
            user: Some(&user),
            ..layers
        },
        0,
        Layer::User,
    );
    user.components.scrollbar.radius = None;
    layers.user = Some(&user);
    check(&layers, 6, Layer::Overlay(1));
    assert_eq!(
        layers.resolve().unwrap().radii.editor,
        Some(Resolved {
            value: 8,
            source: Source::Global(Layer::User)
        })
    );
    assert_eq!(user.components.scrollbar.radius, None);
}

#[test]
fn selected_row_prefers_state_then_component_then_shape() {
    let base = layer("components.file_tree.selected.radius = 0");
    let user = layer("shape.radius = 7\ncomponents.file_tree.radius = 12");
    let mut layers = Layers::new(&base);
    layers.user = Some(&user);
    let row = layers.resolve().unwrap().radii.file_tree_selected;
    assert_eq!(
        row,
        Some(Resolved {
            value: 0,
            source: Source::State(Layer::Theme)
        })
    );
    let row = Layers::new(&user)
        .resolve()
        .unwrap()
        .radii
        .file_tree_selected;
    assert_eq!(
        row,
        Some(Resolved {
            value: 12,
            source: Source::Component(Layer::Theme)
        })
    );
}

#[test]
fn reject_bad_declarations_even_when_shadowed() {
    let user = layer("shape.radius = 0\ncomponents.scrollbar.radius = 0");
    for (path, value) in [
        ("shape.radius", "11"),
        ("components.scrollbar.radius", "13"),
        ("components.file_tree.selected.radius", "21"),
        ("components.checkbox.radius", "12.5"),
        ("components.mark.radius", "nan"),
    ] {
        let invalid = layer(&format!("{path} = {value}"));
        let mut layers = Layers::new(&invalid);
        layers.user = Some(&user);
        assert!(layers.resolve().unwrap_err().to_string().contains(path));
    }
    for source in [
        "shape.raduis = 1",
        "components.tab.selected.radius = 2",
        "layout.control_radius = 1",
    ] {
        assert!(toml::from_str::<StyleLayer>(source).is_err());
    }
}

#[test]
fn document_radii_accept_integers_and_fractions_without_rounding() {
    let theme =
        layer("shape.radius = 10\ncomponents.table.radius = 2.5\ncomponents.mark.radius = 0");
    let r = Layers::new(&theme).resolve().unwrap().radii;
    assert_eq!(r.table.unwrap().value, 2.5);
    assert_eq!(r.mark.unwrap().value, 0.0);
    assert_eq!(r.checkbox.unwrap().value, 10.0);
}

#[test]
fn border_width_overrides_are_independent_of_radius_and_style() {
    let theme = layer(
        "border.width = 2\ncomponents.editor.border_width = 0\ncomponents.sidebar.radius = 10",
    );
    let mut user =
        layer("border.width = 3.5\nborder.style = 'dashed'\ncomponents.editor.border_width = 1");
    let resolve = |user: &StyleLayer| {
        Layers {
            user: Some(user),
            ..Layers::new(&theme)
        }
        .resolve()
        .unwrap()
    };
    let values = resolve(&user);
    assert_eq!(values.editor_border_width.unwrap().value, 1.0);
    assert_eq!(values.sidebar_border_width.unwrap().value, 3.5);
    assert_eq!(
        values.border_style.unwrap().value,
        crate::BorderStyle::Dashed
    );
    assert_eq!(values.radii.sidebar.unwrap().value, 10);
    user.components.editor.border_width = None;
    let restored = resolve(&user).editor_border_width.unwrap();
    assert_eq!(restored.value, 0.0);
    assert_eq!(restored.source, Source::Component(Layer::Theme));
}
