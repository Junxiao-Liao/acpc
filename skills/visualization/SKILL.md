---
name: visualization
description: Produce clear, self-contained HTML, SVG, and Mermaid diagrams that preview cleanly inside the acpc sandbox.
---

# Visualization

When asked for charts, diagrams, or visual explanations, emit clean fenced blocks (`mermaid`, `svg`, or `html`) that render offline with zero external network assets or scripts.

## Guidelines

- Prefer `mermaid` for flowcharts, sequence diagrams, state machines, class diagrams, and ER diagrams; quote labels containing parentheses or punctuation.
- Prefer self-contained inline `svg` with explicit `viewBox`, readable typography, and high-contrast accessible palettes for charts and schematic figures.
- Prefer semantic static `html` with embedded `<style>` and native `<details>` for interactive tables, cards, and layout comparisons; omit `<script>` tags and remote URLs.
- Keep data tables concise and also provide a `csv` or `json` block when structured raw data is useful.
