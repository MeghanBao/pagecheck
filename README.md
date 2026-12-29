# pagecheck

**A completeness gate for scanned documents.** Before an old paper file is
archived, `pagecheck` inspects the raw scan and answers one question per
document: *can I trust this capture is whole?*

It returns a conservative three-state verdict and a human review queue — and it
**never claims `COMPLETE` without positive evidence**.

| Verdict | Meaning |
|---|---|
| `INCOMPLETE` | A concrete defect was found — the scan is not a faithful capture. |
| `UNKNOWN` | No defect found, but completeness is not *proven* (page numbers unreadable, OCR off, or only some pages numbered). The honest default for a clean but unverifiable scan. |
| `COMPLETE` | Positive proof the scan is whole: every page is numbered, the numbers are contiguous, and they agree with any stated total (`von Y`). |

Most tools stop at "extract the text" or "archive it". `pagecheck` owns the
step everyone skips: the **verification gate between scanning and archiving**.
It is meant to sit *in front of* an archiver like Paperless-ngx — it does not
extract, OCR, or file; it decides what a human needs to look at.

## What it checks (MVP — deterministic, OCR-free, offline)

- **Blank / near-blank pages** — accidental blanks or a failed capture.
- **Low resolution** — scans below an archival-quality pixel floor.
- **Possible crop** — content bleeding into an image edge.
- **Duplicate pages** — a double feed (the same sheet captured twice), via a
  256-bit average hash.
- **Skew** — pages rotated beyond a threshold, via projection-profile analysis.

These run locally over a whole batch, with no model and no network.

## Page-number verification (the `COMPLETE` check)

A scan with no detected defects is still only `UNKNOWN` — a page could silently
be missing. To reach `COMPLETE`, pagecheck reads the page numbers from each
page's header/footer and proves the sequence is whole. It understands German
archival forms: `Seite 3 von 12`, `Seite 3/12`, `Blatt 3`, `S. 3`,
dash-wrapped `- 3 -`, and roman numerals.

- A contiguous run across **every** page (matching any stated `von Y`) → `COMPLETE`.
- A numbering gap, or fewer pages than the stated total → `INCOMPLETE`.
- Numbers unreadable / partial → stays `UNKNOWN`.

This step is **optional** and uses the external [`tesseract`](https://github.com/tesseract-ocr/tesseract)
CLI (`-l deu`). If tesseract is not installed, pagecheck says so and simply
never emits `COMPLETE` — it does not guess.

```bash
# macOS
brew install tesseract tesseract-lang   # includes the 'deu' model
```

The core binary has **no build-time system dependency** — tesseract is only
needed at runtime, and only for this check. That keeps `pagecheck` a single
Rust binary you can drop on a client's machine.

## Usage

```bash
# one document = one sub-directory of page images; loose images = one document
pagecheck /path/to/scans
pagecheck /path/to/scans --json        # machine-readable, for pipelines
pagecheck /path/to/scans --verbose     # list every page, not just flagged ones
pagecheck /path/to/scans --min-side-px 1500
pagecheck /path/to/scans --lang eng    # OCR language for page numbers (default: deu)
pagecheck /path/to/scans --no-ocr      # skip page-number OCR entirely
pagecheck /path/to/scans --split       # split a batch into separate documents
pagecheck scan.pdf                     # a PDF is rasterised and checked too
```

Try it with generated fixtures:

```bash
cargo run --example make_fixtures
cargo run -- sample_scans
```

```
pagecheck — 3 document(s)

[INCOMPLETE] Akte-001  (5 page(s))
    page_03.png — blank page (ink 0.00%)
    page_04.png — low resolution (600x800)
    page_05.png — possible crop at bottom+right edge(s)
[UNKNOWN] Akte-002  (2 page(s))  — no defects found; completeness not verified
[INCOMPLETE] Akte-003  (2 page(s))
    scan2.png — duplicate of scan1.png

Summary: 0 complete, 2 incomplete, 1 unknown
Review queue (needs a human): Akte-001, Akte-002, Akte-003
```

## Batch splitting (`--split`)

When one folder holds several documents back-to-back, `--split` divides it at
two reliable signals: **blank separator pages** (consumed as dividers) and
**page-number resets** (an arabic `1` after a higher number — needs OCR). It is
heuristic and opt-in; each resulting document is reported separately.

## PDF input

Point pagecheck at a `.pdf` (or a folder containing PDFs) and each is
rasterised and run through the same gate. Like OCR, this is **optional and
external**: it shells out to poppler's `pdftoppm` rather than linking a PDF
engine, so the core stays a single dependency-free binary. No `pdftoppm` → PDFs
are skipped with a note.

```bash
brew install poppler   # provides pdftoppm
```

## Roadmap

- ~~Page-number verification (German-aware) — unlocks `COMPLETE`~~ ✅
- ~~Document-boundary detection for batch scans~~ ✅
- ~~PDF input~~ ✅
- ~~Deskew / rotation detection~~ ✅
- Text-vs-scanned PDF classification (skip the gate on born-digital PDFs).
- Confidence scores on each finding.

---

## Deutsch

**pagecheck** ist ein **Vollständigkeits-Gate für gescannte Dokumente.** Bevor
eine alte Papierakte archiviert wird, prüft `pagecheck` den Rohscan und
beantwortet pro Dokument eine Frage: *Kann ich darauf vertrauen, dass dieser
Scan vollständig ist?*

Es liefert ein bewusst vorsichtiges Drei-Zustands-Urteil und eine
Prüf-Warteschlange — und meldet **niemals `COMPLETE` ohne positiven Nachweis**:

- `INCOMPLETE` — ein konkreter Mangel wurde gefunden.
- `UNKNOWN` — kein Mangel gefunden, aber Vollständigkeit ist nicht *bewiesen*
  (ehrlicher Normalfall für einen sauberen Scan).
- `COMPLETE` — positiver Nachweis der Vollständigkeit (Seitenzahl-Prüfung, geplant).

Geprüft wird (MVP, deterministisch, ohne OCR, offline): **leere Seiten,
niedrige Auflösung, mögliche Beschnitte, doppelt eingezogene Seiten.** Alles
läuft lokal als eine einzige Rust-Binärdatei — gedacht als Gate *vor* einem
Archivierer wie Paperless-ngx, nicht als dessen Ersatz.
