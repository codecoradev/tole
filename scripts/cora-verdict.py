#!/usr/bin/env python3
"""Whether the CI Cora review really finished (#1590).

The review action accepts an empty result as "No issues found" when the last
progress event is `complete`, also when the provider refused some of the
requests before it. This reads what the action left behind and decides again.

  cora-verdict.py check PROGRESS_LOG SARIF    exit 0: finished. Exit 1: not,
                                              with one reason a line on stdout.
                                              Exit 3: not, and Cora stopped
                                              before it read a diff.
  cora-verdict.py comment                     the action's comment on stdin, the
                                              corrected comment on stdout.

A review is finished when no request failed, the last event is `complete` and
the SARIF is a result, not the "could not complete" stand-in. A missing or
unreadable file is not finished. The text of a provider error is never printed:
it stays in the log of the review step.
"""

import json
import sys

NOTE = (
    "⚠️ **Review could not complete.** Part of the change was not reviewed, so"
    " this is not a verdict. See the log of the Cora Review job."
)
CLEAN = "✅ **No issues found.** Code looks good!"


def events(text):
    """The progress events. Lines that hold no event (warnings) are skipped."""
    found = []
    # Not splitlines(): a provider's message may hold U+2028 and the like.
    for line in text.split("\n"):
        try:
            event = json.loads(line)
        except ValueError:
            # Cut off, or glued to a warning: it may have been an error.
            if '"status"' in line:
                found.append("unreadable")
            continue
        if isinstance(event, dict) and "status" in event:
            found.append(event["status"])
    return found


def reasons(progress, sarif):
    """Why the review did not finish; empty when it did."""
    why = []
    seen = events(progress)
    failed = seen.count("error")
    if failed:
        why.append(f"{failed} review request(s) failed")
    if "unreadable" in seen:
        why.append("a progress event could not be read")
    if not seen:
        why.append("the review left no progress events")
    elif seen[-1] != "complete":
        why.append("the review stopped before its end")
    try:
        results = json.loads(sarif)["runs"][0].get("results", [])
        texts = [r["message"]["text"].lower() for r in results]
    except (ValueError, KeyError, IndexError, TypeError, AttributeError):
        why.append("the review left no readable result")
    else:
        if len(texts) == 1 and "could not complete" in texts[0]:
            why.append("the review reported that it could not complete")
    return why


def corrected(body):
    """The comment of an unfinished review: never clean, findings kept."""
    # Only the line under the heading counts: a finding may quote these texts.
    head, _, rest = body.partition("\n")
    rest = rest.lstrip("\r\n")
    if rest.startswith("⚠️ **Review could not complete.**"):
        return body
    if rest.startswith(CLEAN):
        rest = rest[len(CLEAN) :].lstrip("\r\n")
    return f"{head}\n\n{NOTE}\n\n{rest}"


def read(path):
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            return f.read()
    except OSError:
        return ""


def main(args):
    if len(args) == 3 and args[0] == "check":
        progress, sarif = read(args[1]), read(args[2])
        why = reasons(progress, sarif)
        print("\n".join(why), end="\n" if why else "")
        if why and events(progress) == ["started"] and not sarif.strip():
            return 3
        return 1 if why else 0
    if args == ["comment"]:
        sys.stdout.write(corrected(sys.stdin.read()))
        return 0
    print("usage: cora-verdict.py check PROGRESS_LOG SARIF | comment", file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
