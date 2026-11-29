# monoxide

<a href="https://pangpang-studio.github.io/monoxide/">
  <p>
    <img
      src="tools/playground/public/icon.svg"
      width="120"
      title="Monoxide Playground"
    />
  </p>
</a>

> A love letter to _[Iosevka]_.

[Iosevka]: https://github.com/be5invis/Iosevka

Monoxide is an experiment to build a monospaced typeface in Rust.

The immediate goal of monoxide is to create a typeface that can be used by its
makers to code monoxide itself.

After all, who doesn't love the ouroboros?

## Progress

<a href="https://pangpang-studio.github.io/monoxide/">
  <p>
    <img
      src="assets/banner.png"
      width="360"
      title="Monoxide Playground"
    />
  </p>
</a>

So far, we have achieved the first working version of:

- A Rust-based eDSL to describe the typeface design.
- A backend that can generate real TTF files.
- A hot-reloadable playground powered by Axum and Vue for editing the design
  and previewing the results in real time.
- An expanding set of glyphs that will hopefully cover our basic
  programming needs soon™.

To see more for yourself, here's the [monoxide playground][playground] :]

[playground]: https://pangpang-studio.github.io/monoxide/

## Development

Please make sure you have the following installed on your machine:

- A recent [Rust toolchain](https://rustup.rs) for most of the project.
  - [`dx`](https://crates.io/crates/dioxus-cli) v0.7+ is recommended for
    enabling live programming with `subsecond`-based hotpatching.
    Whenever possible, use the same `dx` version as monoxide's `dioxus-devtools`
    dependency.
- PNPM for the JavaScript part of the project, namely the WebUI.

Launching the playground is as simple as:

```console
> pnpm i
> cargo xtask dev
```

If you want to develop the WebUI at the same time, run:

```console
> cargo xtask dev --also-webui
```

And if you want to edit the Rust part outside of `monoxide-font`:

```console
> cargo xtask dev --watch
```

See `cargo xtask dev --help` for more knobs to tweak.

## Distribution

To generate a TTF file from the current design, run:

```console
> cargo run
```

The experimental variable font has axes for weight (`wght`), advance width
(`wdth`) and x-height (`XHGT`). With Python and FontTools installed, build it
from the same glyph definitions with

```console
> python3 tools/variable_font.py target/variable/Monoxide.ttf
```

The exporter traces the Spiro solver and the fitted Bézier stroke edges at
Regular. Each control point retains its calculation in terms of the design
parameters. If a solver pivot, convergence test or edge subdivision changes
at another location, that glyph gets a new trace. Filled unions keep their
overlapping contours through affine transforms, so each operand has its own
point layout. Stroke caps and folds are resolved during replay. A stroke
applied to a union follows its merged perimeter. FontTools packages the
resulting 27 instances as a variable TrueType font.

To generate a static playground build for e.g. GitHub Pages, run:

```console
> cargo xtask ssg
```
