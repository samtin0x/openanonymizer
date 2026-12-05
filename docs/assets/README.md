# README images

`logo`, `demo`, `eval`, `modes`, `card-model` and `card-piimark` (each `-light.svg` and `-dark.svg`) are the README's
header, redaction example, benchmark chart, Fast/Full example and the two Hugging Face cards, one file per
GitHub theme (the README picks one with `<picture>` and `prefers-color-scheme`). Each is a self-contained SVG: the
text is outlined glyphs, so it looks the same everywhere, and the animation is CSS inside the file, played once on
load for the logo and on a 9-second loop for the example (the chart is static), and turned off when the viewer asks for reduced motion.

The glyph outlines come from Space Grotesk Bold (the wordmark) and JetBrains Mono (the code), both under the SIL Open
Font License 1.1. The examples' outputs are what the engine returns for those texts (the Fast/Full example with the published model); the chart's numbers are the full test split of
PIIMark v1, as in the README's table, with the same axes and ideal box as the chart on openanonymizer.com, set in Space Grotesk, like the cards.
