#!/usr/bin/env python3
"""Validate the `cargo audit` exception registry (issue #29, ADR-0016).

The registry (`security/audit-exceptions.toml`) is the policy half of the
exceptions mechanism: it records who accepted an advisory, why, and until
when. `.cargo/audit.toml` is the machine-readable half — the `ignore` list
that `cargo audit` actually consumes. This script keeps the two honest:

  * every record is well formed (required fields, ID shape, action, dates);
  * no duplicate advisory IDs;
  * nothing has expired (error) and nothing expires within 30 days (warning);
  * `.cargo/audit.toml`'s `[advisories].ignore` is *exactly* the set of
    `action = "ignore"` records — drift in either direction is an error;
  * an `action = "ignore"` record carries a tracking link (warning);
  * every record's crate is still in `Cargo.lock` (stale record = warning);
  * `.cargo/audit.toml` lists the fields cargo-audit requires when their table
    is present — `[output].quiet` and `[database].stale` have no serde default,
    and omitting them makes `cargo audit` die on a TOML parse error.

Emits GitHub Actions annotations (`::error` / `::warning`) so failures are
readable from the Checks API, and appends a summary table to
`$GITHUB_STEP_SUMMARY` when that variable is set.

Usage:
    python3 scripts/check_audit_exceptions.py [--today YYYY-MM-DD]

Exit codes: 0 = clean (warnings allowed), 1 = at least one error.
"""

from __future__ import annotations

import argparse
import datetime as dt
import os
import re
import sys
import tomllib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
REGISTRY = os.path.join(ROOT, "security", "audit-exceptions.toml")
AUDIT_CONFIG = os.path.join(ROOT, ".cargo", "audit.toml")
LOCKFILE = os.path.join(ROOT, "Cargo.lock")

ID_RE = re.compile(r"^RUSTSEC-\d{4}-\d{4}$")
ACTIONS = ("ignore", "acknowledge")
KINDS = ("vulnerability", "unmaintained", "unsound", "notice", "other")
MAX_DURATION_DAYS = 180
EXPIRY_WARN_DAYS = 30
MIN_RATIONALE = 60

ANNOTATION_TITLE = "audit-exceptions"


def annotation(level: str, message: str) -> None:
    """Emit a single-line GitHub Actions annotation."""
    line = " ".join(str(message).split())
    line = line.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
    print(f"::{level} title={ANNOTATION_TITLE}::{line}")


def error(message: str, errors: list[str]) -> None:
    errors.append(message)
    annotation("error", message)


def warning(message: str, warnings: list[str]) -> None:
    warnings.append(message)
    annotation("warning", message)


def parse_date(value: object, field: str, ident: str, errors: list[str]) -> dt.date | None:
    if not isinstance(value, str):
        error(f"{ident}: `{field}` must be a YYYY-MM-DD string, got {value!r}", errors)
        return None
    try:
        return dt.date.fromisoformat(value)
    except ValueError:
        error(f"{ident}: `{field}` is not a valid ISO date ({value!r})", errors)
        return None


def load_lockfile_crates(path: str) -> set[str]:
    if not os.path.isfile(path):
        return set()
    with open(path, "rb") as handle:
        data = tomllib.load(handle)
    return {pkg["name"] for pkg in data.get("package", []) if "name" in pkg}


def load_audit_config(path: str, errors: list[str]) -> dict:
    """Parse .cargo/audit.toml once, for the field-presence checks below."""
    try:
        with open(path, "rb") as handle:
            return tomllib.load(handle)
    except FileNotFoundError:
        return {}
    except tomllib.TOMLDecodeError as exc:
        error(f".cargo/audit.toml is not valid TOML: {exc}", errors)
        return {}


