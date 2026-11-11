#!/usr/bin/env bash
# Refresh the committed fuzz seed corpus (issue #53).
#
# The corpus is fixture-derived: the schema documents in tests/fixtures plus
# the template `secretweaver init` writes, so the seeds are the shapes real
# users actually feed the parser. A handful of hand-written edge cases cover
# the paths fixtures do not (empty input, document markers, anchors and
# aliases, entity expansion, deep nesting, invalid UTF-8, binary noise).
#
# The script is idempotent — running it on a clean tree produces no diff — and
# it only ever touches files it owns (fixture_*, edge_*, seed_*); corpus files
# you add by hand are left alone.
#
#   scripts/fuzz_seed.sh
#
# Afterwards, consider minifying with `cargo fuzz cmin <target>` (needs a
# nightly toolchain) so the corpus stays small and diverse.
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

PARSER_CORPUS="fuzz/corpus/parse_schema"
GRAPH_CORPUS="fuzz/corpus/graph_model"

mkdir -p "$PARSER_CORPUS" "$GRAPH_CORPUS"
rm -f "$PARSER_CORPUS"/fixture_*.yaml "$PARSER_CORPUS"/edge_* "$GRAPH_CORPUS"/seed_*.bin

# ── 1. Fixture schemas ───────────────────────────────────────────
for fixture in tests/fixtures/schemas/*.yaml; do
  cp "$fixture" "$PARSER_CORPUS/fixture_$(basename "$fixture")"
done

# ── 2. The `secretweaver init` template ──────────────────────────
# Extracted from src/main.rs rather than copied by hand, so the seed cannot
# drift from what the CLI writes.
awk '
  /^    let template = r#"/ { capture = 1; sub(/^    let template = r#"/, ""); print; next }
  capture && /^"#;/         { capture = 0; next }
  capture                   { print }
' src/main.rs > "$PARSER_CORPUS/template_init.yaml"

# ── 3. Parser edge cases ─────────────────────────────────────────
: > "$PARSER_CORPUS/edge_empty.yaml"

cat > "$PARSER_CORPUS/edge_document_markers.yaml" <<'YAML'
---
version: "1"
project:
  name: "markers"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets: {}
...
YAML

# Anchors, aliases and a merge key: serde_yaml resolves these before the
# schema types see them, which is exactly the kind of input worth fuzzing.
cat > "$PARSER_CORPUS/edge_anchors_and_aliases.yaml" <<'YAML'
version: "1"
project:
  name: &project_name "anchored"
defaults: &defaults
  description: &description "shared"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
  staging:
    <<: *defaults
    providers:
      - type: env_file
        path: ".env.staging"
secrets:
  BASE: &base
    description: *description
    required: [local]
  DERIVED:
    <<: *base
    required: [local, staging]
    depends_on: [BASE]
YAML

# Alias expansion is the classic YAML denial-of-service shape ("billion
# laughs"). It must stay cheap for the parser; if it ever blows up, the fuzzer
# records a timeout/OOM artifact here.
cat > "$PARSER_CORPUS/edge_alias_expansion.yaml" <<'YAML'
version: "1"
project:
  name: "expansion"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  A: &a ["x", "x", "x", "x", "x", "x", "x", "x"]
  B: &b [*a, *a, *a, *a, *a, *a, *a, *a]
  C: &c [*b, *b, *b, *b, *b, *b, *b, *b]
  D: [*c, *c, *c, *c, *c, *c, *c, *c]
YAML

# Deep nesting: exercises the parser's depth handling rather than the schema
# types. Generated, because nobody wants to review 60 hand-written levels of
# indentation. Kept under libFuzzer's default max input size (see fuzz.sh) so
# the seed is actually loaded instead of skipped.
{
  echo "version: \"1\""
  echo "project:"
  echo "  name: \"deep\""
  echo "stages:"
  echo "  local:"
  echo "    providers:"
  echo "      - type: env_file"
  echo "        path: \".env.local\""
  echo "secrets:"
  echo "  KEY:"
  echo "    required: [local]"
  echo "    description:"
  for i in $(seq 1 60); do printf '%*s- x\n' "$((i + 4))" ''; done
} > "$PARSER_CORPUS/edge_deep_nesting.yaml"

# Tabs, inconsistent indentation, flow and block styles mixed: the malformed
# documents most likely to be written by a human.
printf 'version: "1"\nproject:\n\tname: "tabbed"\nstages:\n  local:\n    providers: [{type: env_file, path: ".env.local"}]\nsecrets:\n  KEY:\n    required:\n      - local\n' \
  > "$PARSER_CORPUS/edge_tabs_and_flow.yaml"

# A key containing a line break, written as a double-quoted escape so the parsed
# name is "a<LF>b". The product accepts that; what the seed asks is whether the
# *harness* can re-render it. `assert_graph_invariants` feeds every parsed name
# back through `schema_yaml`, so a scalar encoder that emits more than one line
# yields a document that cannot be spliced into a mapping — panicking on a name
# the parser had already accepted. Exercised by the blocking corpus replay, which
# is the only step in CI that runs this path (`fuzz_seed.sh` writes its seeds
# directly and never calls the helper, so the freshness gate cannot catch it).
cat > "$PARSER_CORPUS/edge_multiline_key.yaml" <<'YAML'
version: "1"
project:
  name: "multiline-key"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  "a\nb":
    description: "name contains a line break"
    required: [local]
  PLAIN:
    required: [local]
    depends_on: ["a\nb"]
YAML

# Names holding characters that `serde_json` leaves literal but YAML will not:
# U+2028/U+2029/U+0085 are *line breaks* to YAML (so the encoded scalar would
# span lines and the splice would fail exactly as the multiline seed above
# describes), and U+007F..=U+009F plus U+FFFE/U+FFFF are refused by YAML's reader
# outright. Each is written here as a double-quoted escape, so the parsed name
# holds the literal character — and libyaml then re-escapes it with YAML's own
# shorthand (\L, \P, \Nb, \x7F, \uFFFE), none of which is valid JSON, so the
# harness cannot borrow the round trip's encoding. This seed is what makes
# `yaml_scalar`'s extra escaping load-bearing rather than merely defensive.
cat > "$PARSER_CORPUS/edge_unicode_breaks.yaml" <<'YAML'
version: "1"
project:
  name: "unicode-breaks"
stages:
  local:
    providers:
      - type: env_file
        path: ".env.local"
secrets:
  "ls\u2028name":
    description: "U+2028 LINE SEPARATOR is a line break to YAML"
    required: [local]
  "ps\u2029name":
    description: "U+2029 PARAGRAPH SEPARATOR is a line break to YAML"
    required: [local]
  "nel\u0085name":
    description: "U+0085 NEL is a line break to YAML"
    required: [local]
  "del\u007fname":
    description: "U+007F..U+009F are refused by YAML's reader"
    required: [local]
  "apc\u009fname":
    description: "U+009F APC is refused by YAML's reader"
    required: [local]
  "nonchar\ufffename":
    description: "U+FFFE/U+FFFF are refused by YAML's reader"
    required: [local]
  PLAIN:
    required: [local]
    depends_on: ["ls\u2028name", "nonchar\ufffename"]
YAML

# Not UTF-8: the target returns early for these, and the seed keeps that path
# honest (it must never reach the YAML parser).
printf '\xff\xfe\x80\x81\x00\x41' > "$PARSER_CORPUS/edge_invalid_utf8.bin"

# Deterministic binary noise: a Park–Miller LCG, with each byte emitted by the
# shell's own printf as an octal escape.
#
# Deliberately *not* awk. `printf "%c", n` means "the byte n" in mawk but "the
# digits of n" in gawk, and mawk's answer also depends on the locale — so an
# awk version of this made the committed corpus depend on which awk the machine
# had, and CI (gawk) disagreed with a mawk workstation. Bash arithmetic is
# exactly 64-bit signed on every platform, and 48271 * 2147483646 never
# overflows it.
write_noise() { # write_noise <path> <length> <seed>
  local path="$1" length="$2" state=$(( $3 % 2147483647 )) i byte escapes=""
  if [ "$state" -le 0 ]; then state=$(( state + 2147483646 )); fi
  for ((i = 0; i < length; i++)); do
    state=$(( (state * 48271) % 2147483647 ))
    byte=$(( (state % 255) + 1 ))
    escapes+="$(printf '\\%03o' "$byte")"
  done
  printf '%b' "$escapes" > "$path"
}

write_noise "$PARSER_CORPUS/edge_binary_noise.bin" 64 1
write_noise "$PARSER_CORPUS/edge_binary_noise_long.bin" 512 7

# ── 4. Structured-target seeds ───────────────────────────────────
# graph_model reads its input through `arbitrary`, so the seeds are raw bytes,
# not YAML: lengths 1..=8 (every "take a u8" path) plus noise at the sizes
# libFuzzer likes to start from.
for length in 1 2 3 4 5 6 7 8; do
  write_noise "$GRAPH_CORPUS/seed_bytes_${length}.bin" "$length" "$((length * 13 + 5))"
done
for length in 16 32 64 128 256 1024; do
  write_noise "$GRAPH_CORPUS/seed_noise_${length}.bin" "$length" "$((length + 3))"
done

echo "Fuzz seed corpus refreshed:"
printf '  %s: %s seeds\n' "$PARSER_CORPUS" "$(find "$PARSER_CORPUS" -type f | wc -l | tr -d ' ')"
printf '  %s: %s seeds\n' "$GRAPH_CORPUS" "$(find "$GRAPH_CORPUS" -type f | wc -l | tr -d ' ')"
