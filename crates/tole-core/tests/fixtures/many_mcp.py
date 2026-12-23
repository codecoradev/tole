#!/usr/bin/env python3
"""A stdio MCP server offering `n` tools, t0 to t<n-1> (#1552)."""
import json
import sys

n = int(sys.argv[1])
for line in sys.stdin:
    msg = json.loads(line)
    method, i = msg.get("method"), msg.get("id")
    if i is None:
        continue
    if method == "initialize":
        result = {
            "protocolVersion": msg["params"]["protocolVersion"],
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "many", "version": "1"},
        }
    elif method == "tools/list":
        result = {"tools": [
            {"name": f"t{k}", "description": f"tool {k}", "inputSchema": {"type": "object"}}
            for k in range(n)
        ]}
    else:
        result = {}
    print(json.dumps({"jsonrpc": "2.0", "id": i, "result": result}), flush=True)
