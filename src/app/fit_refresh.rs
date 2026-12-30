use super::*;

impl InstPlotLiteApp {
    // While redo is possible the missing derived columns may come back.
    // A new edit discards that branch, including its dormant model settings.
    pub(super) fn discard_abandoned_fits(&mut self) {
        if self.history.can_redo() {
            self.fit_results
                .recipes
                .retain(|recipe| recipe.inputs_present(&self.datasets));
        }
    }

    pub(super) fn store_fit_recipe(&mut self, recipe: FitRecipe) {
        if let Some(existing) = self
            .fit_results
            .recipes
            .iter_mut()
            .find(|old| old.target == recipe.target)
        {
            *existing = recipe;
        } else {
            self.fit_results.recipes.push(recipe);
        }
    }

    pub(super) fn append_fit_status(&mut self, message: Option<String>) {
        if let Some(message) = message {
            self.status.push('；');
            self.status.push_str(&message);
        }
    }

    pub(super) fn refresh_changed_fits(
        &mut self,
        changes: &[(usize, Option<String>)],
    ) -> Option<String> {
        let affected = |target: &FitTarget| {
            changes.iter().any(|(index, column)| {
                self.datasets.get(*index).is_some_and(|dataset| {
                    target.source_dataset_ids.contains(&dataset.plot_id)
                        && column.as_ref().is_none_or(|name| {
                            name == &target.x_column_name || name == &target.y_column_name
                        })
                })
            })
        };
        let recipes: Vec<_> = self
            .fit_results
            .recipes
            .iter()
            .filter(|recipe| affected(&recipe.target))
            .cloned()
            .collect();
        if recipes.is_empty() {
            return None;
        }
        let mut updated = 0;
        let mut failures = Vec::new();
        let mut details = Vec::new();
        for recipe in recipes {
            // Undoing an added column intentionally removes its fit. Keep the
            // recipe for redo, without reporting the removal as a fit error.
            if !recipe.inputs_present(&self.datasets) {
                self.fit_results
                    .overlays
                    .retain(|o| o.target != recipe.target);
                continue;
            }
            match self.fit_from_recipe(&recipe) {
                Ok(overlay) => {
                    details.push(format!(
                        "{}：{}，R² = {:.6}",
                        overlay.name, overlay.equation, overlay.r2
                    ));
                    store_fit_overlay(&mut self.fit_results.overlays, overlay);
                    updated += 1;
                }
                Err(error) => {
                    self.fit_results
                        .overlays
                        .retain(|o| o.target != recipe.target);
                    let name = recipe
                        .target
                        .dataset_index
                        .and_then(|i| self.datasets.get(i))
                        .map(data::DataSet::display_name)
                        .unwrap_or_default();
                    failures.push(format!("{name} · {}：{error}", recipe.target.y_column_name));
                }
            }
        }
        if updated == 0 && failures.is_empty() {
            self.fit_settings.message.clear();
            return None;
        }
        let summary = if failures.is_empty() {
            format!("已自动更新 {updated} 条拟合曲线")
        } else {
            format!(
                "自动拟合：{updated} 条成功，{} 条失败（不显示过期结果）：{}",
                failures.len(),
                failures.join("；")
            )
        };
        self.fit_settings.message = format!("{summary}\n{}", details.join("\n"));
        Some(summary)
    }

    fn fit_from_recipe(&self, recipe: &FitRecipe) -> Result<FitOverlay, String> {
        let [source_id] = recipe.target.source_dataset_ids.as_slice() else {
            return Err("无法确定拟合的原始曲线".to_owned());
        };
        let index = recipe.target.dataset_index.ok_or("原始曲线不存在")?;
        let dataset = self
            .datasets
            .get(index)
            .filter(|dataset| &dataset.plot_id == source_id)
            .ok_or("原始曲线不存在")?;
        let column = |name: &str, original_index: usize| {
            if dataset
                .columns
                .get(original_index)
                .is_some_and(|col| col.name == name)
            {
                return Ok(original_index);
            }
            unique_column_index(dataset, name).ok_or_else(|| format!("列“{name}”不存在或重名"))
        };
        let x_column = column(&recipe.target.x_column_name, recipe.x_column)?;
        let y_column = column(&recipe.target.y_column_name, recipe.y_column)?;
        let (mut x, mut y) = (Vec::new(), Vec::new());
        for (_, [raw_x, raw_y]) in dataset.row_points(x_column, y_column) {
            if recipe
                .x_range
                .is_some_and(|[a, b]| !is_inside_range(raw_x, a, b))
                || recipe
                    .y_range
                    .is_some_and(|[a, b]| !is_inside_range(raw_y, a, b))
            {
                continue;
            }
            x.push(raw_x * recipe.x_multiplier);
            y.push(raw_y);
        }
        if x.len() < 2 {
            return Err("原拟合范围内至少需要两个有效保留点".to_owned());
        }
        let mut result =
            fitting::fit_values(&x, &y, &recipe.method).map_err(|error| error.reason)?;
        for point in &mut result.points {
            point[0] /= recipe.x_multiplier;
        }
        let mut target = recipe.target.clone();
        target.dataset_index = Some(index);
        Ok(FitOverlay {
            name: format!(
                "{} · {}/{} 拟合 · R²={:.4}",
                dataset.display_name(),
                target.x_column_name,
                target.y_column_name,
                result.r2
            ),
            points: result.points,
            r2: result.r2,
            equation: result.equation,
            display_equation: result.display_equation,
            target,
        })
    }
}

impl FitRecipe {
    fn inputs_present(&self, datasets: &[data::DataSet]) -> bool {
        self.target
            .dataset_index
            .and_then(|i| datasets.get(i))
            .is_some_and(|d| {
                [&self.target.x_column_name, &self.target.y_column_name]
                    .iter()
                    .all(|name| d.columns.iter().any(|col| &col.name == *name))
            })
    }
}
