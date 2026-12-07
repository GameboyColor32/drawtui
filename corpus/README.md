# Corpus

Small draw.io files drawn for this project, one per feature (Q19 in [architecture.md](../docs/architecture.md#decisions)). Each one is a snapshot test in `crates/core/tests/corpus.rs`, and a seed for the fuzz target.

- Keep each file to the feature it tests, and name the file after that feature.
- Never commit a real-world diagram, even one that looks harmless. Those are checked locally and stay private.

| File | Feature |
| --- | --- |
| `rectangle.drawio` | One labelled rectangle, uncompressed |
