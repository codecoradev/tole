#!/usr/bin/env python3
"""Docker's default seccomp profile plus the five calls bubblewrap needs (#1016).

    seccomp-bwrap.py default.json > seccomp-bwrap.json

`default.json` is the profile of the Docker Engine in use
(github.com/moby/profiles, seccomp/default.json); a copy is not kept here, so
it cannot go stale. Every other rule stays as it is. What the result costs and
the second setting a container needs: docs/container.md, "The command sandbox
inside the container". Exit 1 when the input is not such a profile.
"""

import json
import sys

# Measured one by one on Docker 29.9.3 with bubblewrap 0.9.0: without any one of
# them the sandbox does not start.
CALLS = ["clone", "mount", "pivot_root", "umount2", "unshare"]


def with_bwrap(profile):
    """A copy of `profile` that allows CALLS; ValueError when it is no deny-by-default profile."""
    if not isinstance(profile, dict) or not isinstance(profile.get("syscalls"), list):
        raise ValueError("not a seccomp profile: no `syscalls` list")
    if profile.get("defaultAction") != "SCMP_ACT_ERRNO":
        raise ValueError("not Docker's default profile: `defaultAction` is not SCMP_ACT_ERRNO")
    rule = {"names": CALLS, "action": "SCMP_ACT_ALLOW", "comment": "bubblewrap (tole #1016)"}
    return {**profile, "syscalls": [*profile["syscalls"], rule]}


def main(argv):
    if len(argv) != 2:
        print("usage: seccomp-bwrap.py default.json > seccomp-bwrap.json", file=sys.stderr)
        return 1
    try:
        with open(argv[1], encoding="utf-8") as f:
            out = with_bwrap(json.load(f))
    except (OSError, ValueError) as e:
        print(f"seccomp-bwrap: {e}", file=sys.stderr)
        return 1
    json.dump(out, sys.stdout, indent=1)
    print()
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
