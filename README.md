# pagecheck

**A completeness gate for scanned documents.** Before an old paper file is
archived, `pagecheck` inspects the raw scan and answers one question per
document: *can I trust this capture is whole?*

It returns a conservative three-state verdict and a human review queue — and it
**never claims `COMPLETE` without positive evidence**.

| Verdict | Meaning |
|---|---|
| `INCOMPLETE` | A concrete defect was found — the scan is not a faithful capture. |
| `UNKNOWN` | No defect found, but completeness is not *proven* (e.g. a page could still be missing). The honest default for a clean scan. |
| `COMPLETE` | Positive proof the scan is whole. Reserved for page-sequence verification (roadmap). |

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

Everything runs locally over a whole batch, with no model and no network — it
ships as a single Rust binary, which matters when it has to run on a client's
machine.

## Usage

```bash
# one document = one sub-directory of page images; loose images = one document
pagecheck /path/to/scans
pagecheck /path/to/scans --json        # machine-readable, for pipelines
pagecheck /path/to/scans --verbose     # list every page, not just flagged ones
pagecheck /path/to/scans --min-side-px 1500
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

## Roadmap

- **Page-number verification** (OCR, German-aware: `Seite X von Y`, `Blatt X`,
  roman numerals) — the check that unlocks a real `COMPLETE` verdict.
- **Document-boundary detection** for mixed batch scans.
- **PDF input** (classify text-vs-scanned via an existing extractor, then run
  the same gate).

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
