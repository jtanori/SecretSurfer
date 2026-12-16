#!/usr/bin/env bash
# Read-only scan of added lines in the branch diff against the selected base.
set -u

base=${1:-origin/main}
if ! git rev-parse --verify "$base" >/dev/null 2>&1; then
  printf 'error: base ref not found: %s\n' "$base" >&2
  exit 2
fi

failures=0
warned=0
current_file=
current_line=0
in_test_cfg=0
lock_changed=0
manifest_changed=0

is_excluded_test_path() {
  case "$1" in
    tests/*|*/tests/*|examples/*|*/examples/*|benches/*|*/benches/*|build.rs|*/build.rs|*_test.rs|tests.rs|*/tests.rs) return 0 ;;
    *) return 1 ;;
  esac
}

# Paths changed in the diff are also used for the lockfile warning.
changed=$(git diff --name-only "$base...HEAD" -- 2>/dev/null) || { echo "error: git diff failed for $base...HEAD" >&2; exit 2; }
while IFS= read -r path; do
  case "$path" in Cargo.lock) lock_changed=1 ;; Cargo.toml|*/Cargo.toml) manifest_changed=1 ;; esac
done <<EOF
$changed
EOF

while IFS= read -r line; do
  case "$line" in
    '+++ b/'*)
      current_file=${line#+++ b/}
      current_line=0
      in_test_cfg=0
      ;;
    '@@ '* )
      # Unified hunk: new-file start is after the +, optional count.
      hunk=${line#*+}
      current_line=${hunk%%,*}
      current_line=${current_line%% *}
      ;;
    +*)
      [ "$line" = '+++' ] && continue
      text=${line:1}
      line_no=$current_line
      current_line=$((current_line + 1))
      if [[ "$text" =~ ^[[:space:]]*#[[:space:]]*\[cfg\(test\)\] ]]; then in_test_cfg=1; fi
      if is_excluded_test_path "$current_file"; then continue; fi
      if [[ "$current_file" == *.rs ]]; then
        if [[ "$text" =~ \.unwrap\(\)|\.expect\(|todo!|unimplemented!|dbg! ]] && [ "$in_test_cfg" -eq 0 ]; then
          printf 'FAIL %s:%s: forbidden production Rust pattern: %s\n' "$current_file" "$line_no" "$text"
          failures=$((failures + 1))
        fi
        if [[ "$text" =~ (println!|eprintln!) ]]; then
          printf 'WARN %s:%s: output macro added: %s\n' "$current_file" "$line_no" "$text"
          warned=$((warned + 1))
        fi
      fi
      conflict_start='<'
      conflict_end='>'
      for _ in 1 2 3; do
        conflict_start="${conflict_start}<<"
        conflict_end="${conflict_end}>>"
      done
      if [[ "$text" == *"$conflict_start"* || "$text" == *"$conflict_end"* ]]; then
        printf 'FAIL %s:%s: conflict marker: %s\n' "$current_file" "$line_no" "$text"
        failures=$((failures + 1))
      fi
      ;;
    ' '* ) current_line=$((current_line + 1)) ;;
    -*) : ;;
  esac
done < <(git diff --no-ext-diff --unified=0 "$base...HEAD" -- 2>/dev/null)

if [ "$lock_changed" -eq 1 ] && [ "$manifest_changed" -eq 0 ]; then
  printf 'WARN Cargo.lock changed without a Cargo.toml change\n'
  warned=$((warned + 1))
fi
[ "$warned" -gt 0 ] || echo 'No review-diff warnings.'
if [ "$failures" -gt 0 ]; then printf 'Found %s blocking finding(s).\n' "$failures"; exit 1; fi
echo 'No blocking findings.'
exit 0