def load_ignore_list(errors: list[str], path: str) -> list[str]:
    """Read `[advisories].ignore` from .cargo/audit.toml."""
    if not os.path.isfile(path):
        error(f"missing {os.path.relpath(path, ROOT)}", errors)
        return []
    with open(path, "rb") as handle:
        config = tomllib.load(handle)
    ignore = config.get("advisories", {}).get("ignore", [])
    if not isinstance(ignore, list) or not all(isinstance(i, str) for i in ignore):
        error("[advisories].ignore in .cargo/audit.toml must be a list of strings", errors)
        return []
    return list(ignore)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--today", help="override today's date (YYYY-MM-DD) for expiry drills")
    parser.add_argument("--registry", default=REGISTRY, help="path to the exception registry")
    parser.add_argument("--audit-config", default=AUDIT_CONFIG, help="path to .cargo/audit.toml")
    parser.add_argument("--lockfile", default=LOCKFILE, help="path to Cargo.lock")
    args = parser.parse_args()

    today = dt.date.fromisoformat(args.today) if args.today else dt.date.today()

    errors: list[str] = []
    warnings: list[str] = []

    if not os.path.isfile(args.registry):
        error(f"missing exception registry {os.path.relpath(args.registry, ROOT)}", errors)
        return 1

    with open(args.registry, "rb") as handle:
        registry = tomllib.load(handle)

    records = registry.get("exceptions", [])
    if not isinstance(records, list):
        error("`[[exceptions]]` must be a list of records", errors)
        return 1

    locked_crates = load_lockfile_crates(args.lockfile)
    seen_ids: dict[str, int] = {}
    ignored: set[str] = set()
    rows: list[dict[str, str]] = []

    for index, record in enumerate(records):
        position = f"exceptions[{index}]"
        ident = position
        record_errors = len(errors)
        if not isinstance(record, dict):
            error(f"{ident}: expected a table", errors)
            continue

        advisory_id = record.get("id")
        if not isinstance(advisory_id, str) or not ID_RE.match(advisory_id):
            error(f"{ident}: `id` must look like RUSTSEC-YYYY-NNNN (got {advisory_id!r})", errors)
            advisory_id = None
        else:
            if advisory_id in seen_ids:
                error(
                    f"{advisory_id}: duplicate record (first seen as "
                    f"exceptions[{seen_ids[advisory_id]}])",
                    errors,
                )
            seen_ids[advisory_id] = index
        # Keep validating the rest of the record even when the id is unusable:
        # one malformed field should not hide the others.
        ident = f"{advisory_id or '?'} ({position})"

        crate = record.get("crate")
        if not isinstance(crate, str) or not crate.strip():
            error(f"{ident}: `crate` is required", errors)
            crate = crate or "?"

        kind = record.get("kind")
        if kind not in KINDS:
            error(f"{ident}: `kind` must be one of {', '.join(KINDS)} (got {kind!r})", errors)
            kind = "?"

        action = record.get("action")
        if action not in ACTIONS:
            error(f"{ident}: `action` must be one of {', '.join(ACTIONS)} (got {action!r})", errors)
            action = action or "?"

        owner = record.get("owner")
        if not isinstance(owner, str) or not owner.strip():
            error(f"{ident}: `owner` (a GitHub handle) is required", errors)
            owner = owner or "?"

        rationale = record.get("rationale", "")
        if not isinstance(rationale, str) or len(rationale.strip()) < MIN_RATIONALE:
            error(
                f"{ident}: `rationale` must explain the decision in at least "
                f"{MIN_RATIONALE} characters",
                errors,
            )

        added = parse_date(record.get("added"), "added", ident, errors)
        expires = parse_date(record.get("expires"), "expires", ident, errors)
        status = "ok"

        if added and expires:
            if added > today:
                status = "invalid"
                error(
                    f"{ident}: `added` ({added}) is in the future — a record is dated when it is "
                    f"approved, and backdating it is how a suppression outlives its review",
                    errors,
                )
            if expires <= added:
                error(f"{ident}: `expires` ({expires}) must be after `added` ({added})", errors)
            elif (expires - added).days > MAX_DURATION_DAYS:
                error(
                    f"{ident}: `expires` is more than {MAX_DURATION_DAYS} days after `added` "
                    f"({(expires - added).days} days) — exceptions are renewed, not granted forever",
                    errors,
                )
            # Belt and braces: the window is capped from `added` *and* from
            # today, so a future-dated `added` cannot buy extra time.
            if (expires - today).days > MAX_DURATION_DAYS:
                error(
                    f"{ident}: `expires` ({expires}) is more than {MAX_DURATION_DAYS} days from "
                    f"today ({(expires - today).days} days) — the clock starts when the record is "
                    f"approved, not when it was written",
                    errors,
                )
            if expires < today:
                status = "EXPIRED"
                error(
                    f"{ident}: expired on {expires} — renew with a fresh rationale or remove the "
                    f"record (and the dependency problem with it)",
                    errors,
                )
            elif (expires - today).days <= EXPIRY_WARN_DAYS:
                status = "expiring"
                warning(
                    f"{ident}: expires in {(expires - today).days} day(s) on {expires} "
                    f"(owner {owner})",
                    warnings,
                )

        if action == "ignore" and advisory_id:
            ignored.add(advisory_id)

            if not record.get("tracking"):
                warning(
                    f"{ident}: suppressed advisory without a `tracking` link to the removal work",
                    warnings,
                )
        elif not record.get("tracking"):
            # Not annotated: an acknowledged (still-visible) advisory without a
            # tracking issue is untidy, not risky. Reported in the table below.
            print(f"note: {ident}: no `tracking` link for the removal work (recommended)")

        if locked_crates and crate not in locked_crates:
            warning(
                f"{ident}: `{crate}` is not in Cargo.lock — the record is stale and should be removed",
                warnings,
            )

        if len(errors) > record_errors and status == "ok":
            status = "invalid"

        rows.append(
            {
                "id": advisory_id or "?",
                "crate": crate,
                "kind": kind,
                "action": action,
                "owner": owner,
                "expires": str(expires or "?"),
                "tracking": "yes" if record.get("tracking") else "no",
                "status": status,
            }
        )

    # ── cargo-audit config sanity ───────────────────────────────────────
    # Two fields in .cargo/audit.toml have no serde default: [output].quiet
    # and [database].stale. A table that omits them makes `cargo audit` die
    # with a TOML parse error, which is a confusing way to learn that.
    config_data = load_audit_config(args.audit_config, errors)
    for table, field in (("output", "quiet"), ("database", "stale")):
        section = config_data.get(table)
        if isinstance(section, dict) and field not in section:
            error(
                f".cargo/audit.toml: [{table}] is present but `{field}` is missing — "
                f"cargo-audit gives it no default and fails to parse the file",
                errors,
            )

    # ── Drift between the registry and .cargo/audit.toml ────────────────
    configured = load_ignore_list(errors, args.audit_config)
    configured_set = set(configured)
    if len(configured) != len(configured_set):
        error("[advisories].ignore in .cargo/audit.toml contains duplicates", errors)

    for advisory_id in sorted(configured_set - ignored):
        error(
            f"{advisory_id} is ignored in .cargo/audit.toml but has no `action = \"ignore\"` "
            f"record in security/audit-exceptions.toml — every suppression needs an owner, "
            f"a rationale and an expiry",
            errors,
        )
    for advisory_id in sorted(ignored - configured_set):
        error(
            f"{advisory_id} has an `action = \"ignore\"` record but is missing from "
            f"[advisories].ignore in .cargo/audit.toml — cargo-audit will still report it",
            errors,
        )

    # ── Report ──────────────────────────────────────────────────────────
    print(f"audit exceptions: {len(rows)} record(s), {len(ignored)} suppressed, {len(errors)} error(s), "
          f"{len(warnings)} warning(s)")
    for row in rows:
        print(
            "  {id:<20} {crate:<20} {action:<12} {owner:<12} expires {expires}  [{status}]".format(**row)
        )

    summary_path = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary_path:
        with open(summary_path, "a", encoding="utf-8") as handle:
            handle.write("## cargo audit exceptions\n\n")
            if not rows:
                handle.write("No recorded exceptions — `cargo audit` is unsuppressed.\n")
            else:
                handle.write(
                    "| advisory | crate | kind | action | owner | expires | tracking | status |\n"
                )
                handle.write("| --- | --- | --- | --- | --- | --- | --- | --- |\n")
                for row in rows:
                    handle.write(
                        "| {id} | {crate} | {kind} | {action} | {owner} | {expires} | "
                        "{tracking} | {status} |\n".format(**row)
                    )
            handle.write(
                f"\n{len(errors)} error(s), {len(warnings)} warning(s). "
                f"Registry: `security/audit-exceptions.toml` · policy: SECURITY.md.\n"
            )

    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
