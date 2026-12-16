#!/usr/bin/env bash
# Read-only scan of additions from the merge base through the current worktree.
set -u

base=${1:-origin/main}
if ! git rev-parse --verify "$base" >/dev/null 2>&1; then
  printf 'error: base ref not found: %s\n' "$base" >&2
  exit 2
fi
merge_base=$(git merge-base "$base" HEAD 2>/dev/null) || {
  printf 'error: unable to find merge base for %s and HEAD\n' "$base" >&2
  exit 2
}

paths_tmp=$(mktemp "${TMPDIR:-/tmp}/check-diff-paths.XXXXXX") || exit 2
patch_tmp=$(mktemp "${TMPDIR:-/tmp}/check-diff-patch.XXXXXX") || { rm -f "$paths_tmp"; exit 2; }
trap 'rm -f "$paths_tmp" "$patch_tmp"' EXIT HUP INT TERM

# Compare merge-base to the working tree (includes staged and unstaged tracked
# changes); append untracked paths so their contents are scanned as additions.
if ! git diff --name-only -z "$merge_base" >"$paths_tmp"; then
  echo "error: unable to enumerate changed paths" >&2
  exit 2
fi
if ! git ls-files --others --exclude-standard -z >>"$paths_tmp"; then
  echo "error: unable to enumerate untracked paths" >&2
  exit 2
fi

failures=0
warned=0
lock_changed=0
manifest_changed=0

is_excluded_test_path() {
  case "$1" in
    tests/*|*/tests/*|examples/*|*/examples/*|benches/*|*/benches/*|build.rs|*/build.rs|*_test.rs|tests.rs|*/tests.rs) return 0 ;;
    *) return 1 ;;
  esac
}

# A small source-context recognizer for inline #[cfg(test)] modules. It tracks
# brace depth from the complete working-tree file, not merely changed lines.
# This is intentionally conservative and handles the common Rust module form.
is_test_source_line() {
  source_file=$1
  wanted_line=$2
  [ -f "$source_file" ] || return 1
  depth=0
  line_no=0
  pending_test=0
  waiting_module=0
  module_decl_re='^[[:space:]]*(pub\([^)]*\)[[:space:]]+)?mod[[:space:]]'
  waiting_depth=0
  test_module_depth=0
  while IFS= read -r source_line || [ -n "$source_line" ]; do
    line_no=$((line_no + 1))
    active_test=0
    if [ "$test_module_depth" -gt 0 ] && [ "$depth" -ge "$test_module_depth" ]; then active_test=1; fi
    if [ "$line_no" -eq "$wanted_line" ]; then
      [ "$active_test" -eq 1 ] && return 0
      # Attribute and module declaration can share one line.
      if [[ "$source_line" == *'#[cfg(test)]'* && "$source_line" == *'mod '* ]]; then
        return 0
      fi
      return 1
    fi

    if [[ "$source_line" == *'#[cfg(test)]'* ]]; then pending_test=1; fi
    if [ "$pending_test" -eq 1 ] && [[ "$source_line" =~ $module_decl_re ]]; then
      waiting_module=1
      waiting_depth=$depth
      pending_test=0
    elif [ "$pending_test" -eq 1 ] && [[ ! "$source_line" =~ ^[[:space:]]*# ]]; then
      pending_test=0
    fi

    # Strip a simple trailing line comment before counting braces. Braces in
    # ordinary Rust strings may affect this approximate depth, so keep this
    # recognizer limited to module-scope discovery, not Rust parsing generally.
    brace_line=${source_line%%//*}
    opens=${brace_line//[!\{]/}
    closes=${brace_line//[!\}]/}
    open_count=${#opens}
    close_count=${#closes}
    depth=$((depth + open_count - close_count))
    if [ "$waiting_module" -eq 1 ] && [ "$depth" -gt "$waiting_depth" ]; then
      test_module_depth=$((waiting_depth + 1))
      waiting_module=0
    fi
    if [ "$test_module_depth" -gt 0 ] && [ "$depth" -lt "$test_module_depth" ]; then
      test_module_depth=0
    fi
  done < "$source_file"
  return 1
}

scan_added_line() {
  file=$1
  line_no=$2
  text=$3

  conflict_start='<'
  conflict_end='>'
  for _ in 1 2 3; do
    conflict_start="${conflict_start}<<"
    conflict_end="${conflict_end}>>"
  done
  if [[ "$text" == *"$conflict_start"* || "$text" == *"$conflict_end"* ]]; then
    printf 'FAIL %s:%s: conflict marker: %s\n' "$file" "$line_no" "$text"
    failures=$((failures + 1))
  fi

  if [[ "$file" == *.rs ]] && ! is_excluded_test_path "$file"; then
    in_test=0
    is_test_source_line "$file" "$line_no" && in_test=1
    if [ "$in_test" -eq 0 ] && [[ "$text" =~ \.unwrap\(\)|\.expect\(|todo!|unimplemented!|dbg! ]]; then
      printf 'FAIL %s:%s: forbidden production Rust pattern: %s\n' "$file" "$line_no" "$text"
      failures=$((failures + 1))
    fi
    if [ "$in_test" -eq 0 ] && [[ "$text" =~ (println!|eprintln!) ]]; then
      printf 'WARN %s:%s: output macro added: %s\n' "$file" "$line_no" "$text"
      warned=$((warned + 1))
    fi
  fi
}

while IFS= read -r -d '' path; do
  case "$path" in
    Cargo.lock) lock_changed=1 ;;
    Cargo.toml|*/Cargo.toml) manifest_changed=1 ;;
  esac

  if git ls-files --error-unmatch -- "$path" >/dev/null 2>&1; then
    # Produce and check each patch explicitly. No parsing of Git's path header
    # means quoted and non-ASCII filenames remain safe.
    if ! git -c core.quotePath=false diff --no-ext-diff --unified=0 "$merge_base" -- "$path" >"$patch_tmp"; then
      printf 'error: patch generation failed for %s\n' "$path" >&2
      exit 2
    fi
    current_line=0
    while IFS= read -r patch_line || [ -n "$patch_line" ]; do
      case "$patch_line" in
        '@@ '* )
          hunk=${patch_line#*+}
          current_line=${hunk%%,*}
          current_line=${current_line%% *}
          ;;
        '+++ '*) : ;;
        +*)
          text=${patch_line:1}
          scan_added_line "$path" "$current_line" "$text"
          current_line=$((current_line + 1))
          ;;
        ' '* ) current_line=$((current_line + 1)) ;;
      esac
    done < "$patch_tmp"
  else
    # Untracked files have no Git patch; every source line is an addition.
    current_line=0
    while IFS= read -r text || [ -n "$text" ]; do
      current_line=$((current_line + 1))
      scan_added_line "$path" "$current_line" "$text"
    done < "$path"
  fi
done < "$paths_tmp"

if [ "$lock_changed" -eq 1 ] && [ "$manifest_changed" -eq 0 ]; then
  printf 'WARN Cargo.lock changed without a Cargo.toml change\n'
  warned=$((warned + 1))
fi
[ "$warned" -gt 0 ] || echo 'No review-diff warnings.'
if [ "$failures" -gt 0 ]; then printf 'Found %s blocking finding(s).\n' "$failures"; exit 1; fi
echo 'No blocking findings.'
exit 0
