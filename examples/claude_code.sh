#!/bin/sh
# Claude Code: add Almanac as a user-scoped MCP server (uses ~/Almanac by default)
claude mcp add --scope user almanac -- almanac mcp

# With a custom root:
# claude mcp add --scope user almanac --env ALMANAC_HOME="$HOME/Notes" -- almanac mcp
