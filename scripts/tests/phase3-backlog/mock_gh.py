#!/usr/bin/env python3
"""Fake `gh` for testing scripts/phase3-backlog.py (see run_tests.py).

State lives in the JSON file named by $MOCK_STATE; every mutation is appended
to the file named by $MOCK_LOG. Usage it supports:
    gh api [-X GET] PATH
    gh api -X POST PATH --input -      (JSON on stdin)
    gh api -X PATCH PATH --input -
"""
import json
import os
import re
import sys


def load():
    with open(os.environ["MOCK_STATE"]) as f:
        return json.load(f)


def save(state):
    with open(os.environ["MOCK_STATE"], "w") as f:
        json.dump(state, f)


def log(line):
    with open(os.environ["MOCK_LOG"], "a") as f:
        f.write(line + "\n")


def main():
    if len(sys.argv) < 3 or sys.argv[1] != "api":
        print("fake gh: only `gh api` is supported", file=sys.stderr)
        return 2
    args = sys.argv[2:]
    method = "GET"
    if args and args[0] == "-X":
        method, args = args[1], args[2:]
    path = args[0]
    payload = None
    if "--input" in sys.argv:
        payload = json.load(sys.stdin)
    m = re.match(r"repos/jtanori/SecretSurfer/(milestones|labels|issues)(?:/(\d+))?", path.split("?")[0])
    if not m:
        print("fake gh: unexpected path %s" % path, file=sys.stderr)
        return 2
    kind, ident = m.group(1), m.group(2)
    state = load()

    if method == "GET" and kind == "labels":
        print(json.dumps([{"name": n} for n in state["labels"]]))
    elif method == "GET" and kind == "milestones" and ident is None:
        print(json.dumps(state["milestones"]))
    elif method == "GET" and kind == "milestones":
        print(json.dumps([m for m in state["milestones"] if m["number"] == int(ident)][0]))
    elif method == "GET" and kind == "issues" and ident is None:
        print(json.dumps(state["issues"]))
    elif method == "GET" and kind == "issues":
        hits = [i for i in state["issues"] if i["number"] == int(ident)]
        if not hits:
            print("fake gh: 404", file=sys.stderr)
            return 1
        print(json.dumps(hits[0]))
    elif method == "POST" and kind == "milestones":
        number = max([m["number"] for m in state["milestones"]], default=0) + 1
        state["milestones"].append({"number": number, "title": payload["title"],
                                    "description": payload.get("description", ""), "state": "open"})
        log("POST milestone %r" % payload["title"])
        save(state)
        print(json.dumps(state["milestones"][-1]))
    elif method == "PATCH" and kind == "milestones":
        for m in state["milestones"]:
            if m["number"] == int(ident):
                m.update(payload)
        log("PATCH milestone %s %r" % (ident, sorted(payload)))
        save(state)
        print("{}")
    elif method == "POST" and kind == "issues":
        number = max([i["number"] for i in state["issues"]], default=0) + 1
        milestone = None
        for m in state["milestones"]:
            if m["number"] == payload.get("milestone"):
                milestone = {"number": m["number"], "title": m["title"]}
        issue = {"number": number, "title": payload["title"], "body": payload.get("body", ""),
                 "state": "open", "labels": [{"name": n} for n in payload.get("labels", [])],
                 "milestone": milestone}
        state["issues"].append(issue)
        log("POST issue %r" % payload["title"])
        save(state)
        print(json.dumps(issue))
    elif method == "PATCH" and kind == "issues":
        for i in state["issues"]:
            if i["number"] == int(ident):
                i.update(payload)
        log("PATCH issue %s %r" % (ident, sorted(payload)))
        save(state)
        print("{}")
    else:
        print("fake gh: unexpected %s %s" % (method, path), file=sys.stderr)
        return 2
    return 0


sys.exit(main())
