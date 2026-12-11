#!/bin/sh
# Claude Code: add Musterbook as a user-scoped MCP server (uses ~/Musterbook by default)
claude mcp add --scope user musterbook -- musterbook mcp

# With a custom root:
# claude mcp add --scope user musterbook --env MUSTERBOOK_HOME="$HOME/Notes" -- musterbook mcp
