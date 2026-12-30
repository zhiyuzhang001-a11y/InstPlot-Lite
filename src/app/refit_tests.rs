use super::linear_batch_tests::app;
use super::*;

fn change(app: &mut InstPlotLiteApp, expr: &str) {
    app.apply_processing(
        ProcessingOperation::Formula {
            x_column: app.x_column,
            expression: expr.to_owned(),
            a: 1.,
            b: 0.,
        },
        "公式",
    );
}

fn one() -> InstPlotLiteApp {
    let mut a = app();
    a.processing_settings.scope = ProcessingScope::Current;
    a.fit_settings.degree = 1;
    a
}

#[test]
fn missing_column() {
    let mut a = one();
    a.datasets[1].columns[1].name = "field".into();
    a.fit_settings.scope = FitScope::Selected;
    a.fit_settings.selected_datasets = vec![true, true];
    a.execute_fit();
    assert!(a.status.contains("缺失") && a.fit_results.overlays.is_empty());
}

#[test]
fn derived_x_undo() {
    let mut a = one();
    a.execute_fit();
    a.processing_settings.result_mode = ProcessingResultMode::Retain;
    change(&mut a, "x+10");
    a.undo();

    assert_eq!((a.x_column, a.y_column), (0, 1));
    a.redo();
    assert_eq!((a.x_column, a.y_column), (2, 1));
}

#[test]
fn derived_y_undo_status() {
    let mut a = one();
    a.execute_fit();
    a.processing_settings.result_mode = ProcessingResultMode::Retain;
    change(&mut a, "y+10");
    a.undo();
    assert!(!a.status.contains("失败"), "{}", a.status);
}

#[test]
fn derived_y_redo() {
    let mut a = one();
    a.execute_fit();
    a.processing_settings.result_mode = ProcessingResultMode::Retain;
    change(&mut a, "y+10");
    let expected = (a.x_column, a.y_column, a.active_fit_details());
    a.undo();
    a.redo();
    assert_eq!((a.x_column, a.y_column, a.active_fit_details()), expected);
}

