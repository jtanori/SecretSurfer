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
tree_path_tmp=$(mktemp "${TMPDIR:-/tmp}/check-diff-tree-path.XXXXXX") || { rm -f "$paths_tmp" "$patch_tmp"; exit 2; }
trap 'rm -f "$paths_tmp" "$patch_tmp" "$tree_path_tmp"' EXIT HUP INT TERM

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
if ! LC_ALL=C sort -zu "$paths_tmp" -o "$paths_tmp"; then
  echo "error: unable to deduplicate changed paths" >&2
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

# Build a per-line map for inline #[cfg(test)] modules from the complete
# working-tree file. This is one source pass per changed Rust file; candidate
# additions then use constant-time lookups instead of reopening the file.
build_test_scope_map() {
  source_file=$1
  test_line_map=()
  [ -f "$source_file" ] || return 0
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
    if [[ "$source_line" == *'#[cfg(test)]'* && "$source_line" == *'mod '* ]]; then active_test=1; fi
    test_line_map[$line_no]=$active_test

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
}

is_test_source_line() {
  [ "${test_line_map[$2]:-0}" = 1 ]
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
    forbidden_re='\.unwrap\(\)|\.expect\(|todo!|unimplemented!|dbg!'
    output_re='(println!|eprintln!)'
    forbidden=0
    output_macro=0
    [[ "$text" =~ $forbidden_re ]] && forbidden=1
    [[ "$text" =~ $output_re ]] && output_macro=1
    # Most additions need no source-context lookup; only candidate findings
    # consult the prebuilt per-file test map.
    if [ "$forbidden" -eq 1 ] || [ "$output_macro" -eq 1 ]; then
      in_test=0
      is_test_source_line "$file" "$line_no" && in_test=1
      if [ "$in_test" -eq 0 ] && [ "$forbidden" -eq 1 ]; then
        printf 'FAIL %s:%s: forbidden production Rust pattern: %s\n' "$file" "$line_no" "$text"
        failures=$((failures + 1))
      fi
      if [ "$in_test" -eq 0 ] && [ "$output_macro" -eq 1 ]; then
        printf 'WARN %s:%s: output macro added: %s\n' "$file" "$line_no" "$text"
        warned=$((warned + 1))
      fi
    fi
  fi
}

while IFS= read -r -d '' path; do
  case "$path" in
    Cargo.lock) lock_changed=1 ;;
    Cargo.toml|*/Cargo.toml) manifest_changed=1 ;;
  esac

  test_line_map=()
  tracked_in_index=0
  if git --literal-pathspecs ls-files --error-unmatch -- "$path" >/dev/null 2>&1; then
    tracked_in_index=1
  fi
  : >"$tree_path_tmp"
  if ! git --literal-pathspecs ls-tree -r -z --name-only "$merge_base" -- "$path" >"$tree_path_tmp"; then
    printf 'error: unable to inspect base-tree path: %s\n' "$path" >&2
    exit 2
  fi
  path_exists=0
  if [ -e "$path" ] || [ -L "$path" ]; then path_exists=1; fi

  # Source-scope lookup reads the working-tree file. Only do so for a regular
  # non-symlink file; a symlink target may be outside the checkout.
  if [[ "$path" == *.rs ]] && ! is_excluded_test_path "$path" &&
    [ "$path_exists" -eq 1 ] && [ ! -L "$path" ] && [ -f "$path" ]; then
    build_test_scope_map "$path"
  fi

  base_path_exists=0
  if [ -s "$tree_path_tmp" ]; then base_path_exists=1; fi
  replaced_by_directory=0
  if [ "$base_path_exists" -eq 1 ] && [ -d "$path" ] && [ ! -L "$path" ]; then
    replaced_by_directory=1
  fi

  if [ "$tracked_in_index" -eq 1 ] ||
    { [ "$base_path_exists" -eq 1 ] && { [ "$path_exists" -eq 0 ] || [ "$replaced_by_directory" -eq 1 ]; }; }; then
    # A staged deletion is absent from the index, but may still differ from
    # the merge base. Also treat a base file replaced by a real directory as
    # that deletion; its untracked children are scanned in their own entries.
    # Produce and check each patch explicitly. No parsing of Git's path header
    # means quoted and non-ASCII filenames remain safe.
    if ! git -c core.quotePath=false --literal-pathspecs diff --no-ext-diff --unified=0 "$merge_base" -- "$path" >"$patch_tmp"; then
      printf 'error: patch generation failed for %s\n' "$path" >&2
      exit 2
    fi
    current_line=0
    in_hunk=0
    while IFS= read -r patch_line || [ -n "$patch_line" ]; do
      case "$patch_line" in
        '@@ '* )
          hunk=${patch_line#*+}
          current_line=${hunk%%,*}
          current_line=${current_line%% *}
          in_hunk=1
          ;;
        '+++ '*)
          if [ "$in_hunk" -eq 1 ]; then
            text=${patch_line:1}
            scan_added_line "$path" "$current_line" "$text"
            current_line=$((current_line + 1))
          fi
          ;;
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
    # Open explicitly so unreadable or vanished paths cannot look like a clean
    # empty file after a failed loop redirection.
    # Never follow untracked symlinks or scan non-regular entries: paths in
    # the worktree are input, and diagnostics may print matching source lines.
    if [ -L "$path" ] || [ ! -f "$path" ]; then
      printf 'error: refusing non-regular untracked file: %s\n' "$path" >&2
      exit 2
    fi
    if [ ! -r "$path" ] || ! { exec 3<"$path"; } 2>/dev/null; then
      printf 'error: unable to read untracked file: %s\n' "$path" >&2
      exit 2
    fi
    current_line=0
    while IFS= read -r -u 3 text || [ -n "$text" ]; do
      current_line=$((current_line + 1))
      scan_added_line "$path" "$current_line" "$text"
    done
    exec 3<&-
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
