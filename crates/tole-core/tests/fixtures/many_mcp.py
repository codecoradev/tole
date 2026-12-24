#!/usr/bin/env python3
"""Stdio MCP server with many tools for the deferred definition tests
(#1553, #1554): the two review tools the harness names itself, 30 ordinary
tools with a realistic schema, and one with an oversized schema.
A call answers with the tool's name and the arguments it received."""
import json
import sys

WORDS = ["symbols", "callers", "commits", "branches", "coverage", "licences"]


def tool(name, desc, props, required):
    return {"name": name, "description": desc, "inputSchema": {
        "type": "object", "properties": props, "required": required}}


text = {"type": "string", "description": "free text"}
TOOLS = [
    tool("cora_review_prepare", "Prepare a review", {"diff": text}, ["diff"]),
    tool("cora_review_finalize", "Finish a review", {"diff": text}, ["diff"]),
    tool("huge", "Oversized", {f"parameter_{i}": text for i in range(400)}, []),
]
for i in range(30):
    word = WORDS[i % len(WORDS)]
    TOOLS.append(tool(
        f"report_{word}_{i:02}",
        f"Report on the {word} of the indexed project, part {i}. Reads the "
        "index only and returns one row per match with its file and line.",
        {f"{word}_query": {"type": "string", "description": f"which {word}"},
         "limit": {"type": "integer", "minimum": 1, "maximum": 100},
         "format": {"enum": ["table", "json"]}},
        [f"{word}_query"]))


def reply(i, result):
    print(json.dumps({"jsonrpc": "2.0", "id": i, "result": result}), flush=True)


for line in sys.stdin:
    req = json.loads(line)
    m, i, p = req.get("method"), req.get("id"), req.get("params") or {}
    if i is None:
        continue
    if m == "initialize":
        reply(i, {
            "protocolVersion": p.get("protocolVersion", "2025-03-26"),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "many", "version": "1"},
        })
    elif m == "tools/list":
        reply(i, {"tools": TOOLS})
    elif m == "tools/call":
        said = f"called {p['name']} with {json.dumps(p.get('arguments'))}"
        reply(i, {"content": [{"type": "text", "text": said}]})
    else:
        print(json.dumps({"jsonrpc": "2.0", "id": i,
                          "error": {"code": -32601, "message": "no"}}), flush=True)