#[test]
fn color_stability() {
    let mut a = one();
    a.fit_settings.scope = FitScope::Selected;
    a.fit_settings.selected_datasets = vec![true, true];
    a.execute_fit();
    let order = |s: &InstPlotLiteApp| {
        s.fit_results
            .overlays
            .iter()
            .map(|o| o.target.dataset_index)
            .collect::<Vec<_>>()
    };
    let expected = order(&a);
    let colors = |s: &InstPlotLiteApp| {
        s.fit_results
            .overlays
            .iter()
            .enumerate()
            .map(|(i, fit)| {
                (
                    fit.target.dataset_index.unwrap(),
                    crate::ui::plot_series::fit_color(fit, i),
                )
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let before = colors(&a);
    change(&mut a, "y+1");
    assert_eq!(order(&a), expected);
    a.pending_deletion = Some(PendingDeletion {
        dataset_index: 0,
        rows: vec![0, 1, 2],
        x_column: 0,
        y_column: 1,
    });
    a.apply_pending_deletion();
    assert_eq!(colors(&a)[&1], before[&1]);
    a.undo();
    assert_eq!(colors(&a), before);
}

#[test]
fn switched_dataset_without_derived_x_keeps_y_distinct() {
    let mut a = one();
    a.processing_settings.result_mode = ProcessingResultMode::Retain;
    change(&mut a, "x+10");
    a.datasets[1].columns.swap(0, 1);
    a.switch_dataset(1);
    assert_eq!((a.x_column, a.y_column), (0, 1));
}

#[test]
fn failed_new_edit_preserves_the_recoverable_fit_until_redo() {
    let mut a = one();
    a.processing_settings.result_mode = ProcessingResultMode::Retain;
    change(&mut a, "y+10");
    a.execute_fit();
    let previous = a.active_fit_details();
    a.undo();
    change(&mut a, "y/0");
    assert!(a.history.can_redo());
    a.redo();
    assert_eq!(a.active_fit_details(), previous);
}

#[test]
fn new_branch_should_not_revive_unrelated_model() {
    let mut a = one();
    a.processing_settings.result_mode = ProcessingResultMode::Retain;
    change(&mut a, "y+10");
    a.execute_fit();
    a.undo();
    assert!(a.fit_results.overlays.is_empty());
    change(&mut a, "y*y");
    assert!(a.fit_results.overlays.is_empty(), "{}", a.status);
}

#[test]
fn redo_shortcut() {
    let mut a = one();
    a.execute_fit();
    change(&mut a, "y+1");
    change(&mut a, "y+10");
    a.undo();
    assert_eq!(a.datasets[0].columns[1].values[0], 6.);
    let ctx = egui::Context::default();
    let mut frame = eframe::Frame::_new_kittest();
    let modifiers = egui::Modifiers::COMMAND | egui::Modifiers::MAC_CMD | egui::Modifiers::SHIFT;
    let mut input = egui::RawInput::default();
    input.events.push(egui::Event::Key {
        key: egui::Key::Z,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    });
    let mut output = ctx.run_ui(input, |ui| eframe::App::ui(&mut a, ui, &mut frame));
    output.textures_delta.clear();
    assert_eq!(a.datasets[0].columns[1].values[0], 16., "{}", a.status);
}

#[test]
fn batch_mixed_results_and_recovery() {
    let mut a = one();
    a.datasets[0].columns[0].values = vec![1., 2., 10., 11.];
    a.fit_settings.kind = FitKind::Power;
    a.execute_fit();
    a.active_dataset = 1;
    a.x_column = 1;
    a.y_column = 0;
    a.fit_settings.kind = FitKind::Polynomial;
    a.execute_fit();
    a.processing_settings.scope = ProcessingScope::Selected;
    change(&mut a, "-y");
    assert!(a.fit_exports_for_dataset(0).is_empty());
    assert_eq!(a.fit_exports_for_dataset(1).len(), 1);
    assert!((a.fit_exports_for_dataset(1)[0].points[0][1] + 5.).abs() < 1e-8);
    a.undo();
    assert_eq!(a.fit_results.overlays.len(), 2);
    a.redo();
    assert_eq!(a.fit_results.overlays.len(), 1);
}

#[test]
fn round_trip_csv_and_xlsx() {
    let mut a = one();
    a.execute_fit();
    change(&mut a, "y+10");
    for ext in ["csv", "xlsx"] {
        let path =
            std::env::temp_dir().join(format!("lite-refit-roundtrip-{}.{ext}", std::process::id()));
        let fits = a.fit_exports_for_dataset(0);
        data_export::save_retained_rows_selected_with_fits(&path, &a.datasets[0], &[0, 1], &fits)
            .unwrap();
        let data = data::read_data_file(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(data.len(), 2);
        assert_eq!(data[0].columns[1].values[0], 15.);
        assert!((data[1].columns[1].values[0] - 15.).abs() < 1e-8);
        let link = data[1].fit_link.as_ref().unwrap();
        assert_eq!(link.parent_dataset_id.as_deref(), Some("a"));
        assert_eq!(link.equation.as_deref(), Some(fits[0].equation));
    }
}

#[test]
fn too_few_points_after_delete() {
    let mut a = one();
    a.fit_settings.degree = 2;
    a.execute_fit();
    a.pending_deletion = Some(PendingDeletion {
        dataset_index: 0,
        rows: vec![1, 2],
        x_column: 0,
        y_column: 1,
    });
    a.apply_pending_deletion();
    assert!(a.fit_exports_for_dataset(0).is_empty());
    a.undo();
    assert_eq!(a.fit_results.overlays.len(), 1);
    a.redo();
    assert!(a.fit_results.overlays.is_empty());
}

#[test]
fn distinct_x_for_quadratic_after_processing() {
    let mut a = one();
    a.fit_settings.degree = 2;
    a.datasets[0].columns[0].values = vec![-2., -1., 1., 2.];
    a.datasets[0].columns[1].values = vec![4., 1., 1., 4.];
    a.execute_fit();
    assert_eq!(a.fit_results.overlays.len(), 1);
    change(&mut a, "x*x");
    let exports = a.fit_exports_for_dataset(0);
    assert!(
        exports.is_empty(),
        "x={:?}, {}, {:?}, mid={:?}",
        a.datasets[0].columns[0].values,
        a.status,
        a.active_fit_details(),
        exports.first().map(|f| f.points[f.points.len() / 2])
    );
}

#[test]
fn degenerate_custom_parameters() {
    let mut a = one();
    a.fit_settings.kind = FitKind::Custom;
    a.fit_settings.expression = "a*b*x".into();
    a.fit_settings.initial_parameters = "0,0".into();
    a.execute_fit();
    assert!(
        a.fit_results.overlays.is_empty(),
        "{}",
        a.fit_settings.message
    );
}

#[test]
fn mixed_batch_retained_columns() {
    let mut a = app();
    a.fit_settings.scope = FitScope::Selected;
    a.fit_settings.selected_datasets = vec![true, true];
    a.fit_settings.degree = 1;
    a.processing_settings.result_mode = ProcessingResultMode::Retain;
    a.processing_settings.scope = ProcessingScope::Current;
    change(&mut a, "y+10");
    a.y_column = 1;
    a.execute_fit();
    a.processing_settings.scope = ProcessingScope::Selected;
    change(&mut a, "y+100");
    let selected_name = &a.datasets[0].columns[a.y_column].name;
    let other_name = &a.datasets[1].columns.last().unwrap().name;
    assert_eq!(selected_name, other_name, "{}", a.status);
    for dataset in &a.datasets {
        let i = unique_column_index(dataset, selected_name).unwrap();
        assert_eq!(dataset.columns[i].values[0], 105.);
    }
    a.switch_dataset(1);
    assert_eq!((a.x_column, a.y_column), (1, 2));
    a.undo();
    assert_eq!((a.x_column, a.y_column), (1, 0));
    a.redo();
    assert_eq!((a.x_column, a.y_column), (1, 2));
    a.switch_dataset(0);
    assert_eq!((a.x_column, a.y_column), (0, 3));
    assert_eq!(a.active_fit_details().len(), 1);
}

#[test]
fn full_chain_overwrite_history() {
    let mut a = one();
    a.execute_fit();
    change(&mut a, "x+10");
    change(&mut a, "y+100");
    a.apply_processing(ProcessingOperation::Center, "对称");
    let point = |app: &InstPlotLiteApp| app.fit_exports_for_dataset(0)[0].points[0];
    for (x, y) in [(10., -10.), (10., 105.), (10., 5.), (0., 5.)] {
        let p = point(&a);
        assert!((p[0] - x).abs() < 1e-7 && (p[1] - y).abs() < 1e-7);
        a.undo();
    }
    for (x, y) in [(10., 5.), (10., 105.), (10., -10.)] {
        a.redo();
        let p = point(&a);
        assert!((p[0] - x).abs() < 1e-7 && (p[1] - y).abs() < 1e-7);
    }
}

#[test]
fn stationary_custom_after_processing() {
    let mut a = one();
    a.fit_settings.kind = FitKind::Custom;
    a.fit_settings.expression = "a*a*x".into();
    a.fit_settings.initial_parameters = "0".into();
    a.datasets[0].columns[1].values = vec![0., -1., -9., -10.];
    a.execute_fit();
    assert_eq!(a.fit_results.overlays.len(), 1);
    a.processing_settings.scope = ProcessingScope::Current;
    change(&mut a, "-y");
    assert!(a.status.contains("未能收敛"), "{}", a.status);
    assert!(a.fit_exports_for_dataset(0).is_empty());
    a.undo();
    assert_eq!(a.active_fit_details().len(), 1);
}
