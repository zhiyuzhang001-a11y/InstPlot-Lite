use crate::{
    ProcessingError, ProcessingMetadata, ProcessingOperation, ProcessingResult, center_values,
    denoise_values, local_flatten_values, normalize_values, remove_linear_background,
    remove_polynomial_background,
};
use instplot_core::DataSet;
use instplot_fitting as fitting;

/// The only dataset entry point for processing, previews and history replay.
/// Algorithms receive a compact snapshot of the current retained rows, never
/// the undo backing storage. Results are scattered back to original row IDs.
pub fn apply_to_dataset(
    dataset: &DataSet,
    y_column: usize,
    operation: &ProcessingOperation,
) -> Result<ProcessingResult, ProcessingError> {
    let input = RetainedInput::new(dataset)?;
    let output_column = match operation {
        ProcessingOperation::Formula {
            x_column,
            expression,
            ..
        } if fitting::formula_output_axis(expression)
            .map_err(|e| processing_error("formula", e.code, e.reason))?
            == fitting::FormulaAxis::X =>
        {
            *x_column
        }
        _ => y_column,
    };
    let mut result = apply_to_retained(&input, y_column, operation)?;
    if result.values.len() != input.rows.len() {
        return Err(processing_error(
            "processing",
            "invalid_result_length",
            "处理结果与保留行数不一致",
        ));
    }
    let mut values = dataset.columns[output_column].values.clone();
    for (&row, value) in input.rows.iter().zip(result.values) {
        values[row] = value;
    }
    result.values = values;
    Ok(result)
}

struct RetainedInput<'a> {
    dataset: &'a DataSet,
    rows: Vec<usize>,
}

impl<'a> RetainedInput<'a> {
    fn new(dataset: &'a DataSet) -> Result<Self, ProcessingError> {
        if dataset.alive.len() != dataset.row_count {
            return Err(processing_error(
                "processing",
                "length_mismatch",
                "删点状态与数据行数不一致",
            ));
        }
        let rows: Vec<_> = dataset.retained_rows().collect();
        if rows.is_empty() {
            return Err(processing_error(
                "processing",
                "no_finite_values",
                "没有保留的可处理数据点",
            ));
        }
        Ok(Self { dataset, rows })
    }

    fn column(&self, column: usize, axis: &str) -> Result<Vec<f64>, ProcessingError> {
        let values = &self
            .dataset
            .columns
            .get(column)
            .ok_or_else(|| {
                processing_error("processing", "missing_column", format!("{axis} 列不存在"))
            })?
            .values;
        if values.len() != self.dataset.row_count {
            return Err(processing_error(
                "processing",
                "length_mismatch",
                format!("{axis} 列与数据行数不一致"),
            ));
        }
        Ok(self.rows.iter().map(|&row| values[row]).collect())
    }
}

