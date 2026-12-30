# InstPlot Lite developer guide

> [!NOTE]
> 普通用户请阅读仓库首页的[中文下载与使用说明](../README.md)，并从
> [Releases](https://github.com/zhiyuzhang001-a11y/InstPlot-Lite/releases) 下载安装包。
> 本页用于源码构建、自动验证和实现细节。

InstPlot Lite is a small native Rust edition of InstPlot. It focuses on importing
instrument text data, drawing basic curves, zooming and panning, deleting points,
undo/redo, lightweight numerical processing, and exporting cleaned data.

InstPlot Lite is the current end-user product. The historical Python source,
algorithms, plans, and tests now live in the separate
[InstPlot Python 原版](https://github.com/zhiyuzhang001-a11y/InstPlot)
repository.

## Development

```sh
cargo run
cargo test --workspace --locked
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo build --release --locked --package instplot-lite
```

## Source layout

The desktop binary keeps lifecycle and cross-feature coordination in
`src/app.rs`. File importing and screenshot coordination live in `src/app/`.
UI modules under `src/ui/` render the main frame, tool windows, plot series and
plot interactions; they return explicit actions or responses instead of
performing file I/O, numerical processing, history mutation or persistent
application changes. Persistent fit overlays and their source associations are
stored in `src/session.rs`.

Numerical and file-format behavior remains in the workspace crates:

- `instplot-core`: dataset model and point operations.
- `instplot-io`: text/Excel import and all data export formats.
- `instplot-processing`: processing algorithms and formula evaluation.
- `instplot-fitting`: fit models, custom expressions and fit-result formatting.

See [the consolidation design](CODE_CONSOLIDATION_PLAN.md) and
[its execution record](CODE_CONSOLIDATION_EXECUTION.md) before changing these
boundaries. UI-only refactors must preserve user-visible behavior and keep the
action flow directed from `app` to `ui`.

## Current working data

`DataSet.columns` contains undo backing storage, including deleted rows. It is
not an analysis input. `DataSet::retained_rows()` defines the current working
rows in their original order; `row_points()` also requires finite X/Y values
for fitting and selection. Default ranges use `retained_column_range()`.

Every processing action, preview and history replay must use
`instplot_processing::apply_to_dataset`. Its `RetainedInput` validates shapes,
reads the latest selected columns and compacts retained rows before dispatching
any algorithm. Missing cells remain missing; deleted rows do not become NaN
gaps in a smoothing window. Results are mapped back to original row IDs, with
excluded cells preserved bit for bit. X formulas map back into the X column,
and formula errors retain original source row numbers. Do not call a numerical
kernel on raw dataset columns from a UI or history path.

After edits, `invalidate_derived_state` discards stale previews and automatically
recomputes affected in-session fits. Each successful manual fit retains its own
recipe: model, custom expression/initial parameters, exact columns, optional raw
X/Y filters and X-unit conversion. Later changes to the fitting window do not
alter that recipe. Unchanged curves/columns keep their results. Retain-column
processing copies the relevant recipe to the derived coordinates. Undo/redo and
point deletion use the same refresh path. A failed refresh reports its reason,
removes the stale overlay from both display and export, but keeps the recipe so
undo or a subsequent edit can recover it. Clearing fits also clears recipes.
Processing explicitly requests a root-viewport repaint after applying changes.
Batch processing reserves one derived column name across the selected datasets.
Undo restores the source axis and suspends the removed column’s fit until redo.
A new successful edit discards those suspended recipes before reusing any names.
Fit colors follow the source dataset even if another fit temporarily fails.
Polynomial fits require full column rank. Nonlinear fits check residuals and
stationarity, rejecting stalled solves rather than exporting the last iterate.
Imported fit points without an in-session model recipe are not reverse-engineered
into a new model; automatic refitting applies to fits performed in this session.

The processing regression suite compares every action against physically
removed rows and checks deleted-cell preservation, smoothing neighbors, formula
domain errors, and X output. App tests cover current-column chains, batch
processing in both result modes, undo/redo, default ranges, automatic refitting,
per-fit settings, domain failures and export freshness.

## One-command release

After committing and pushing the version bump and
`docs/RELEASE_NOTES_vX.Y.Z.md`, dispatch the complete release pipeline with:

```sh
scripts/release.sh
```

The command requires that release-relevant files are committed: application
code, assets, packaging, CI configuration, manifest files, and release notes.
Unrelated local drafts and temporary data do not block a release. It validates
that local `main` matches `origin/main`, derives the tag from `Cargo.toml`, and
hands the release to GitHub Actions. It then exits; the computer does not need
to remain awake. GitHub independently builds and tests all supported packages,
creates the version tag and prerelease, publishes the signed Windows update to
OSS, and verifies the public download. It starts immediately: if the same
commit still has an ordinary push quality run in progress, the script cancels
that duplicate run because the release workflow performs the complete set of
checks itself. Ordinary pushes run quality checks only,
so release packages are no longer built twice.

To exercise all installer and updater checks without publishing anything, run
the `InstPlot Lite` workflow manually with `validate_packages` enabled and leave
`release_tag` empty. This uploads temporary workflow artifacts only; it does not
create a tag or GitHub Release and does not update OSS.
For a quicker updater or installer iteration, enable `validate_windows` instead;
that runs the release gate and complete Windows installer tests only.

## Download

The [v0.3.12 unsigned preview release](https://github.com/zhiyuzhang001-a11y/InstPlot-Lite/releases/tag/v0.3.12)
provides native installers for Windows x64, Apple Silicon Macs, and Linux x64.
macOS Intel builds are no longer maintained as of v0.3.1. End users do not need
Rust, Cargo, Python, or a terminal.

- Windows 10/11: download and run the Setup EXE.
- macOS on Apple Silicon: download the arm64 DMG, open it, and drag
  **InstPlot Lite** to Applications.
- Debian/Ubuntu: download and open the DEB with the graphical package manager.
- Other compatible x64 Linux systems: use the portable tar archive.

Uninstallation is clean because InstPlot Lite does not create a user database,
saved settings, logs, or application caches. On Windows, uninstall it from
**Settings > Apps**; on macOS, move **InstPlot Lite.app** to the Trash; on
Debian/Ubuntu, use the graphical package manager's **Remove** action; for the
portable Linux archive, delete its extracted folder.

Every native package includes the project MIT license, a consolidated
third-party notice, and the complete SIL Open Font License texts for both
bundled font subsets. The macOS DMG exposes these in its `Licenses` folder and
keeps a copy inside the installed app; Windows and Linux install the same files
alongside the application documentation.

The preview packages are not yet signed with Apple and Microsoft developer
certificates, so macOS Gatekeeper or Windows SmartScreen may display a warning
on first launch. Checksums are published with the release notes.

## Current workflow

- On ordinary desktop widths, dataset and X/Y selectors live in a compact left
  sidebar so the plot remains balanced vertically. Narrow windows automatically
  switch back to horizontal controls.
- Click **打开文件**, or drag TXT, CSV, DAT, TSV, XLSX, or legacy XLS files
  into the window. Each numeric worksheet in a multi-sheet Excel workbook is
  loaded as an independent dataset; empty and notes-only worksheets are skipped.
- Choose the numeric X and Y columns; curves default to same-color lines with
  clearly visible point markers.
- Use the wheel to zoom and right-button drag to pan.
- A short left-click shows `(x, y)` at the bottom of the window. Near a data
  point it snaps to the point and requests deletion confirmation; left-drag
  selects a rectangle. Use the toolbar or Command/Ctrl+Z to undo.
- Click **数据处理** for the reference application's center,
  center-then-normalize, polynomial background removal, local flattening, and
  Savitzky–Golay denoising operations in a movable native tool window.
  Processing can overwrite the selected source column (the default) or retain
  a derived column, and can target the current curve or an explicit
  multi-selection. Local flattening removes the fitted linear slope inside a
  chosen X interval while preserving the selected anchor position.
  **智能线性去背景** defaults to a no-segmentation preview. It jointly fits a
  straight trend and a sinusoid using weighted QR / Huber reweighting, searching
  1.5–6 cycles over the actual X span (at least 12 sampled points per cycle).
  The reported period uses original X units; no degree or physical-unit
  assumption is made from a filename. Only finite, alive points estimate the
  model. The fit is deterministically bounded to 1500 sampled points; correction
  retains every row. A weak periodic model, boundary optimum, degenerate X or
  insufficient points rejects the operation without modifying any curve.
  The model must improve trimmed residual loss over a robust straight-line fit
  and have clear periodic amplitude. This is a heuristic suitability gate, not
  a statistical confidence interval or proof of physical background. Preview
  shows the estimated line, corrected signal, period, drift and residual scale;
  small drift is explicitly flagged. Default correction subtracts only slope
  about minimum X, optional zeroing also removes the model's constant baseline.
  Applying requires a fresh preview with identical target, values, masks and
  columns; batch processing is atomic and rejects all if any target fails.
  **高级：手动参考区** optionally connects the median X/Y representatives
  of two non-overlapping user-selected reference windows. Only finite, alive
  points estimate the background; row order and missing values are retained.
  The references must represent the same physical signal state (for angular
  sweeps, the same phase), not a peak and a valley. Endpoint 5% windows are only
  initial suggestions, not automatic baseline detection. Default correction
  subtracts only the slope about the left representative; optional zeroing
  also subtracts its Y level. The user must preview the original/background
  and corrected curve before applying. Changes to data, columns, masks or
  parameters invalidate the preview. Batch correction remains atomic and
  undoable; each selected curve estimates its own reference line. This mode
  is not a generic automatic baseline detector or a substitute for checking
  whether the reference regions contain real signal. Existing interval-wide
  polynomial fitting remains available as an advanced mode (default degree 1).
- Click **曲线拟合** for polynomial (degree 1–10), exponential, logarithmic,
  power-law, or custom-expression fitting. The movable fit window supports the
  active curve or an explicit multi-selection whose curves are fitted
  independently, plus optional X/Y ranges and degree/radian conversion. It
  reports the equation, R², and retained point count, then draws each fitted
  curve directly on the matching main-plot coordinates. The fitting
  implementation is native Rust and does not require Python or SciPy.
- Click **导出图片** to save the complete plot as a white-background PNG with
  black tick values and labels, X/Y axis labels, and the legend, but excluding
  application controls.
- Open **导出数据…** to export the current dataset as CSV, XLSX, TSV, or
  tab-delimited TXT. All datasets can be exported either to one XLSX workbook
  with one worksheet per dataset, or to separate CSV/TSV/TXT files in a chosen
  folder. Batch text export generates unique names and never overwrites an
  existing file.

The text importer accepts UTF-8, UTF-16, and common GBK encodings. Rows whose
field count does not match the detected header are rejected with a line number
instead of silently shifting column names onto the wrong data. Excel import and
export are implemented in native Rust and do not require Python or Microsoft
Excel.

Large curves are reduced to screen-sized min/max buckets only for rendering,
so narrow peaks remain visible. The complete retained arrays are still used for
data export, point hit-testing, and rectangle deletion.

For automated development checks, a build can load a file and export a plot
without manual dialog interaction:

```sh
cargo run -- --open tests/fixtures/smoke.csv --export-plot /tmp/instplot-smoke.png
cargo run -- --check test_files/CoGd.txt
```

## Fonts

The interface uses two bundled font subsets, so users do not need to install
Arial or any other system font:

- `InstPlotSans-Latin.ttf` is a 117 KiB subset derived from Liberation Sans
  2.1.5. It is the primary proportional interface font and is metrically
  compatible with Arial. Because “Liberation” is a Reserved Font Name, the
  modified subset is named “InstPlot Sans”. Its SIL Open Font License 1.1 text
  is included at `assets/OFL-Liberation.txt`.
- `InstPlotSansSC-Level1.otf` is a size-optimized subset of Noto Sans SC and is
  used as the Chinese fallback. Its SIL Open Font License 1.1 text is included
  at `assets/OFL.txt`.

The Liberation Sans source version is 2.1.5 from the
[official Liberation Fonts project](https://github.com/liberationfonts/liberation-fonts/tree/2.1.5).
The bundled binary was obtained from Debian's
[`fonts-liberation2` package](https://packages.debian.org/bookworm/fonts-liberation2),
subset to the interface's Latin, punctuation, symbol, and mathematical ranges,
and renamed as required by the license. The original package SHA-256 is
`35ffaa54f117e633e89a5da89af235a073b34dbe582726fbf6989568f7fd9bda`;
the bundled subset SHA-256 is
`25e940e1e5275125303bf31c427feb94b98eb563ebe0451a3b2a65b31fe8da18`.