fn apply_to_retained(
    input: &RetainedInput<'_>,
    y_column: usize,
    operation: &ProcessingOperation,
) -> Result<ProcessingResult, ProcessingError> {
    let y = input.column(y_column, "Y")?;
    match operation {
        ProcessingOperation::AutoLinearBackground {
            x_column,
            zero_baseline,
        } => crate::remove_auto_linear_background(
            &input.column(*x_column, "X")?,
            &y,
            &[],
            *zero_baseline,
        ),
        ProcessingOperation::Center => center_values(&y),
        ProcessingOperation::CenterNormalize { top_n } => {
            let centered = center_values(&y)?;
            let midpoint = match centered.metadata {
                ProcessingMetadata::Center { midpoint } => midpoint,
                _ => unreachable!(),
            };
            let mut normalized = normalize_values(&centered.values, *top_n)?;
            if let ProcessingMetadata::Normalize {
                scale,
                top_n: actual_top_n,
                ..
            } = normalized.metadata
            {
                normalized.metadata = ProcessingMetadata::Normalize {
                    midpoint,
                    scale,
                    top_n: actual_top_n,
                };
            }
            Ok(normalized)
        }
        ProcessingOperation::LinearBackground {
            x_column,
            left,
            right,
            zero_baseline,
        } => remove_linear_background(
            &input.column(*x_column, "X")?,
            &y,
            &[],
            *left,
            *right,
            *zero_baseline,
        ),
        ProcessingOperation::PolynomialBackground {
            x_column,
            fit_min,
            fit_max,
            order,
        } => remove_polynomial_background(
            &input.column(*x_column, "X")?,
            &y,
            *fit_min,
            *fit_max,
            *order,
        ),
        ProcessingOperation::LocalFlatten {
            x_column,
            x1,
            x2,
            transition,
            anchor,
            strength,
        } => local_flatten_values(
            &input.column(*x_column, "X")?,
            &y,
            *x1,
            *x2,
            *transition,
            *anchor,
            *strength,
        ),
        ProcessingOperation::Denoise {
            window_length,
            polyorder,
            range,
        } => {
            let x = range
                .map(|(column, _, _)| input.column(column, "X"))
                .transpose()?;
            let x_range = range
                .zip(x.as_deref())
                .map(|((_, min, max), x)| (x, min, max));
            denoise_values(&y, *window_length, *polyorder, x_range)
        }
        ProcessingOperation::Formula {
            x_column,
            expression,
            a,
            b,
        } => {
            let x = input.column(*x_column, "X")?;
            let rows = input
                .rows
                .iter()
                .zip(x.iter().zip(&y))
                .map(|(&row, (&x, &y))| (row, x, y));
            let values = fitting::evaluate_formula_rows(expression, rows, *a, *b)
                .map_err(|e| processing_error("formula", e.code, e.reason))?;
            Ok(ProcessingResult {
                values,
                metadata: ProcessingMetadata::Formula {
                    expression: expression.clone(),
                    a: *a,
                    b: *b,
                },
            })
        }
    }
}

fn processing_error(
    operation: &'static str,
    code: &'static str,
    reason: impl Into<String>,
) -> ProcessingError {
    ProcessingError {
        operation,
        code,
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::{ProcessingMetadata, ProcessingOperation, apply_to_dataset};
    use instplot_core::{DataSet, DataSetKind, NumericColumn};
    use std::path::PathBuf;

    fn dataset(x: &[f64], y: &[f64]) -> DataSet {
        DataSet {
            source: PathBuf::from("processing.csv"),
            label: None,
            kind: DataSetKind::Source,
            plot_id: "test-processing".to_owned(),
            fit_link: None,
            encoding: "UTF-8".to_owned(),
            separator: ",".to_owned(),
            columns: vec![
                NumericColumn {
                    name: "x".to_owned(),
                    values: x.to_vec(),
                },
                NumericColumn {
                    name: "y".to_owned(),
                    values: y.to_vec(),
                },
            ],
            row_count: x.len(),
            alive: vec![true; x.len()],
        }
    }

    fn assert_close(actual: &[f64], expected: &[f64], tolerance: f64) {
        assert_eq!(actual.len(), expected.len());
        for (actual, expected) in actual.iter().zip(expected) {
            if expected.is_nan() {
                assert!(actual.is_nan());
            } else if expected.is_infinite() {
                assert_eq!(actual, expected);
            } else {
                assert!(
                    (actual - expected).abs() <= tolerance,
                    "{actual} != {expected}"
                );
            }
        }
    }

    #[test]
    fn every_operation_matches_physically_removed_rows_and_preserves_deleted_storage() {
        let x: Vec<_> = (0..361).map(|i| i as f64).collect();
        let y: Vec<_> = x
            .iter()
            .map(|x| 5.0 + (x * std::f64::consts::TAU / 180.0).cos() + 0.003 * x)
            .collect();
        let mut data = dataset(&x, &y);
        let deleted: Vec<_> = (0..361).filter(|i| i % 7 == 3).collect();
        data.delete_rows(&deleted);
        let keep: Vec<_> = data.retained_rows().collect();
        let compact = dataset(
            &keep.iter().map(|&i| x[i]).collect::<Vec<_>>(),
            &keep.iter().map(|&i| y[i]).collect::<Vec<_>>(),
        );
        for &i in &deleted {
            data.columns[0].values[i] = f64::NEG_INFINITY;
            data.columns[1].values[i] = f64::from_bits(0x7ff8000000000001);
        }
        let operations = [
            ProcessingOperation::Center,
            ProcessingOperation::CenterNormalize { top_n: 20 },
            ProcessingOperation::AutoLinearBackground {
                x_column: 0,
                zero_baseline: false,
            },
            ProcessingOperation::AutoLinearBackground {
                x_column: 0,
                zero_baseline: true,
            },
            ProcessingOperation::LinearBackground {
                x_column: 0,
                left: [0.0, 20.0],
                right: [340.0, 360.0],
                zero_baseline: true,
            },
            ProcessingOperation::PolynomialBackground {
                x_column: 0,
                fit_min: 0.0,
                fit_max: 360.0,
                order: 2,
            },
            ProcessingOperation::LocalFlatten {
                x_column: 0,
                x1: 100.0,
                x2: 300.0,
                transition: 10.0,
                anchor: crate::Anchor::Left,
                strength: 1.0,
            },
            ProcessingOperation::Denoise {
                window_length: 11,
                polyorder: 3,
                range: None,
            },
            ProcessingOperation::Denoise {
                window_length: 11,
                polyorder: 3,
                range: Some((0, 100.0, 300.0)),
            },
            ProcessingOperation::Formula {
                x_column: 0,
                expression: "a*y+b".into(),
                a: 2.0,
                b: 1.0,
            },
            ProcessingOperation::Formula {
                x_column: 0,
                expression: "a*x+b".into(),
                a: 2.0,
                b: 1.0,
            },
        ];
        for operation in operations {
            let output_column = if matches!(&operation, ProcessingOperation::Formula { expression, .. } if expression.contains('x'))
            {
                0
            } else {
                1
            };
            let result = apply_to_dataset(&data, 1, &operation).unwrap();
            let expected = apply_to_dataset(&compact, 1, &operation).unwrap();
            let actual: Vec<_> = keep.iter().map(|&i| result.values[i]).collect();
            assert_close(&actual, &expected.values, 1e-12);
            assert_eq!(result.metadata, expected.metadata, "{operation:?}");
            for &i in &deleted {
                assert_eq!(
                    result.values[i].to_bits(),
                    data.columns[output_column].values[i].to_bits(),
                    "{operation:?}"
                );
            }
        }
    }

    #[test]
    fn background_and_flatten_use_retained_finite_pairs_only() {
        let mut data = dataset(
            &[0.0, 1.0, 2.0, 3.0, 4.0],
            &[5.0, 7.0, 999.0, 11.0, f64::NAN],
        );
        data.delete_rows(&[2]);
        for operation in [
            ProcessingOperation::PolynomialBackground {
                x_column: 0,
                fit_min: 0.0,
                fit_max: 4.0,
                order: 1,
            },
            ProcessingOperation::LocalFlatten {
                x_column: 0,
                x1: 0.0,
                x2: 4.0,
                transition: 0.0,
                anchor: crate::Anchor::Left,
                strength: 1.0,
            },
        ] {
            let result = apply_to_dataset(&data, 1, &operation).unwrap();
            let level = if matches!(operation, ProcessingOperation::LocalFlatten { .. }) {
                5.0
            } else {
                0.0
            };
            assert_close(
                &result.values,
                &[level, level, 999.0, level, f64::NAN],
                1e-12,
            );
        }
    }

    #[test]
    fn denoise_uses_neighbors_after_deletion_without_creating_nan_gaps() {
        let mut data = dataset(
            &[0.0, 1.0, 1.5, 2.0, 3.0, 4.0],
            &[0.0, 1.0, 1000.0, 4.0, 2.0, 4.0],
        );
        data.delete_rows(&[2]);
        let result = apply_to_dataset(
            &data,
            1,
            &ProcessingOperation::Denoise {
                window_length: 5,
                polyorder: 1,
                range: None,
            },
        )
        .unwrap();
        assert_close(&result.values, &[0.4, 1.3, 1000.0, 2.2, 3.1, 4.0], 1e-12);
    }

    #[test]
    fn formulas_skip_deleted_domain_errors_and_report_original_row_numbers() {
        let mut data = dataset(&[10.0, 20.0, 30.0, 40.0], &[2.0, 0.0, 4.0, 0.0]);
        data.delete_rows(&[1, 3]);
        let operation = ProcessingOperation::Formula {
            x_column: 0,
            expression: "1/y".into(),
            a: 1.0,
            b: 0.0,
        };
        assert_close(
            &apply_to_dataset(&data, 1, &operation).unwrap().values,
            &[0.5, 0.0, 0.25, 0.0],
            0.0,
        );
        let x_operation = ProcessingOperation::Formula {
            x_column: 0,
            expression: "x*2".into(),
            a: 1.0,
            b: 0.0,
        };
        assert_close(
            &apply_to_dataset(&data, 1, &x_operation).unwrap().values,
            &[20.0, 20.0, 60.0, 40.0],
            0.0,
        );
        data.columns[1].values[2] = 0.0;
        let error = apply_to_dataset(&data, 1, &operation).unwrap_err();
        assert!(error.reason.contains("第 3 行"), "{error}");
    }

    #[test]
    fn invalid_masks_columns_and_no_retained_rows_fail_before_processing() {
        let original = dataset(&[0.0, 1.0], &[1.0, 2.0]);
        let mut data = original.clone();
        data.alive.clear();
        assert_eq!(
            apply_to_dataset(&data, 1, &ProcessingOperation::Center)
                .unwrap_err()
                .code,
            "length_mismatch"
        );
        data = original.clone();
        data.columns[1].values.pop();
        assert_eq!(
            apply_to_dataset(&data, 1, &ProcessingOperation::Center)
                .unwrap_err()
                .code,
            "length_mismatch"
        );
        data = original;
        data.delete_rows(&[0, 1]);
        assert_eq!(
            apply_to_dataset(&data, 1, &ProcessingOperation::Center)
                .unwrap_err()
                .code,
            "no_finite_values"
        );
    }

    #[test]
    fn center_ignores_deleted_extrema_at_small_measurement_scales() {
        let mut dataset = dataset(&[0.0, 1.0, 2.0, 3.0], &[-100e-6, -9e-6, 4e-6, 100e-6]);
        dataset.delete_rows(&[0, 3]);
        let result = apply_to_dataset(&dataset, 1, &ProcessingOperation::Center).unwrap();
        assert_close(&result.values, &[-100e-6, -6.5e-6, 6.5e-6, 100e-6], 1e-18);
        assert_eq!(dataset.alive, [false, true, true, false]);
        let ProcessingMetadata::Center { midpoint } = result.metadata else {
            panic!()
        };
        assert!((midpoint + 2.5e-6).abs() < 1e-18);
        dataset.columns[1].values = result.values;
        let repeated = apply_to_dataset(&dataset, 1, &ProcessingOperation::Center).unwrap();
        assert_close(&repeated.values, &dataset.columns[1].values, 1e-18);
    }

    #[test]
    fn normalization_ignores_deleted_points_in_both_center_and_scale() {
        let mut dataset = dataset(&[0.0, 1.0, 2.0, 3.0], &[-100.0, 2.0, 6.0, 100.0]);
        dataset.delete_rows(&[0, 3]);
        let result = apply_to_dataset(
            &dataset,
            1,
            &ProcessingOperation::CenterNormalize { top_n: 1 },
        )
        .unwrap();
        assert_close(&result.values, &[-100.0, -1.0, 1.0, 100.0], 0.0);
        assert_eq!(
            result.metadata,
            ProcessingMetadata::Normalize {
                midpoint: 4.0,
                scale: 2.0,
                top_n: 1
            }
        );
    }

    #[test]
    fn centering_rejects_curves_without_retained_finite_values() {
        let mut dataset = dataset(&[0.0, 1.0], &[1.0, f64::NAN]);
        dataset.delete_rows(&[0]);
        for operation in [
            ProcessingOperation::Center,
            ProcessingOperation::CenterNormalize { top_n: 20 },
        ] {
            let error = apply_to_dataset(&dataset, 1, &operation).unwrap_err();
            assert_eq!(error.code, "no_finite_values");
        }
    }

    #[test]
    fn dataset_normalize_preserves_legacy_gui_center_then_normalize_order() {
        let dataset = dataset(&[0.0, 1.0, 2.0], &[1.0, 2.0, 5.0]);
        let result = apply_to_dataset(
            &dataset,
            1,
            &ProcessingOperation::CenterNormalize { top_n: 20 },
        )
        .unwrap();
        assert_close(&result.values, &[-1.0, -1.0, 1.0], 1e-12);
        assert_eq!(
            result.metadata,
            ProcessingMetadata::Normalize {
                midpoint: 3.0,
                scale: -1.0 / 3.0,
                top_n: 3,
            }
        );
    }

    #[test]
    fn formula_uses_y_and_parameters_without_being_affected_by_missing_x() {
        let dataset = dataset(&[1.0, 2.0, f64::NAN], &[3.0, 4.0, 5.0]);
        let result = apply_to_dataset(
            &dataset,
            1,
            &ProcessingOperation::Formula {
                x_column: 0,
                expression: "a * y + b".to_owned(),
                a: 2.0,
                b: -1.0,
            },
        )
        .unwrap();
        assert_close(&result.values, &[5.0, 7.0, 9.0], 1e-12);
        assert_eq!(
            result.metadata,
            ProcessingMetadata::Formula {
                expression: "a * y + b".to_owned(),
                a: 2.0,
                b: -1.0,
            }
        );
    }

    #[test]
    fn formula_uses_x_without_being_affected_by_missing_y() {
        let dataset = dataset(&[1.0, 2.0, 3.0], &[10.0, f64::NAN, 30.0]);
        let result = apply_to_dataset(
            &dataset,
            1,
            &ProcessingOperation::Formula {
                x_column: 0,
                expression: "2 * x + 1".to_owned(),
                a: 1.0,
                b: 0.0,
            },
        )
        .unwrap();
        assert_close(&result.values, &[3.0, 5.0, 7.0], 1e-12);
    }

    #[test]
    fn formula_uses_the_actual_parameter_values_during_evaluation() {
        let dataset = dataset(&[1.0, 2.0], &[3.0, 4.0]);
        let result = apply_to_dataset(
            &dataset,
            1,
            &ProcessingOperation::Formula {
                x_column: 0,
                expression: "y / b".to_owned(),
                a: 1.0,
                b: 2.0,
            },
        )
        .unwrap();
        assert_close(&result.values, &[1.5, 2.0], 1e-12);
    }

    #[test]
    fn formula_supports_existing_functions_and_reports_invalid_rows() {
        let dataset = dataset(&[0.0, 1.0], &[0.0, 1.0]);
        let result = apply_to_dataset(
            &dataset,
            1,
            &ProcessingOperation::Formula {
                x_column: 0,
                expression: "sin(x) + sqrt(x)".to_owned(),
                a: 1.0,
                b: 0.0,
            },
        )
        .unwrap();
        assert_close(&result.values, &[0.0, 1.0 + 1.0_f64.sin()], 1e-12);

        let error = apply_to_dataset(
            &dataset,
            1,
            &ProcessingOperation::Formula {
                x_column: 0,
                expression: "x / (x - x)".to_owned(),
                a: 1.0,
                b: 0.0,
            },
        )
        .unwrap_err();
        assert_eq!(error.code, "formula_error");
        assert!(error.reason.contains("第 1 行"));
    }
}
